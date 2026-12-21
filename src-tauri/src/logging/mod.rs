//! Structured logging: rolling JSON file + in-memory ring buffer for the Logs page.
//! Every message goes through [`redact`] so secrets never reach disk or the UI.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use regex::Regex;
use serde::Serialize;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};
use ts_rs::TS;

const MAX_ENTRIES: usize = 2000;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    #[ts(type = "number")]
    pub ts: i64,
    pub level: String,
    pub target: String,
    pub message: String,
}

static BUFFER: LazyLock<Mutex<VecDeque<LogEntry>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(MAX_ENTRIES)));

static SECRET_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        // query string / form parameters
        (
            Regex::new(r"(?i)\b(api[_-]?key|apikey|token|access_token|password|passkey|x-plex-token|sid|secret)=([^&\s\x22']+)").unwrap(),
            "$1=***",
        ),
        // headers & JSON fields
        (
            Regex::new(r#"(?i)("?(?:x-api-key|api-key|authorization|password|token|apikey)"?\s*[:=]\s*"?)(?:Bearer\s+)?[^"\s,}&]+"#).unwrap(),
            "$1***",
        ),
        // bare long hex/base64-ish tokens (TMDB v4 tokens are JWTs)
        (Regex::new(r"eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+").unwrap(), "***"),
    ]
});

/// Removes anything that looks like a credential from `input`.
pub fn redact(input: &str) -> String {
    let mut out = input.to_string();
    for (re, rep) in SECRET_PATTERNS.iter() {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

struct BufferLayer;

#[derive(Default)]
struct MessageVisitor {
    message: String,
    fields: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.fields, " {}={:?}", field.name(), value);
        }
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.fields, " {}={}", field.name(), value);
        }
    }
}

impl<S: Subscriber> Layer<S> for BufferLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let target = meta.target();
        if !target.starts_with("keepsy") {
            return;
        }
        let mut v = MessageVisitor::default();
        event.record(&mut v);
        let entry = LogEntry {
            ts: chrono::Utc::now().timestamp_millis(),
            level: meta.level().to_string(),
            target: target.trim_start_matches("keepsy_lib::").to_string(),
            message: redact(&format!("{}{}", v.message, v.fields)),
        };
        if let Ok(mut buf) = BUFFER.lock() {
            if buf.len() >= MAX_ENTRIES {
                buf.pop_front();
            }
            buf.push_back(entry);
        }
    }
}

/// Writer wrapper that redacts each formatted line before it hits the file.
struct RedactingWriter<W: std::io::Write>(W);
impl<W: std::io::Write> std::io::Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let s = String::from_utf8_lossy(buf);
        self.0.write_all(redact(&s).as_bytes())?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

pub fn init(log_dir: &Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let _ = std::fs::create_dir_all(log_dir);
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("keepsy")
        .filename_suffix("log")
        .max_log_files(10)
        .build(log_dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let file_layer = tracing_subscriber::fmt::layer()
        .json()
        .with_ansi(false)
        .with_writer(move || RedactingWriter(writer.clone()));

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("keepsy_lib=debug,warn"));

    let console = tracing_subscriber::fmt::layer().with_target(true).compact();

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(console)
        .with(BufferLayer)
        .try_init();
    Some(guard)
}

fn level_rank(l: &str) -> u8 {
    match l.to_ascii_uppercase().as_str() {
        "ERROR" => 4,
        "WARN" => 3,
        "INFO" => 2,
        "DEBUG" => 1,
        _ => 0,
    }
}

#[tauri::command]
pub fn logs_get(min_level: Option<String>, query: Option<String>, limit: Option<usize>) -> Vec<LogEntry> {
    let min = level_rank(min_level.as_deref().unwrap_or("DEBUG"));
    let q = query.unwrap_or_default().to_lowercase();
    let limit = limit.unwrap_or(500).min(MAX_ENTRIES);
    let buf = BUFFER.lock().map(|b| b.clone()).unwrap_or_default();
    buf.into_iter()
        .rev()
        .filter(|e| level_rank(&e.level) >= min)
        .filter(|e| q.is_empty() || e.message.to_lowercase().contains(&q) || e.target.to_lowercase().contains(&q))
        .take(limit)
        .collect()
}

#[tauri::command]
pub fn logs_clear() {
    if let Ok(mut b) = BUFFER.lock() {
        b.clear();
    }
}

#[allow(dead_code)]
pub fn level_of(l: &Level) -> &'static str {
    match *l {
        Level::ERROR => "ERROR",
        Level::WARN => "WARN",
        Level::INFO => "INFO",
        Level::DEBUG => "DEBUG",
        Level::TRACE => "TRACE",
    }
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn redacts_query_keys() {
        let s = redact("GET http://x/api/v1/search?apikey=abcdef123&query=dune");
        assert!(!s.contains("abcdef123"));
        assert!(s.contains("query=dune"));
    }

    #[test]
    fn redacts_headers_and_json() {
        assert!(!redact(r#"{"password":"hunter2"}"#).contains("hunter2"));
        assert!(!redact("X-Api-Key: 0123456789abcdef").contains("0123456789abcdef"));
        assert!(!redact("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig").contains("eyJhbGci"));
    }

    #[test]
    fn leaves_plain_text_alone() {
        assert_eq!(redact("Téléchargement terminé : Dune"), "Téléchargement terminé : Dune");
    }
}
