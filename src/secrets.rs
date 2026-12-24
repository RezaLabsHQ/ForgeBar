//! The AI key lives in the system's own keychain: Secret Service (GNOME Keyring,
//! KWallet) on Linux, Keychain on macOS, Credential Manager on Windows. Systems without
//! one fall back to the settings file, which only this user can read.

use crate::settings::AiSettings;

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(crate::APP_ID, "ai-api-key").map_err(|e| e.to_string())
}

/// These calls can wait on an unlock prompt, so never make them on the window's thread.
pub fn store(key: &str) -> Result<(), String> {
    entry()?.set_password(key).map_err(|e| e.to_string())
}

pub fn remove() -> Result<(), String> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn has_key(ai: &AiSettings) -> bool {
    ai.key_in_keychain || !ai.api_key.trim().is_empty()
}

/// A key can only hold visible ASCII, so it can never add lines to the request.
pub fn valid(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

pub fn api_key(ai: &AiSettings) -> Result<String, String> {
    let key = if ai.key_in_keychain {
        entry()?.get_password().map_err(|e| format!("Could not read the API key from your keychain: {e}"))?
    } else {
        ai.api_key.clone()
    };
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err("Add your API key in Settings > AI to use AI Chat.".into());
    }
    if !valid(&key) {
        return Err("The API key has characters that are not allowed. Enter it again in Settings > AI.".into());
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    /// Uses the real keychain, so it only runs when asked: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn keychain_round_trip() {
        let e = keyring::Entry::new("forgebar-test", "round-trip").unwrap();
        e.set_password("sk-test").unwrap();
        assert_eq!(e.get_password().unwrap(), "sk-test");
        e.delete_credential().unwrap();
        assert!(matches!(e.get_password(), Err(keyring::Error::NoEntry)));
    }

    #[test]
    fn keys_cannot_inject_request_lines() {
        assert!(super::valid("sk-Abc_123.x"));
        for bad in ["", "a b", "a\nurl = x", "a\"b", "a\\b", "clé"] {
            assert!(!super::valid(bad), "{bad:?}");
        }
    }
}
