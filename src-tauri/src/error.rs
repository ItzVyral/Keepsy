//! Application-wide error type.
//!
//! Every command returns `AppResult<T>`. Errors are serialised as
//! `{ code, message }` where `message` is written for end users (French),
//! never containing secrets.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    NotConfigured(String),
    #[error("{0}")]
    Integration(String),
    #[error("{0}")]
    Filesystem(String),
    #[error("Erreur de base de données : {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Secret(String),
    #[error("{0}")]
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Validation(_) => "validation",
            AppError::NotFound(_) => "not_found",
            AppError::NotConfigured(_) => "not_configured",
            AppError::Integration(_) => "integration",
            AppError::Filesystem(_) => "filesystem",
            AppError::Database(_) => "database",
            AppError::Network(_) => "network",
            AppError::Secret(_) => "secret",
            AppError::Internal(_) => "internal",
        }
    }

    pub fn validation(msg: impl Into<String>) -> Self {
        AppError::Validation(msg.into())
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        AppError::NotFound(msg.into())
    }
    pub fn integration(msg: impl Into<String>) -> Self {
        AppError::Integration(msg.into())
    }
    pub fn fs(msg: impl Into<String>) -> Self {
        AppError::Filesystem(msg.into())
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        AppError::Internal(msg.into())
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ErrorPayload {
            code: self.code().to_string(),
            message: crate::logging::redact(&self.to_string()),
        }
        .serialize(s)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        let msg = match e.kind() {
            NotFound => "Fichier ou dossier introuvable.".to_string(),
            PermissionDenied => "Accès refusé : Keepsy n'a pas les droits sur ce fichier ou dossier.".to_string(),
            AlreadyExists => "Un fichier portant ce nom existe déjà à la destination.".to_string(),
            _ => format!("Erreur de fichier : {e}"),
        };
        AppError::Filesystem(msg)
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        let msg = if e.is_timeout() {
            "Le service n'a pas répondu à temps. Vérifiez qu'il est démarré et accessible.".to_string()
        } else if e.is_connect() {
            "Connexion impossible. Vérifiez l'adresse, le port et que le service est en cours d'exécution.".to_string()
        } else if e.is_decode() {
            "Réponse inattendue du service (format non reconnu). Vérifiez l'URL et la version du service.".to_string()
        } else if let Some(status) = e.status() {
            http_status_message(status.as_u16())
        } else {
            format!("Erreur réseau : {}", e.without_url())
        };
        AppError::Network(msg)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Internal(format!("Données invalides : {e}"))
    }
}

impl From<keyring::Error> for AppError {
    fn from(e: keyring::Error) -> Self {
        AppError::Secret(format!("Coffre-fort Windows : {e}"))
    }
}

impl From<url::ParseError> for AppError {
    fn from(_: url::ParseError) -> Self {
        AppError::Validation("Adresse invalide. Exemple attendu : http://localhost:8080".into())
    }
}

pub fn http_status_message(code: u16) -> String {
    match code {
        400 => "Requête refusée par le service (400). Paramètres invalides.".into(),
        401 => "Identifiants ou clé API refusés (401). Vérifiez la clé saisie.".into(),
        403 => "Accès interdit (403). Vérifiez la clé API ou les identifiants.".into(),
        404 => "Ressource introuvable (404). Vérifiez l'URL (port, chemin de base).".into(),
        429 => "Trop de requêtes (429). Le service limite le débit, réessayez dans un instant.".into(),
        500..=599 => format!("Le service a rencontré une erreur interne ({code})."),
        _ => format!("Le service a répondu avec le code {code}."),
    }
}
