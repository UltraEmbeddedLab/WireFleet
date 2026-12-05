//! WireFleet's own certificate authority for devices. A device with a certificate from it presents
//! the certificate when it connects over TLS, instead of a token. The broker knows the device by
//! the certificate's SHA-256 fingerprint, so a replaced or removed certificate stops working at
//! once, without revocation lists the devices would have to fetch.

use std::fs;

use laravel::config::Section;
use laravel::config::app::App;
use laravel::container::singleton;
use laravel::str::{self, Uuid};
use laravel::time::{Timestamp, civil};
use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, SerialNumber,
};
use sha2::{Digest, Sha256};
use wirefleet_mqtt::tls::{self, RootCertStore};

use crate::config::mqtt::Mqtt;

/// How long a device certificate lasts. Devices often can't tell the date, so the broker is the
/// one that refuses an expired certificate, and a long life keeps devices online.
const DEVICE_CERTIFICATE_YEARS: i16 = 5;
const AUTHORITY_YEARS: i16 = 20;

/// The device certificate authority, when one is configured.
pub struct Certificates(Option<Authority>);

pub struct Authority {
    certificate: String,
    issuer: Issuer<'static, KeyPair>,
}

/// A certificate issued for a device, with the private key when WireFleet generated it.
pub struct Issued {
    pub certificate: String,
    pub private_key: Option<String>,
    pub fingerprint: String,
    pub expires_at: Timestamp,
}

#[singleton]
async fn certificates(mqtt: Section<Mqtt>, app: Section<App>) -> laravel::Result<Certificates> {
    let (Some(certificate), Some(key)) = (&mqtt.device_ca_certificate, &mqtt.device_ca_key) else {
        return Ok(Certificates(None));
    };
    let certificate = fs::read_to_string(app.base_path.join(certificate))?;
    let key = fs::read_to_string(app.base_path.join(key))?;

    Ok(Certificates(Some(Authority::from_pem(certificate, &key)?)))
}

impl Certificates {
    pub fn new(authority: Option<Authority>) -> Self {
        Self(authority)
    }

    pub fn authority(&self) -> Option<&Authority> {
        self.0.as_ref()
    }
}

impl Authority {
    pub fn from_pem(certificate: String, key: &str) -> laravel::Result<Self> {
        let issuer = Issuer::from_ca_cert_pem(&certificate, KeyPair::from_pem(key)?)?;
        Ok(Self { certificate, issuer })
    }

    /// A new authority, as its certificate and private key in PEM.
    pub fn generate(name: &str) -> laravel::Result<(String, String)> {
        let key = KeyPair::generate()?;
        let mut params = CertificateParams::default();
        params.distinguished_name.push(DnType::CommonName, name);
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        set_validity(&mut params, AUTHORITY_YEARS)?;

        Ok((params.self_signed(&key)?.pem(), key.serialize_pem()))
    }

    /// The roots the broker checks device certificates against.
    pub fn roots(&self) -> laravel::Result<RootCertStore> {
        Ok(tls::roots_from_pem(self.certificate.as_bytes())?)
    }

    /// Issues a certificate for a device: for the public key of a certificate signing request, so
    /// the private key never leaves the device, or else for a new key pair it returns too.
    pub fn issue(&self, device_id: Uuid, csr: Option<&str>) -> laravel::Result<Issued> {
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, device_id.to_string());
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        let expires_at = set_validity(&mut params, DEVICE_CERTIFICATE_YEARS)?;

        // Only the request's public key counts: the device's identity comes from WireFleet...
        let (certificate, private_key) = match csr {
            Some(csr) => {
                let request = CertificateSigningRequestParams::from_pem(csr)?;
                (params.signed_by(&request.public_key, &self.issuer)?, None)
            }
            None => {
                let key = KeyPair::generate()?;
                (params.signed_by(&key, &self.issuer)?, Some(key.serialize_pem()))
            }
        };

        Ok(Issued {
            fingerprint: fingerprint(certificate.der()),
            certificate: certificate.pem(),
            private_key,
            expires_at,
        })
    }
}

/// The SHA-256 fingerprint the broker knows a device certificate by.
pub fn fingerprint(der: &[u8]) -> String {
    hex::encode(Sha256::digest(der))
}

/// Makes a certificate valid from the start of today until the same day `years` later, in UTC,
/// with a random serial number, and returns its end.
fn set_validity(params: &mut CertificateParams, years: i16) -> laravel::Result<Timestamp> {
    let today = laravel::time::today();
    // The 29th of February doesn't come back every year...
    let end = civil::date(today.year() + years, today.month(), today.day().min(28));
    let date = |date: civil::Date| {
        rcgen::date_time_ymd(
            date.year().into(),
            date.month().unsigned_abs(),
            date.day().unsigned_abs(),
        )
    };
    params.not_before = date(today);
    params.not_after = date(end);

    // A serial number must be unique per authority, also when a device asks again with the same
    // key, and positive within 20 bytes...
    let mut serial = Sha256::digest(str::random(32))[..20].to_vec();
    serial[0] &= 0x7f;
    params.serial_number = Some(SerialNumber::from_slice(&serial));

    Ok(end.in_tz("UTC")?.timestamp())
}
