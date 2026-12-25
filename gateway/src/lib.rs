//! Публичный RPC-шлюз Obsidian.
//!
//! Проксирует JSON-RPC запросы к локальной ноде, добавляя:
//! - аутентификацию по API-ключу (заголовок `X-API-Key`);
//! - rate-limit по ключу или IP (фиксированное минутное окно);
//! - CORS для браузерных клиентов;
//! - whitelist методов (опасные методы ноды наружу не отдаются);
//! - вебхуки: фоновый оповещатель о новых блоках и подтверждённых транзакциях
//!   (`tx_confirmed`) с HMAC-подписью.

pub mod auth;
pub mod config;
pub mod invoices;
pub mod proxy;
pub mod ratelimit;
pub mod txwatch;
pub mod upstream;
pub mod webhooks;