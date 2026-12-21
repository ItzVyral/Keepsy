//! Secrets (API keys, passwords) are stored in the Windows Credential Manager
//! through the `keyring` crate. They are never returned to the frontend: the UI
//! only learns whether a secret is set.

use crate::error::{AppError, AppResult};

const SERVICE: &str = "app.keepsy.desktop";

fn entry(name: &str) -> AppResult<keyring::Entry> {
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
        return Err(AppError::validation("Nom de secret invalide."));
    }
    Ok(keyring::Entry::new(SERVICE, name)?)
}

pub fn set(name: &str, value: &str) -> AppResult<()> {
    let value = value.trim();
    if value.is_empty() {
        return delete(name);
    }
    if value.len() > 4096 {
        return Err(AppError::validation("Valeur secrète trop longue."));
    }
    entry(name)?.set_password(value)?;
    Ok(())
}

pub fn get(name: &str) -> AppResult<Option<String>> {
    match entry(name)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn has(name: &str) -> bool {
    matches!(get(name), Ok(Some(_)))
}

pub fn delete(name: &str) -> AppResult<()> {
    match entry(name)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_bad_names() {
        assert!(super::entry("").is_err());
        assert!(super::entry("../x").is_err());
        assert!(super::entry("tmdb.api_key").is_ok());
    }
}

#[cfg(test)]
mod live {
    /// Manual check against the real Windows vault: `cargo test vault_has_tmdb -- --ignored`
    #[test]
    #[ignore]
    fn vault_has_tmdb() {
        let v = super::get("tmdb.api_key").unwrap();
        assert!(v.map(|s| s.len() >= 32).unwrap_or(false), "clé TMDB absente ou illisible");
    }
}
