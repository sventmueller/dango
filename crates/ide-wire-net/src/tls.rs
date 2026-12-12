use std::sync::{Arc, Mutex, PoisonError};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};

/// The SHA-256 of a server certificate's DER, which a paired device pins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    /// The fingerprint of `certificate`.
    pub fn of(certificate: &[u8]) -> Fingerprint {
        let digest = ring::digest::digest(&ring::digest::SHA256, certificate);
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(digest.as_ref());
        Fingerprint(bytes)
    }

    /// The fingerprint written as [`Fingerprint::to_hex`] does, `None` for anything else.
    pub fn from_hex(text: &str) -> Option<Fingerprint> {
        crate::unhex(text)?.try_into().ok().map(Fingerprint)
    }

    pub fn to_hex(self) -> String {
        crate::hex(&self.0)
    }
}

/// Which server certificate a client accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    /// Any, for pairing, which then binds the code to the TLS session instead.
    Pairing,
    /// Only the certificate with this fingerprint.
    Exactly(Fingerprint),
}

/// The client's verifier: it accepts by pin alone and remembers the certificate it saw.
#[derive(Debug)]
pub struct PinVerifier {
    pin: Pin,
    seen: Mutex<Option<Fingerprint>>,
    provider: Arc<CryptoProvider>,
}

impl PinVerifier {
    /// The fingerprint of the certificate the server showed, once the handshake got that far.
    pub fn seen(&self) -> Option<Fingerprint> {
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fingerprint = Fingerprint::of(end_entity);
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(fingerprint);
        match self.pin {
            Pin::Exactly(pinned) if pinned != fingerprint => Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            )),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[expect(
    deprecated,
    reason = "aws-lc-rs, the post-quantum provider, needs a C toolchain the iPhone and Linux builds avoid; ureq uses ring too"
)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A TLS 1.3 client configuration that trusts by `pin`, with the verifier that tells which certificate it saw.
pub fn client_config(pin: Pin) -> Result<(Arc<ClientConfig>, Arc<PinVerifier>), rustls::Error> {
    let provider = provider();
    let verifier = Arc::new(PinVerifier {
        pin,
        seen: Mutex::new(None),
        provider: Arc::clone(&provider),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier.clone())
        .with_no_client_auth();
    Ok((Arc::new(config), verifier))
}

/// Keying material both ends of one TLS session share and no other session has (RFC 8446 § 7.5), which binds the
/// device's proof and the pairing to the session they happen in.
pub fn exporter<D: rustls::SideData>(
    connection: &rustls::ConnectionCommon<D>,
    label: &str,
) -> Result<[u8; 32], rustls::Error> {
    connection.export_keying_material([0u8; 32], label.as_bytes(), None)
}

#[cfg(feature = "server")]
mod server {
    use std::io::{self, Write as _};
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    use std::path::Path;
    use std::sync::Arc;

    use rustls::ServerConfig;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

    use super::Fingerprint;

    const CERTIFICATE: &str = "certificate.der";
    const KEY: &str = "certificate-key.der";

    /// The server's certificate and key, made once and kept in its folder, so paired devices keep their pin.
    pub struct ServerIdentity {
        certificate: Vec<u8>,
        key: Vec<u8>,
    }

    impl ServerIdentity {
        /// The identity kept in `dir`, made there first when there is none; the folder is the server's alone.
        pub fn load_or_create(dir: &Path) -> io::Result<ServerIdentity> {
            std::fs::create_dir_all(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            if let (Ok(certificate), Ok(key)) = (std::fs::read(dir.join(CERTIFICATE)), std::fs::read(dir.join(KEY))) {
                return Ok(ServerIdentity { certificate, key });
            }
            let made =
                rcgen::generate_simple_self_signed(vec![crate::SERVER_NAME.to_string()]).map_err(io::Error::other)?;
            let identity = ServerIdentity {
                certificate: made.cert.der().to_vec(),
                key: made.signing_key.serialize_der(),
            };
            write_private(&dir.join(KEY), &identity.key)?;
            write_private(&dir.join(CERTIFICATE), &identity.certificate)?;
            Ok(identity)
        }

        pub fn fingerprint(&self) -> Fingerprint {
            Fingerprint::of(&self.certificate)
        }
    }

    /// Writes `bytes` to `path` readable by this user alone, through a file beside it so a crash leaves no half.
    pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let temporary = path.with_extension("new");
        let mut file = std::fs::File::options()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&temporary)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(temporary, path)
    }

    /// A TLS 1.3 server configuration that shows `identity` and asks clients for no certificate, since they prove
    /// their key in the first frame instead.
    pub fn server_config(identity: &ServerIdentity) -> Result<Arc<ServerConfig>, rustls::Error> {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key.clone()));
        let config = ServerConfig::builder_with_provider(super::provider())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(identity.certificate.clone())], key)?;
        Ok(Arc::new(config))
    }
}

#[cfg(feature = "server")]
pub use server::{ServerIdentity, server_config, write_private};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_reads_back_from_its_hex() {
        let fingerprint = Fingerprint::of(b"certificate");
        assert_eq!(Fingerprint::from_hex(&fingerprint.to_hex()), Some(fingerprint));
        assert_eq!(Fingerprint::from_hex("00"), None);
    }

    #[cfg(feature = "server")]
    #[test]
    fn the_identity_is_kept_private_and_stays_the_same() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("ide-wire-net-identity-{}", std::process::id()));
        let first = ServerIdentity::load_or_create(&dir).unwrap();
        let second = ServerIdentity::load_or_create(&dir).unwrap();
        assert_eq!(first.fingerprint(), second.fingerprint());
        let mode = std::fs::metadata(dir.join("certificate-key.der"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        assert!(server_config(&first).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}
