use secrecy::{ExposeSecret, SecretString};
use std::collections::HashMap;
use std::sync::Mutex;

pub const SERVICE: &str = "com.aidp.desktop";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    NotFound,
    Unavailable(String),
}

/// Where keys are kept. Each entry has an account name; a connection's is its id.
pub trait SecretStore: Send + Sync {
    fn set_entry(&self, account: &str, value: &SecretString) -> Result<(), SecretError>;
    fn get_entry(&self, account: &str) -> Result<SecretString, SecretError>;
    /// Ok when there is none.
    fn delete_entry(&self, account: &str) -> Result<(), SecretError>;

    fn set(&self, id: u32, key: &SecretString) -> Result<(), SecretError> {
        self.set_entry(&connection(id), key)
    }
    fn get(&self, id: u32) -> Result<SecretString, SecretError> {
        self.get_entry(&connection(id))
    }
    fn delete(&self, id: u32) -> Result<(), SecretError> {
        self.delete_entry(&connection(id))
    }

    /// A value longer than one entry holds (Windows: 1,280 characters), in as many as it
    /// takes. The first one starts with how many there are.
    fn set_long(&self, account: &str, value: &SecretString) -> Result<(), SecretError> {
        let chars: Vec<char> = value.expose_secret().chars().collect();
        let parts: Vec<&[char]> = chars.chunks(PART_CHARS).collect();
        if parts.len() > MAX_PARTS {
            return Err(SecretError::Unavailable("that sign-in is too long to save".to_string()));
        }
        self.delete_long(account)?;
        // The first one last: until it is there, nothing is.
        for (i, part) in parts.iter().enumerate().rev() {
            let text: String = part.iter().collect();
            let text = if i == 0 { format!("{}:{text}", parts.len()) } else { text };
            self.set_entry(&format!("{account}.{i}"), &SecretString::from(text))?;
        }
        Ok(())
    }

    fn get_long(&self, account: &str) -> Result<SecretString, SecretError> {
        let first = self.get_entry(&format!("{account}.0"))?;
        let Some((count, text)) = first.expose_secret().split_once(':') else {
            return Err(SecretError::NotFound);
        };
        let count: usize = count.parse().map_err(|_| SecretError::NotFound)?;
        let mut whole = text.to_string();
        for i in 1..count.min(MAX_PARTS) {
            whole.push_str(self.get_entry(&format!("{account}.{i}"))?.expose_secret());
        }
        Ok(SecretString::from(whole))
    }

    fn delete_long(&self, account: &str) -> Result<(), SecretError> {
        (0..MAX_PARTS).try_for_each(|i| self.delete_entry(&format!("{account}.{i}")))
    }
}

const PART_CHARS: usize = 1_000;
const MAX_PARTS: usize = 12;

fn connection(id: u32) -> String {
    format!("connection-{id}")
}

pub struct Keychain;

impl Keychain {
    fn entry(account: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, account).map_err(|e| SecretError::Unavailable(e.to_string()))
    }
}

impl SecretStore for Keychain {
    fn set_entry(&self, account: &str, value: &SecretString) -> Result<(), SecretError> {
        Self::entry(account)?
            .set_password(value.expose_secret())
            .map_err(|e| SecretError::Unavailable(e.to_string()))
    }

    fn get_entry(&self, account: &str) -> Result<SecretString, SecretError> {
        match Self::entry(account)?.get_password() {
            Ok(pwd) => Ok(SecretString::from(pwd)),
            Err(keyring::Error::NoEntry) => Err(SecretError::NotFound),
            Err(e) => Err(SecretError::Unavailable(e.to_string())),
        }
    }

    fn delete_entry(&self, account: &str) -> Result<(), SecretError> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Unavailable(e.to_string())),
        }
    }
}

pub struct MemoryStore {
    map: Mutex<HashMap<String, String>>,
    failing: bool,
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            failing: false,
        }
    }
}

impl MemoryStore {
    pub fn failing() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            failing: true,
        }
    }

    pub fn contains(&self, id: u32) -> bool {
        self.map
            .lock()
            .map(|m| m.contains_key(&connection(id)))
            .unwrap_or(false)
    }

    pub fn len(&self) -> usize {
        self.map.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn remove(&self, id: u32) {
        if let Ok(mut m) = self.map.lock() {
            m.remove(&connection(id));
        }
    }
}

impl SecretStore for MemoryStore {
    fn set_entry(&self, account: &str, value: &SecretString) -> Result<(), SecretError> {
        if self.failing {
            return Err(SecretError::Unavailable("keychain locked".to_string()));
        }
        let mut map = self
            .map
            .lock()
            .map_err(|e| SecretError::Unavailable(e.to_string()))?;
        map.insert(account.to_string(), value.expose_secret().to_string());
        Ok(())
    }

    fn get_entry(&self, account: &str) -> Result<SecretString, SecretError> {
        let map = self
            .map
            .lock()
            .map_err(|e| SecretError::Unavailable(e.to_string()))?;
        match map.get(account) {
            Some(v) => Ok(SecretString::from(v.clone())),
            None => Err(SecretError::NotFound),
        }
    }

    fn delete_entry(&self, account: &str) -> Result<(), SecretError> {
        let mut map = self
            .map
            .lock()
            .map_err(|e| SecretError::Unavailable(e.to_string()))?;
        map.remove(account);
        Ok(())
    }
}

/// The last 4 characters of a key, or a mark that shows none of a short one. Never
/// empty: on a local address an empty hint means the server takes no key.
pub fn key_hint(key: &SecretString) -> String {
    let s = key.expose_secret();
    let char_count = s.chars().count();
    if char_count >= 12 {
        s.chars().skip(char_count - 4).collect()
    } else {
        "\u{2022}\u{2022}".to_string()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn key_hint_is_last_four_for_long_keys() {
        let key = SecretString::from("sk-or-v1-abcdef1234".to_string());
        assert_eq!(key_hint(&key), "1234");
    }

    #[test]
    fn key_hint_shows_nothing_of_a_short_key() {
        let key = SecretString::from("short".to_string());
        assert_eq!(key_hint(&key), "\u{2022}\u{2022}");
    }

    #[test]
    fn memory_store_round_trips_and_delete_is_idempotent() {
        let store = MemoryStore::default();
        let key = SecretString::from("secret-123".to_string());

        assert_eq!(store.len(), 0);
        assert!(!store.contains(1));

        store.set(1, &key).unwrap();
        assert_eq!(store.len(), 1);
        assert!(store.contains(1));

        let retrieved = store.get(1).unwrap();
        assert_eq!(retrieved.expose_secret(), "secret-123");

        store.delete(1).unwrap();
        assert_eq!(store.get(1).unwrap_err(), SecretError::NotFound);
        assert_eq!(store.len(), 0);

        // Delete is idempotent
        store.delete(1).unwrap();
    }

    #[test]
    fn a_long_secret_is_kept_in_parts() {
        let store = MemoryStore::default();
        let long = "é1:".repeat(1_500);
        store.set_long("mcp-1", &SecretString::from(long.clone())).unwrap();
        assert_eq!(store.len(), 5);
        assert_eq!(store.get_long("mcp-1").unwrap().expose_secret(), long);

        // A shorter one leaves nothing of it behind.
        store.set_long("mcp-1", &SecretString::from("short".to_string())).unwrap();
        assert_eq!(store.len(), 1);
        assert_eq!(store.get_long("mcp-1").unwrap().expose_secret(), "short");

        store.delete_long("mcp-1").unwrap();
        assert!(store.is_empty());
        assert_eq!(store.get_long("mcp-1").unwrap_err(), SecretError::NotFound);
        let huge = SecretString::from("x".repeat(20_000));
        assert!(store.set_long("mcp-1", &huge).is_err());
    }

    #[test]
    #[ignore]
    fn keychain_keeps_a_long_secret_on_this_machine() {
        let store = Keychain;
        let long = "x".repeat(4_500);
        store.set_long("test-long", &SecretString::from(long.clone())).unwrap();
        assert_eq!(store.get_long("test-long").unwrap().expose_secret(), long);
        store.delete_long("test-long").unwrap();
        assert_eq!(store.get_long("test-long").unwrap_err(), SecretError::NotFound);
    }

    #[test]
    fn failing_store_reports_unavailable() {
        let store = MemoryStore::failing();
        let key = SecretString::from("secret".to_string());
        let err = store.set(1, &key).unwrap_err();
        assert!(matches!(err, SecretError::Unavailable(_)));
    }

    #[test]
    #[ignore]
    fn keychain_round_trip_on_this_machine() {
        let store = Keychain;
        let id = 4_000_000_000;
        let key = SecretString::from("test-roundtrip-key".to_string());

        store.set(id, &key).unwrap();
        let got = store.get(id).unwrap();
        assert_eq!(got.expose_secret(), "test-roundtrip-key");

        store.delete(id).unwrap();
        let after = store.get(id);
        assert_eq!(after.unwrap_err(), SecretError::NotFound);
    }
}
