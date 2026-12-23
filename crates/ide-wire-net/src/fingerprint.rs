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
