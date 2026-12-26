use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

fn default_listen() -> String {
    "127.0.0.1:18090".into()
}
fn default_upstream() -> String {
    "http://127.0.0.1:18089".into()
}
fn default_rpm() -> u32 {
    60
}
fn default_poll_sec() -> u64 {
    10
}
fn default_events() -> Vec<String> {
    vec!["new_block".into()]
}
fn default_invoice_ttl_sec() -> u64 {
    3600
}
fn default_invoice_poll_sec() -> u64 {
    5
}
fn default_invoice_confirmations() -> u32 {
    1
}

pub fn default_methods() -> Vec<String> {
    vec![
        "get_info".into(),
        "get_block".into(),
        "get_tx".into(),
        "get_recent_blocks".into(),
        "get_utxo".into(),
        "get_txpool".into(),
        "get_balance".into(),
        "send".into(),
        "scan".into(),
        "get_deposits_address".into(),
        "get_deposits_payments".into(),
    ]
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApiKey {
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rate_limit_per_minute: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Webhook {
    pub url: String,
    pub secret: String,
    #[serde(default = "default_events")]
    pub events: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    #[serde(default = "default_listen")]
    pub listen: String,
    #[serde(default = "default_upstream")]
    pub upstream: String,
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    #[serde(default)]
    pub api_keys: Vec<ApiKey>,
    #[serde(default = "default_rpm")]
    pub rate_limit_per_minute: u32,
    #[serde(default)]
    pub require_api_key: Option<bool>,
    #[serde(default = "default_methods")]
    pub methods: Vec<String>,
    #[serde(default)]
    pub webhooks: Vec<Webhook>,
    #[serde(default = "default_poll_sec")]
    pub webhook_poll_sec: u64,
    #[serde(default = "default_invoice_ttl_sec")]
    pub invoice_ttl_sec: u64,
    #[serde(default = "default_invoice_poll_sec")]
    pub invoice_poll_sec: u64,
    #[serde(default = "default_invoice_confirmations")]
    pub invoice_default_confirmations: u32,
    #[serde(default)]
    pub invoice_allow_private_callbacks: bool,
}

impl Config {
    pub fn require_api_key(&self) -> bool {
        self.require_api_key.unwrap_or(true)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.require_api_key() && self.api_keys.is_empty() {
            return Err(
                "require_api_key=true, но не задано ни одного API-ключа (api_keys)".into(),
            );
        }
        let mut seen = HashSet::new();
        for k in &self.api_keys {
            if k.key.len() < 16 {
                return Err(format!(
                    "API-ключ '{}' слишком короткий: минимум 16 символов",
                    if k.name.is_empty() { "<без имени>" } else { &k.name }
                ));
            }
            if !seen.insert(k.key.clone()) {
                return Err("Встретились дублирующиеся API-ключи".into());
            }
        }
        for w in &self.webhooks {
            if !(w.url.starts_with("https://") || w.url.starts_with("http://")) {
                return Err(format!("Некорректный URL вебхука: {}", w.url));
            }
            if w.secret.len() < 16 {
                return Err("Секрет вебхука слишком короткий: минимум 16 символов".into());
            }
        }
        if self.methods.is_empty() {
            return Err("Whitelist методов пуст — шлюз не будет ничего проксировать".into());
        }
        if self.listen.parse::<std::net::SocketAddr>().is_err() {
            return Err(format!("Некорректный адрес listen: {}", self.listen));
        }
        if self.invoice_poll_sec == 0 {
            return Err("invoice_poll_sec не может быть нулевым".into());
        }
        if self.invoice_ttl_sec < 60 {
            return Err("invoice_ttl_sec должен быть не меньше 60 секунд".into());
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Config, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("не удалось прочитать конфиг {}: {e}", path.display()))?;
        let cfg: Config = serde_json::from_str(&text)
            .map_err(|e| format!("не удалось разобрать конфиг {}: {e}", path.display()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn cors_allowed(&self, origin: &str) -> bool {
        !self.allowed_origins.is_empty()
            && self
                .allowed_origins
                .iter()
                .any(|o| o == "*" || o.eq_ignore_ascii_case(origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_cfg() -> Config {
        serde_json::from_str("{}").unwrap()
    }

    #[test]
    fn defaults_sane() {
        let cfg = base_cfg();
        assert_eq!(cfg.listen, "127.0.0.1:18090");
        assert_eq!(cfg.upstream, "http://127.0.0.1:18089");
        assert!(cfg.require_api_key());
        assert!(cfg.methods.contains(&"mine_block".to_string()) == false);
        assert!(cfg.methods.contains(&"get_info".to_string()));
    }

    #[test]
    fn validate_requires_keys() {
        let cfg = base_cfg();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn validate_accepts_key() {
        let cfg: Config = serde_json::from_str(
            r#"{"api_keys":[{"key":"k0123456789abcdef","name":"test"}]}"#,
        )
        .unwrap();
        cfg.validate().unwrap();
    }

    #[test]
    fn validate_rejects_short_key_and_dupes() {
        let cfg: Config = serde_json::from_str(r#"{"api_keys":[{"key":"short"}]}"#).unwrap();
        assert!(cfg.validate().is_err());

        let cfg: Config = serde_json::from_str(
            r#"{"api_keys":[{"key":"k0123456789abcdef"},{"key":"k0123456789abcdef"}]}"#,
        )
        .unwrap();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn validate_rejects_bad_webhook() {
        let cfg: Config = serde_json::from_str(
            r#"{"api_keys":[{"key":"k0123456789abcdef"}],
                "webhooks":[{"url":"ftp://x","secret":"secret0123456789abcdef"}]}"#,
        )
        .unwrap();
        assert!(cfg.validate().is_err());

        let cfg: Config = serde_json::from_str(
            r#"{"api_keys":[{"key":"k0123456789abcdef"}],
                "webhooks":[{"url":"https://x.example/hook","secret":"secret0123456789abcdef"}]}"#,
        )
        .unwrap();
        cfg.validate().unwrap();
    }

    #[test]
    fn cors_logic() {
        let mut cfg = base_cfg();
        assert!(!cfg.cors_allowed("https://example.com"));
        cfg.allowed_origins = vec!["https://example.com".into()];
        assert!(cfg.cors_allowed("https://example.com"));
        assert!(!cfg.cors_allowed("https://evil.com"));
        cfg.allowed_origins = vec!["*".into()];
        assert!(cfg.cors_allowed("https://anything.example"));
    }

    #[test]
    fn load_from_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gw.json");
        std::fs::write(
            &path,
            r#"{"api_keys":[{"key":"k0123456789abcdef","name":"t"}],"methods":["get_info"]}"#,
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.api_keys.len(), 1);
        assert!(Config::load(&dir.path().join("nope.json")).is_err());
    }
}