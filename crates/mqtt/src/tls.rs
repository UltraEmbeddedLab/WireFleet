//! TLS for the broker and the client, built on rustls. It uses the process-wide crypto provider
//! when the application installed one and `ring` otherwise.
//!
//! Only TLS 1.3 and TLS 1.2 with forward-secret AEAD cipher suites are offered. That suits modern
//! clients as well as embedded TLS stacks such as Mbed TLS, for which an ECDSA P-256 certificate
//! with `ECDHE-ECDSA-AES128-GCM-SHA256` is the lightest choice.

use std::path::Path;
use std::sync::Arc;

pub use rustls;
use rustls::crypto::{CryptoProvider, ring};
pub use rustls::pki_types::CertificateDer;
use rustls::pki_types::PrivateKeyDer;
use rustls::pki_types::pem::{self, PemObject};
use rustls::server::WebPkiClientVerifier;
pub use rustls::{ClientConfig, RootCertStore, ServerConfig};

use crate::Error;

/// A certificate chain, leaf first, and the private key of the leaf certificate.
pub struct Identity {
    certificate_chain: Vec<CertificateDer<'static>>,
    private_key: PrivateKeyDer<'static>,
}

impl Identity {
    pub fn from_pem_files(certificate_chain: impl AsRef<Path>, private_key: impl AsRef<Path>) -> Result<Self, Error> {
        Ok(Self {
            certificate_chain: non_empty(CertificateDer::pem_file_iter(certificate_chain)?)?,
            private_key: PrivateKeyDer::from_pem_file(private_key)?,
        })
    }

    pub fn from_pem(certificate_chain: &[u8], private_key: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            certificate_chain: non_empty(CertificateDer::pem_slice_iter(certificate_chain))?,
            private_key: PrivateKeyDer::from_pem_slice(private_key)?,
        })
    }
}

/// The certification authorities in a PEM file.
pub fn roots_from_pem_file(path: impl AsRef<Path>) -> Result<RootCertStore, Error> {
    roots(non_empty(CertificateDer::pem_file_iter(path)?)?)
}

pub fn roots_from_pem(pem: &[u8]) -> Result<RootCertStore, Error> {
    roots(non_empty(CertificateDer::pem_slice_iter(pem))?)
}

/// The certification authorities Mozilla trusts, for servers with publicly trusted certificates.
pub fn public_roots() -> RootCertStore {
    RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
}

/// A server configuration that presents `identity`. With `client_roots`, every client must also
/// present a certificate that one of them issued (mutual TLS).
pub fn server_config(identity: Identity, client_roots: Option<RootCertStore>) -> Result<ServerConfig, Error> {
    let builder = ServerConfig::builder_with_provider(provider()).with_safe_default_protocol_versions()?;
    let builder = match client_roots {
        Some(roots) => {
            let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider())
                .build()
                .map_err(|error| rustls::Error::General(error.to_string()))?;
            builder.with_client_cert_verifier(verifier)
        }
        None => builder.with_no_client_auth(),
    };

    Ok(builder.with_single_cert(identity.certificate_chain, identity.private_key)?)
}

/// A client configuration that trusts `roots` and, for mutual TLS, presents `identity`.
pub fn client_config(roots: RootCertStore, identity: Option<Identity>) -> Result<ClientConfig, Error> {
    let builder = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots);

    Ok(match identity {
        Some(identity) => builder.with_client_auth_cert(identity.certificate_chain, identity.private_key)?,
        None => builder.with_no_client_auth(),
    })
}

/// The process-wide provider when the application installed one, such as aws-lc-rs for
/// post-quantum key exchange, and ring otherwise.
fn provider() -> Arc<CryptoProvider> {
    CryptoProvider::get_default().cloned().unwrap_or_else(ring_provider)
}

#[expect(
    deprecated,
    reason = "ring lacks post-quantum key exchange, like the TLS stacks of microcontrollers"
)]
fn ring_provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

fn roots(certificates: Vec<CertificateDer<'static>>) -> Result<RootCertStore, Error> {
    let mut roots = RootCertStore::empty();
    for certificate in certificates {
        roots.add(certificate)?;
    }
    Ok(roots)
}

fn non_empty(
    certificates: impl Iterator<Item = Result<CertificateDer<'static>, pem::Error>>,
) -> Result<Vec<CertificateDer<'static>>, Error> {
    let certificates = certificates.collect::<Result<Vec<_>, _>>()?;
    if certificates.is_empty() {
        return Err(pem::Error::NoItemsFound.into());
    }
    Ok(certificates)
}
