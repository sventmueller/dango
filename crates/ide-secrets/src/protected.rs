//! The data protection keychain, whose items belong to the signed app that made them (docs/phase-42.md, E608): another
//! program of the same user neither reads nor replaces nor deletes one, and macOS asks the user nothing.

use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::passwords::{
    PasswordOptions, delete_generic_password_options, generic_password, set_generic_password_options,
};
use zeroize::Zeroizing;

use crate::{NOT_FOUND, SecretError, SecretStore, Turn, Turns};

/// The items of this build of the app there. Only an app signed with its identifier and profile has any.
pub struct Protected {
    service: String,
    turns: Turns,
}

impl Protected {
    pub fn of_app() -> Protected {
        Protected {
            service: ide_core::identity::identity().keychain_service().to_owned(),
            turns: Turns::default(),
        }
    }

    fn item(&self, account: &str) -> PasswordOptions {
        let mut item = PasswordOptions::new_generic_password(&self.service, account);
        item.use_protected_keychain();
        item
    }
}

impl SecretStore for Protected {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let bytes = match generic_password(self.item(account)) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(e) if e.code() == NOT_FOUND => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let text = std::str::from_utf8(&bytes).map_err(|_| SecretError::other("the secret is damaged".into()))?;
        Ok(Some(text.to_owned()))
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        let mut item = self.item(account);
        // By default an item is closed while the screen is locked, when the server works on.
        let mode = ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly;
        item.set_access_control(SecAccessControl::create_with_protection(Some(mode), 0)?);
        Ok(set_generic_password_options(secret.as_bytes(), item)?)
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        match delete_generic_password_options(self.item(account)) {
            Err(e) if e.code() != NOT_FOUND => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.turns.take(account)
    }
}
