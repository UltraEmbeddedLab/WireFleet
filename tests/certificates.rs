use std::net::SocketAddr;
use std::sync::Arc;

use laravel::context::Context;
use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
use tokio::net::TcpListener;
use wirefleet_mqtt::Error;
use wirefleet_mqtt::broker::{Broker, Config};
use wirefleet_mqtt::client::Client;
use wirefleet_mqtt::packet::{Connect, ProtocolVersion, ReasonCode};
use wirefleet_mqtt::tls::{self, ClientAuth, Identity};

use app::models::{Device, Membership, User, Workspace, WorkspaceRole};
use app::mqtt::{Authority, Certificates, Gateway, Issued};

const TOKEN: &str = "wfd_certificate-token";

struct Setup {
    user: User,
    device: Device,
}

async fn setup(role: WorkspaceRole) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = Workspace::factory()
        .has(Workspace::members, (&user, joined!(Membership { role })))
        .create()
        .await?;
    let device = create!(Device::factory() {
        workspace: &workspace,
        token_hash: Device::hash_token(TOKEN),
    })
    .await?;

    Ok(Setup { user, device })
}

fn new_authority() -> laravel::Result<Authority> {
    let (certificate, key) = Authority::generate("Test Device CA")?;
    Authority::from_pem(certificate, &key)
}

/// A broker that serves TLS for `localhost` and takes certificates from `authority`, and the root
/// clients trust it with.
async fn start_broker(authority: &Authority) -> laravel::Result<(SocketAddr, tls::RootCertStore)> {
    let ca_key = KeyPair::generate()?;
    let mut ca = CertificateParams::default();
    ca.distinguished_name.push(DnType::CommonName, "Test Server CA");
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_certificate = ca.self_signed(&ca_key)?;
    let issuer = Issuer::new(ca, ca_key);
    let server_key = KeyPair::generate()?;
    let server = CertificateParams::new(vec!["localhost".to_owned()])?.signed_by(&server_key, &issuer)?;
    let identity = Identity::from_pem(server.pem().as_bytes(), server_key.serialize_pem().as_bytes())?;

    let config = tls::server_config(identity, ClientAuth::Optional(authority.roots()?))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let context = Context::current().expect("tests run in the application");
    let broker = Broker::new(Config::default(), Gateway::new(context));
    tokio::spawn(async move { broker.serve_tls(listener, Arc::new(config)).await });

    Ok((address, tls::roots_from_pem(ca_certificate.pem().as_bytes())?))
}

async fn connect(
    address: SocketAddr,
    roots: &tls::RootCertStore,
    certificate: Option<&Issued>,
    connect: Connect,
) -> Result<Client, Error> {
    let identity = certificate
        .map(|issued| {
            let key = issued.private_key.as_deref().unwrap_or_default();
            Identity::from_pem(issued.certificate.as_bytes(), key.as_bytes())
        })
        .transpose()?;
    let config = Arc::new(tls::client_config(roots.clone(), identity)?);
    let (client, _) = Client::connect_tls(address, "localhost", config, connect).await?;
    Ok(client)
}

async fn give_certificate(device: &Device, authority: &Authority) -> laravel::Result<Issued> {
    let issued = authority.issue(device.id, None)?;
    let mut device = Device::find_or_fail(device.id).await?;
    update!(device {
        certificate_fingerprint: Some(issued.fingerprint.clone()),
        certificate_expires_at: Some(issued.expires_at),
    })
    .await?;
    Ok(issued)
}

#[laravel::test]
async fn admins_issue_certificates_with_a_new_key_or_for_a_request(app: Application) -> laravel::Result<()> {
    let Setup { user, device } = setup(WorkspaceRole::Admin).await?;
    app.swap(Certificates::new(Some(new_authority()?)));

    app.put(format!("/devices/{}/certificate", device.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("devices/Show")
        .has("certificate.certificate")
        .has("certificate.private_key");
    let generated = Device::find_or_fail(device.id).await?;
    assert_eq!(generated.certificate_fingerprint.as_ref().map(String::len), Some(64));
    assert!(
        generated
            .certificate_expires_at
            .is_some_and(|at| at > laravel::now().timestamp() + (24 * 1_000).hours())
    );

    let device_key = KeyPair::generate()?;
    let mut request = CertificateParams::default();
    request
        .distinguished_name
        .push(DnType::CommonName, "chosen by the device");
    let csr = request.serialize_request(&device_key)?.pem()?;
    app.put(format!("/devices/{}/certificate", device.id))
        .acting_as(&user)
        .form([("csr", csr.as_str())])
        .await
        .assert_ok()
        .assert_inertia()
        .has("certificate.certificate")
        .equals("certificate.private_key", serde_json::Value::Null);
    let requested = Device::find_or_fail(device.id).await?;
    assert_ne!(requested.certificate_fingerprint, generated.certificate_fingerprint);

    app.put(format!("/devices/{}/certificate", device.id))
        .acting_as(&user)
        .form([(
            "csr",
            "-----BEGIN CERTIFICATE REQUEST-----\nnonsense\n-----END CERTIFICATE REQUEST-----",
        )])
        .await
        .assert_invalid(&["csr"]);

    app.delete(format!("/devices/{}/certificate", device.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/devices/{}", device.id));
    assert_eq!(Device::find_or_fail(device.id).await?.certificate_fingerprint, None);

    Ok(())
}

#[laravel::test]
async fn issuing_needs_an_authority_and_a_manager(app: Application) -> laravel::Result<()> {
    let Setup { user, device } = setup(WorkspaceRole::Admin).await?;
    let member = User::factory().create().await?;
    let workspace = Workspace::find_or_fail(device.workspace_id).await?;
    workspace
        .members()
        .attach((
            &member,
            joined!(Membership {
                role: WorkspaceRole::Member
            }),
        ))
        .await?;

    app.swap(Certificates::new(None));
    app.put(format!("/devices/{}/certificate", device.id))
        .acting_as(&user)
        .await
        .assert_invalid(&["csr"]);

    app.swap(Certificates::new(Some(new_authority()?)));
    app.put(format!("/devices/{}/certificate", device.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.delete(format!("/devices/{}/certificate", device.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    assert_eq!(Device::find_or_fail(device.id).await?.certificate_fingerprint, None);

    Ok(())
}

#[laravel::test]
async fn devices_with_a_certificate_connect_with_it_instead_of_their_token(_app: Application) -> laravel::Result<()> {
    let Setup { device, .. } = setup(WorkspaceRole::Admin).await?;
    let other = Device::factory().create().await?;
    let authority = new_authority()?;
    let (address, roots) = start_broker(&authority).await?;
    let as_device = || Connect::new(ProtocolVersion::V5, device.id.to_string());
    let with_token = || Connect {
        username: Some(device.id.to_string()),
        password: Some(TOKEN.into()),
        ..as_device()
    };

    let client = connect(address, &roots, None, with_token()).await?;
    assert!(client.is_connected(), "without a certificate, the token works");

    let issued = give_certificate(&device, &authority).await?;
    let client = connect(address, &roots, Some(&issued), as_device()).await?;
    assert!(client.is_connected());
    assert!(matches!(
        connect(address, &roots, None, with_token()).await,
        Err(Error::ConnectionRefused(ReasonCode::BadUserNameOrPassword))
    ));

    let others = give_certificate(&other, &authority).await?;
    assert!(matches!(
        connect(address, &roots, Some(&others), as_device()).await,
        Err(Error::ConnectionRefused(ReasonCode::ClientIdentifierNotValid))
    ));

    let replaced = give_certificate(&device, &authority).await?;
    assert!(matches!(
        connect(address, &roots, Some(&issued), as_device()).await,
        Err(Error::ConnectionRefused(ReasonCode::BadUserNameOrPassword))
    ));
    assert!(
        connect(address, &roots, Some(&replaced), as_device())
            .await?
            .is_connected()
    );

    let stranger = new_authority()?.issue(device.id, None)?;
    assert!(
        connect(address, &roots, Some(&stranger), as_device()).await.is_err(),
        "TLS refuses certificates from another authority"
    );

    Ok(())
}

#[laravel::test]
async fn devices_with_a_certificate_cant_use_their_token_over_http(app: Application) -> laravel::Result<()> {
    let Setup { device, .. } = setup(WorkspaceRole::Admin).await?;
    let poll = || {
        app.get("/api/v1/values")
            .header("authorization", format!("Bearer {TOKEN}"))
    };

    poll().await.assert_ok();
    give_certificate(&device, &new_authority()?).await?;
    poll().await.assert_status(401);

    Ok(())
}
