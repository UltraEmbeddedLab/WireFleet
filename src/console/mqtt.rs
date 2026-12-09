use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use laravel::Application;
use laravel::console::{Console, command};
use laravel::model::update;
use laravel::str::Uuid;

use crate::models::Device;
use crate::mqtt::{Authority, Certificates};

/// Where `mqtt:device-ca` keeps the device certificate authority, relative to the base path.
const AUTHORITY_CERTIFICATE: &str = "storage/mqtt/device-ca.pem";
const AUTHORITY_KEY: &str = "storage/mqtt/device-ca.key";

/// Create the certificate authority that issues device certificates.
#[command("mqtt:device-ca")]
async fn device_ca(app: &Application, console: &mut Console) -> laravel::Result<u8> {
    let base_path = &app.config().app.base_path;
    let (certificate, key) = (base_path.join(AUTHORITY_CERTIFICATE), base_path.join(AUTHORITY_KEY));
    if certificate.exists() || key.exists() {
        console.error(format!(
            "`{AUTHORITY_CERTIFICATE}` already exists. Replacing it stops every device certificate it issued, so delete it yourself first."
        ));
        return Ok(1);
    }

    let (certificate_pem, key_pem) = Authority::generate("WireFleet Device CA")?;
    if let Some(folder) = certificate.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(&certificate, certificate_pem)?;
    write_private(&key, key_pem)?;

    console.info(format!(
        "Created `{AUTHORITY_CERTIFICATE}` and its private key `{AUTHORITY_KEY}`."
    ));
    console.info(format!(
        "Add to .env, then restart WireFleet:\nMQTT_DEVICE_CA_CERT={AUTHORITY_CERTIFICATE}\nMQTT_DEVICE_CA_KEY={AUTHORITY_KEY}"
    ));
    console.warn("Keep the private key off backups and repositories: whoever has it can make devices.");

    Ok(0)
}

/// Issue a certificate for a device, and write it into a folder as `<device>.pem`, with the new
/// private key as `<device>.key` unless a certificate signing request was given.
#[command("mqtt:certificate")]
async fn certificate(
    /// The device's ID.
    device: Uuid,
    /// A certificate signing request in PEM, so the private key never leaves the device.
    #[arg(long, value_name = "FILE")]
    csr: Option<PathBuf>,
    /// The folder to write the files into.
    #[arg(long, value_name = "FOLDER", default_value = ".")]
    out: PathBuf,
    console: &mut Console,
) -> laravel::Result<u8> {
    let certificates = laravel::resolve::<Certificates>().await?;
    let Some(authority) = certificates.authority() else {
        console.error(
            "No device certificate authority: run `mqtt:device-ca` and set MQTT_DEVICE_CA_CERT / MQTT_DEVICE_CA_KEY.",
        );
        return Ok(1);
    };
    let Some(mut device) = Device::find(device).await? else {
        console.error(format!("No device has the ID {device}."));
        return Ok(1);
    };
    let csr = csr.map(fs::read_to_string).transpose()?;

    let issued = authority.issue(device.id, csr.as_deref())?;
    update!(device {
        certificate_fingerprint: Some(issued.fingerprint.clone()),
        certificate_expires_at: Some(issued.expires_at),
    })
    .await?;

    fs::create_dir_all(&out)?;
    let certificate = out.join(format!("{}.pem", device.id));
    fs::write(&certificate, &issued.certificate)?;
    console.info(format!("Wrote `{}`.", certificate.display()));
    if let Some(private_key) = &issued.private_key {
        let key = out.join(format!("{}.key", device.id));
        write_private(&key, private_key)?;
        console.info(format!(
            "Wrote `{}`. It's the device's secret: keep it out of repositories.",
            key.display()
        ));
    }
    console.info(format!(
        "Fingerprint {}. From now on {} connects over MQTT only with this certificate; a connection it has open stays until it reconnects.",
        issued.fingerprint, device.name
    ));

    Ok(0)
}

/// Writes a private key that only its owner may read, on systems with file permissions.
fn write_private(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // The mode applies only to new files, so a key written over an older one gets it too...
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(contents.as_ref())
}
