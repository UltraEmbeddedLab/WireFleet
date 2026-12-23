use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::Page;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::audit;
use crate::config::mqtt::Mqtt;
use crate::http::handlers::workspaces::devices;
use crate::models::{Action, Device, DevicePolicy, User};
use crate::mqtt::{Certificates, Server};

#[laravel::input]
#[validate(authorize(DevicePolicy::update, route("device")))]
pub struct CertificateRequest {
    /// A certificate signing request in PEM, so the private key never leaves the device. Without
    /// one, WireFleet generates the key pair and shows its private key once.
    #[validate(max_length(16384))]
    csr: Option<String>,
}

/// Issues a certificate for a device, replacing the one it had. From then on the device connects
/// over MQTT only with the new certificate, and its open connection closes.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    certificates: Inject<Certificates>,
    server: Inject<Server>,
    mqtt: Section<Mqtt>,
    mut device: Device,
    Valid(input): Valid<CertificateRequest>,
) -> laravel::Result<Page> {
    let Some(authority) = certificates.authority() else {
        invalid!(csr => "Set up the device certificate authority first, with `mqtt:device-ca`.");
    };
    let csr = input.csr.as_deref().map(str::trim).filter(|csr| !csr.is_empty());
    let issued = match authority.issue(device.id, csr) {
        Ok(issued) => issued,
        Err(_) if csr.is_some() => {
            invalid!(csr => "This certificate signing request can't be read, or its signature doesn't match its key.");
        }
        Err(error) => return Err(error),
    };

    update!(device {
        certificate_fingerprint: Some(issued.fingerprint),
        certificate_expires_at: Some(issued.expires_at),
    })
    .await?;
    server.disconnect(device.id);
    let details = format!("Valid until {}", issued.expires_at.strftime("%Y-%m-%d"));
    audit::record(
        &user,
        device.workspace_id,
        Action::CertificateIssued,
        &device.name,
        &details,
    )
    .await?;

    // Rendered directly, like a new token, so the private key never touches the session store...
    Ok(devices::page(device, true, None, &mqtt).await?.with(
        "certificate",
        json!({ "certificate": issued.certificate, "private_key": issued.private_key }),
    ))
}

/// Removes a device's certificate, so it connects with its token again.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    server: Inject<Server>,
    mut device: Device,
) -> laravel::Result<Redirect> {
    user.authorize(DevicePolicy::update, &device).await?;

    update!(device {
        certificate_fingerprint: None::<String>,
        certificate_expires_at: None,
    })
    .await?;
    server.disconnect(device.id);
    audit::record(&user, device.workspace_id, Action::CertificateRemoved, &device.name, "").await?;

    Ok(redirect!(devices::show, &device))
}
