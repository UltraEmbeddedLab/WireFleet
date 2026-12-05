use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use tokio::net::TcpListener;
use tokio::time::timeout;
use wirefleet_mqtt::Error;
use wirefleet_mqtt::broker::{AllowAll, Broker, Config, ConnectRequest, Handler};
use wirefleet_mqtt::client::{Client, Event};
use wirefleet_mqtt::packet::{Connect, ProtocolVersion, Publish, QoS, ReasonCode, Subscription};
use wirefleet_mqtt::tls::rustls::crypto::{CryptoProvider, ring};
use wirefleet_mqtt::tls::rustls::version::TLS12;
use wirefleet_mqtt::tls::{self, ClientAuth, ClientConfig, Identity, RootCertStore, ServerConfig};

struct Authority {
    issuer: CertifiedIssuer<'static, KeyPair>,
}

impl Authority {
    fn new(name: &str) -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, name);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];

        Self {
            issuer: CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap(),
        }
    }

    fn roots(&self) -> RootCertStore {
        tls::roots_from_pem(self.issuer.pem().as_bytes()).unwrap()
    }

    fn issue(&self, common_name: &str, names: &[&str], usage: ExtendedKeyUsagePurpose) -> Identity {
        let key = KeyPair::generate().unwrap();
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let mut params = CertificateParams::new(names).unwrap();
        params.distinguished_name.push(DnType::CommonName, common_name);
        params.extended_key_usages = vec![usage];
        params.use_authority_key_identifier_extension = true;
        let certificate = params.signed_by(&key, &self.issuer).unwrap();

        Identity::from_pem(certificate.pem().as_bytes(), key.serialize_pem().as_bytes()).unwrap()
    }

    fn server_identity(&self) -> Identity {
        self.issue(
            "broker",
            &["localhost", "127.0.0.1"],
            ExtendedKeyUsagePurpose::ServerAuth,
        )
    }

    fn client_identity(&self, device: &str) -> Identity {
        self.issue(device, &[], ExtendedKeyUsagePurpose::ClientAuth)
    }
}

/// Lets in only clients that presented a certificate.
struct CertificateHolders;

impl Handler for CertificateHolders {
    async fn authenticate(&self, request: &ConnectRequest<'_>) -> Result<(), ReasonCode> {
        match request.peer_certificates {
            [] => Err(ReasonCode::NotAuthorized),
            _ => Ok(()),
        }
    }
}

async fn start_tls<H: Handler>(handler: H, config: ServerConfig) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let broker = Broker::new(Config::default(), handler);
    tokio::spawn(async move { broker.serve_tls(listener, Arc::new(config)).await });

    address
}

async fn connect_tls(
    address: SocketAddr,
    server_name: &str,
    config: ClientConfig,
    protocol: ProtocolVersion,
) -> Result<Client, wirefleet_mqtt::Error> {
    let connect = Connect::new(protocol, format!("{protocol:?}-{server_name}"));
    let (client, _) = Client::connect_tls(address, server_name, Arc::new(config), connect).await?;
    Ok(client)
}

#[tokio::test]
async fn exchanges_messages_over_tls_in_both_versions() {
    let authority = Authority::new("Test CA");
    let address = start_tls(
        AllowAll,
        tls::server_config(authority.server_identity(), ClientAuth::None).unwrap(),
    )
    .await;
    let client_config = Arc::new(tls::client_config(authority.roots(), None).unwrap());

    for protocol in [ProtocolVersion::V311, ProtocolVersion::V5] {
        for server_name in ["localhost", "127.0.0.1"] {
            let connect = Connect::new(protocol, "subscriber");
            let (subscriber, mut events) =
                Client::connect_tls(address, server_name, Arc::clone(&client_config), connect)
                    .await
                    .unwrap();
            subscriber
                .subscribe([Subscription::new("secure/#", QoS::AtLeastOnce)])
                .await
                .unwrap();

            let publish = Publish {
                qos: QoS::AtLeastOnce,
                ..Publish::new("secure/data", "encrypted")
            };
            subscriber.publish(publish).await.unwrap();

            let Ok(Some(Event::Message(message))) = timeout(Duration::from_secs(3), events.next()).await else {
                panic!("expected the message back");
            };
            assert_eq!(message.payload, "encrypted");
            subscriber.disconnect().await.unwrap();
        }
    }
}

#[tokio::test]
async fn refuses_servers_from_an_untrusted_authority() {
    let authority = Authority::new("Test CA");
    let impostor = Authority::new("Impostor CA");
    let address = start_tls(
        AllowAll,
        tls::server_config(impostor.server_identity(), ClientAuth::None).unwrap(),
    )
    .await;

    let connected = connect_tls(
        address,
        "localhost",
        tls::client_config(authority.roots(), None).unwrap(),
        ProtocolVersion::V5,
    )
    .await;

    assert!(connected.is_err());
}

#[tokio::test]
async fn refuses_servers_whose_certificate_names_another_host() {
    let authority = Authority::new("Test CA");
    let address = start_tls(
        AllowAll,
        tls::server_config(authority.server_identity(), ClientAuth::None).unwrap(),
    )
    .await;

    let connected = connect_tls(
        address,
        "broker.example.com",
        tls::client_config(authority.roots(), None).unwrap(),
        ProtocolVersion::V5,
    )
    .await;

    assert!(connected.is_err());
}

#[tokio::test]
async fn accepts_tls_12_clients_limited_to_the_cipher_suite_of_microcontrollers() {
    let authority = Authority::new("Test CA");
    let address = start_tls(
        AllowAll,
        tls::server_config(authority.server_identity(), ClientAuth::None).unwrap(),
    )
    .await;
    #[expect(deprecated, reason = "the test pins ring's cipher suite list")]
    let ring = ring::default_provider();
    let provider = CryptoProvider {
        cipher_suites: vec![ring::cipher_suite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256],
        ..ring
    };
    let embedded = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&TLS12])
        .unwrap()
        .with_root_certificates(authority.roots())
        .with_no_client_auth();

    let client = connect_tls(address, "localhost", embedded, ProtocolVersion::V311)
        .await
        .unwrap();

    client.publish(Publish::new("tls12/hello", "mbed")).await.unwrap();
}

#[tokio::test]
async fn mutual_tls_requires_a_certificate_from_the_trusted_authority() {
    let servers = Authority::new("Server CA");
    let devices = Authority::new("Device CA");
    let strangers = Authority::new("Stranger CA");
    let server = tls::server_config(servers.server_identity(), ClientAuth::Required(devices.roots())).unwrap();
    let address = start_tls(CertificateHolders, server).await;

    let without_certificate = tls::client_config(servers.roots(), None).unwrap();
    assert!(
        connect_tls(address, "localhost", without_certificate, ProtocolVersion::V5)
            .await
            .is_err()
    );

    let stranger = tls::client_config(servers.roots(), Some(strangers.client_identity("device-1"))).unwrap();
    assert!(
        connect_tls(address, "localhost", stranger, ProtocolVersion::V5)
            .await
            .is_err()
    );

    let device = tls::client_config(servers.roots(), Some(devices.client_identity("device-1"))).unwrap();
    let client = connect_tls(address, "localhost", device, ProtocolVersion::V5)
        .await
        .unwrap();
    assert!(client.is_connected());
}

#[tokio::test]
async fn optional_client_certificates_leave_the_decision_to_the_handler() {
    let servers = Authority::new("Server CA");
    let devices = Authority::new("Device CA");
    let strangers = Authority::new("Stranger CA");
    let server = tls::server_config(servers.server_identity(), ClientAuth::Optional(devices.roots())).unwrap();
    let address = start_tls(CertificateHolders, server).await;

    let without_certificate = tls::client_config(servers.roots(), None).unwrap();
    assert!(matches!(
        connect_tls(address, "localhost", without_certificate, ProtocolVersion::V5).await,
        Err(Error::ConnectionRefused(ReasonCode::NotAuthorized))
    ));

    let stranger = tls::client_config(servers.roots(), Some(strangers.client_identity("device-1"))).unwrap();
    assert!(
        connect_tls(address, "localhost", stranger, ProtocolVersion::V5)
            .await
            .is_err()
    );

    let device = tls::client_config(servers.roots(), Some(devices.client_identity("device-1"))).unwrap();
    let client = connect_tls(address, "localhost", device, ProtocolVersion::V5)
        .await
        .unwrap();
    assert!(client.is_connected());
}

#[test]
fn rejects_files_without_certificates_or_keys() {
    let authority = Authority::new("Test CA");
    let identity_pem = authority.issuer.pem();

    assert!(Identity::from_pem(b"", b"").is_err());
    assert!(Identity::from_pem(identity_pem.as_bytes(), b"not a key").is_err());
    assert!(tls::roots_from_pem(b"-----BEGIN NOTHING-----").is_err());
    assert!(tls::roots_from_pem_file("missing-ca.pem").is_err());
    assert!(!tls::public_roots().is_empty());
}
