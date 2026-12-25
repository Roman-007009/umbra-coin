use serde_json::{json, Value};
use std::time::Duration;

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .expect("не удалось создать reqwest client")
}

/// Вызвать метод upstream-ноды, вернуть полный JSON-RPC ответ.
pub async fn call(
    http: &reqwest::Client,
    url: &str,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let resp = http
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("ошибка соединения с нодой: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("ошибка чтения ответа ноды: {e}"))?;
    if !status.is_success() {
        return Err(format!("нода ответила {status}: {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("некорректный JSON от ноды: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn call_returns_envelope() {
        // Заглушка ноды.
        let app = axum::Router::new().route(
            "/",
            axum::routing::post(|| async {
                axum::Json(json!({ "jsonrpc": "2.0", "id": 1, "result": { "height": 7 } }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let http = client();
        let v = call(&http, &format!("http://{addr}/"), "get_info", json!([])).await.unwrap();
        assert_eq!(v["result"]["height"], 7);

        // Несуществующий URL — ошибка, а не паника.
        assert!(call(&http, "http://127.0.0.1:1/", "get_info", json!([])).await.is_err());
    }
}