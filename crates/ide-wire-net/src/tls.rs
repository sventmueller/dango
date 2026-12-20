use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rustls::client::ResolvesClientCert;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::sign::CertifiedKey;
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};

/// The SHA-256 of a server certificate's DER, which a paired device pins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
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

/// The certificate a device shows a server that asks for one, and whether the server did.
#[derive(Debug)]
pub(crate) struct Shows {
    key: Option<Arc<CertifiedKey>>,
    asked: AtomicBool,
}

impl Shows {
    pub(crate) fn new(key: Option<Arc<CertifiedKey>>) -> Arc<Shows> {
        Arc::new(Shows {
            key,
            asked: AtomicBool::new(false),
        })
    }

    /// Whether the server asked for a certificate, which one from before key pairs never does.
    pub(crate) fn was_asked(&self) -> bool {
        self.asked.load(Ordering::Acquire)
    }
}

impl ResolvesClientCert for Shows {
    fn resolve(&self, _issuers: &[&[u8]], _schemes: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        self.asked.store(true, Ordering::Release);
        self.key.clone()
    }

    fn has_certs(&self) -> bool {
        self.key.is_some()
    }
}

/// A TLS 1.3 client configuration that trusts by `pin` and shows what `shows` holds, with the verifier that tells
/// which certificate it saw.
pub(crate) fn client_config(
    pin: Pin,
    shows: Arc<Shows>,
) -> Result<(Arc<ClientConfig>, Arc<PinVerifier>), rustls::Error> {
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
        .with_client_cert_resolver(shows);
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

#[cfg(any(feature = "server", test))]
mod server {
    use std::io::{self, Write as _};
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use rustls::client::danger::HandshakeSignatureValid;
    use rustls::crypto::CryptoProvider;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, UnixTime};
    use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
    use rustls::{CertificateError, DigitallySignedStruct, DistinguishedName, ServerConfig, SignatureScheme};

    use super::Fingerprint;
    use crate::keys::PublicKey;

    const CERTIFICATE: &str = "certificate.der";
    const KEY: &str = "certificate-key.der";

    /// The server's certificate and key, made once and kept in its folder, so paired devices keep their pin.
    pub struct ServerIdentity {
        certificate: Vec<u8>,
        key: Vec<u8>,
    }

    impl ServerIdentity {
        /// The identity kept in `dir`, made there first when there is none; the folder is the server's alone. One that
        /// cannot be read, or is there by half, is an error, as a new one locks every paired device out.
        pub fn load_or_create(dir: &Path) -> io::Result<ServerIdentity> {
            std::fs::create_dir_all(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            let (certificate, key) = (dir.join(CERTIFICATE), dir.join(KEY));
            match (read(&certificate)?, read(&key)?) {
                (Some(certificate), Some(key)) => Ok(ServerIdentity { certificate, key }),
                (None, None) => ServerIdentity::make(&certificate, &key),
                // The key takes its place only once the certificate was written whole beside its own.
                (None, Some(key)) if beside(&certificate).exists() => {
                    std::fs::rename(beside(&certificate), &certificate)?;
                    let certificate = std::fs::read(&certificate)?;
                    Ok(ServerIdentity { certificate, key })
                }
                (None, _) => Err(half(&certificate)),
                (_, None) => Err(half(&key)),
            }
        }

        /// Makes the identity in the two files, so that a crash leaves none or one the next start completes.
        fn make(certificate: &Path, key: &Path) -> io::Result<ServerIdentity> {
            let made =
                rcgen::generate_simple_self_signed(vec![crate::SERVER_NAME.to_string()]).map_err(io::Error::other)?;
            let identity = ServerIdentity {
                certificate: made.cert.der().to_vec(),
                key: made.signing_key.serialize_der(),
            };
            write_beside(certificate, &identity.certificate)?;
            write_private(key, &identity.key)?;
            std::fs::rename(beside(certificate), certificate)?;
            Ok(identity)
        }

        pub fn fingerprint(&self) -> Fingerprint {
            Fingerprint::of(&self.certificate)
        }
    }

    /// What the file at `path` holds, `None` where there is none.
    fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io::Error::new(error.kind(), format!("{}: {error}", path.display()))),
        }
    }

    fn half(missing: &Path) -> io::Error {
        let why = format!(
            "{} is missing beside the other half of the server's identity",
            missing.display()
        );
        io::Error::new(io::ErrorKind::InvalidData, why)
    }

    /// The file that takes the place of `path` once it is whole.
    fn beside(path: &Path) -> PathBuf {
        path.with_extension("new")
    }

    /// Writes `bytes` to `path` readable by this user alone, through a file beside it so a crash leaves no half.
    pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
        write_beside(path, bytes)?;
        std::fs::rename(beside(path), path)
    }

    fn write_beside(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = std::fs::File::options()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(beside(path))?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    /// Takes any self-signed Ed25519 certificate whose holder signs the handshake with its key. Who that is and
    /// whether it may come in, the server's list of devices decides once the handshake is over, so neither issuer, name
    /// nor dates count.
    #[derive(Debug)]
    struct DeviceVerifier {
        provider: Arc<CryptoProvider>,
    }

    impl ClientCertVerifier for DeviceVerifier {
        /// A device from before key pairs shows none.
        fn client_auth_mandatory(&self) -> bool {
            false
        }

        fn root_hint_subjects(&self) -> &[DistinguishedName] {
            &[]
        }

        fn verify_client_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _now: UnixTime,
        ) -> Result<ClientCertVerified, rustls::Error> {
            match PublicKey::of_certificate(end_entity) {
                Some(_) => Ok(ClientCertVerified::assertion()),
                None => Err(CertificateError::BadEncoding.into()),
            }
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Err(CertificateError::BadSignature.into())
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            let algorithms = &self.provider.signature_verification_algorithms;
            rustls::crypto::verify_tls13_signature(message, cert, dss, algorithms)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ED25519]
        }
    }

    /// A TLS 1.3 server configuration that shows `identity` and asks devices for a certificate, which they may lack.
    pub fn server_config(identity: &ServerIdentity) -> Result<Arc<ServerConfig>, rustls::Error> {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key.clone()));
        let provider = super::provider();
        let verifier = Arc::new(DeviceVerifier {
            provider: Arc::clone(&provider),
        });
        let config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(verifier)
            .with_single_cert(vec![CertificateDer::from(identity.certificate.clone())], key)?;
        Ok(Arc::new(config))
    }
}

#[cfg(any(feature = "server", test))]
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

    #[cfg(any(feature = "server", test))]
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

    #[cfg(any(feature = "server", test))]
    #[test]
    fn an_identity_that_cannot_be_read_or_is_half_gone_is_never_replaced() {
        let dir = std::env::temp_dir().join(format!("ide-wire-net-kept-{}", std::process::id()));
        let load = || ServerIdentity::load_or_create(&dir).map(|identity| identity.fingerprint());
        let first = load().unwrap();
        for name in ["certificate.der", "certificate-key.der"] {
            let (file, away) = (dir.join(name), dir.join("away"));
            std::fs::rename(&file, &away).unwrap();
            assert!(load().is_err(), "{name} is gone");
            std::fs::create_dir(&file).unwrap();
            assert!(load().is_err(), "{name} cannot be read");
            std::fs::remove_dir(&file).unwrap();
            std::fs::rename(&away, &file).unwrap();
            assert_eq!(load().unwrap(), first);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(any(feature = "server", test))]
    #[test]
    fn an_identity_whose_making_a_crash_cut_short_is_completed() {
        let dir = std::env::temp_dir().join(format!("ide-wire-net-crash-{}", std::process::id()));
        let load = || ServerIdentity::load_or_create(&dir).map(|identity| identity.fingerprint());
        let first = load().unwrap();
        std::fs::rename(dir.join("certificate.der"), dir.join("certificate.new")).unwrap();
        assert_eq!(load().unwrap(), first, "before the certificate took its place");
        std::fs::rename(dir.join("certificate.der"), dir.join("certificate.new")).unwrap();
        std::fs::remove_file(dir.join("certificate-key.der")).unwrap();
        assert!(load().is_ok(), "before the key did, nobody knows the identity yet");
        assert!(load().is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod device_tests {
    use rustls::{ClientConnection, ConnectionCommon, ServerConnection, SideData};

    use super::*;
    use crate::keys::{KeyPair, PublicKey};

    /// Hands what `from` has to send to `to`.
    fn pass<F: SideData, T: SideData>(
        from: &mut ConnectionCommon<F>,
        to: &mut ConnectionCommon<T>,
    ) -> Result<(), rustls::Error> {
        let mut bytes = Vec::new();
        while from.wants_write() {
            from.write_tls(&mut bytes).unwrap();
        }
        let mut bytes = bytes.as_slice();
        while !bytes.is_empty() {
            to.read_tls(&mut bytes).unwrap();
            to.process_new_packets()?;
        }
        Ok(())
    }

    /// The key the server takes a device for that shows `certified`.
    fn shown(certified: Option<Arc<CertifiedKey>>) -> Result<Option<PublicKey>, rustls::Error> {
        let dir = std::env::temp_dir().join(format!(
            "wire-net-tls-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let identity = ServerIdentity::load_or_create(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let shows = Shows::new(certified);
        let (config, _) = client_config(Pin::Exactly(identity.fingerprint()), Arc::clone(&shows))?;
        let name = ServerName::try_from(crate::SERVER_NAME).unwrap();
        let mut client = ClientConnection::new(config, name)?;
        let mut server = ServerConnection::new(server_config(&identity)?)?;
        while client.is_handshaking() || server.is_handshaking() {
            pass(&mut client, &mut server)?;
            pass(&mut server, &mut client)?;
        }
        assert!(shows.was_asked());
        let certificates = server.peer_certificates().unwrap_or_default();
        Ok(certificates.first().and_then(PublicKey::of_certificate))
    }

    #[test]
    fn the_server_takes_a_device_for_the_key_it_signs_the_handshake_with() {
        let (mine, other) = (KeyPair::new().unwrap(), KeyPair::new().unwrap());
        assert_eq!(shown(Some(mine.certified().unwrap())), Ok(Some(mine.public())));
        assert_eq!(shown(None), Ok(None), "a device from before key pairs");
        let stolen = CertifiedKey::new(
            mine.certified().unwrap().cert.clone(),
            Arc::clone(&other.certified().unwrap().key),
        );
        assert_eq!(
            shown(Some(Arc::new(stolen))),
            Err(rustls::Error::InvalidCertificate(CertificateError::BadSignature)),
            "another device's certificate without its private key"
        );
    }
}
