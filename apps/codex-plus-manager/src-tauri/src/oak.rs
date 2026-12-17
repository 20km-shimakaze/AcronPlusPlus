//! Oak 中国区授权。桌面令牌仅在本次绑定期间保存在内存中。
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

const OAK_BASE: &str = "https://cn.oak.qingshukeji.top";
static BINDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OakBindingPayload {
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub model_list: String,
    pub revoke_pending: bool,
}
#[derive(Deserialize)]
struct Envelope<T> {
    #[serde(default)]
    success: bool,
    data: Option<T>,
}
#[derive(Deserialize)]
struct TokenData {
    token: String,
}
#[derive(Deserialize)]
struct KeyPage {
    #[serde(default)]
    items: Vec<OakKey>,
}
#[derive(Deserialize)]
struct OakKey {
    id: i64,
    #[serde(default)]
    name: String,
    status: i64,
    #[serde(default, alias = "expiredTime")]
    expired_time: i64,
    #[serde(default, alias = "unlimitedQuota")]
    unlimited_quota: bool,
    #[serde(default, alias = "remainQuota")]
    remain_quota: i64,
}
#[derive(Deserialize)]
struct RevealedKey {
    key: String,
}
#[derive(Deserialize)]
struct Policy {
    #[serde(default)]
    legacy: bool,
}
#[derive(Deserialize)]
struct KeyModels {
    #[serde(default)]
    models: Vec<KeyModel>,
}
#[derive(Deserialize)]
struct KeyModel {
    id: String,
    #[serde(default)]
    protocols: Vec<String>,
    #[serde(default)]
    verified: bool,
    #[serde(default, alias = "platformProtocols")]
    platform_protocols: Vec<String>,
}
fn challenge(value: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes()))
}
fn random_token() -> String {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}
fn parse_callback(line: &str, expected: &str) -> Option<Result<String, String>> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    if !target.starts_with("/callback?") {
        return None;
    }
    let uri = url::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if uri.path() != "/callback" {
        return None;
    }
    let query: HashMap<_, _> = uri.query_pairs().into_owned().collect();
    Some(
        if query.get("state").map(String::as_str) != Some(expected) {
            Err("Oak 授权状态校验失败，请重试".into())
        } else if query.contains_key("error") {
            Err("Oak 授权已取消".into())
        } else {
            query
                .get("code")
                .filter(|v| !v.is_empty())
                .cloned()
                .ok_or_else(|| "Oak 回调缺少授权码".into())
        },
    )
}
async fn wait_callback(listener: TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|_| "无法接收 Oak 回调")?;
        let read = async {
            let mut data = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let size = stream.read(&mut buf).await.ok()?;
                if size == 0 {
                    return None;
                }
                data.extend_from_slice(&buf[..size]);
                if data.len() >= 8192 {
                    return None;
                }
                if data.windows(2).any(|p| p == b"\r\n") {
                    return String::from_utf8(data)
                        .ok()?
                        .lines()
                        .next()
                        .map(str::to_owned);
                }
            }
        };
        let Ok(Some(line)) = tokio::time::timeout(Duration::from_secs(3), read).await else {
            continue;
        };
        let result = parse_callback(&line, state);
        let body = match &result {
            Some(Ok(_)) => "Oak 授权完成，请返回 Acron++。",
            Some(Err(_)) => "Oak 授权失败或已取消，请返回 Acron++。",
            None => "",
        };
        let response = format!(
            "HTTP/1.1 {} \r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
            if result.is_some() {
                "200 OK"
            } else {
                "404 Not Found"
            },
            body.len(),
            body
        );
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            stream.write_all(response.as_bytes()),
        )
        .await;
        if let Some(result) = result {
            return result;
        }
    }
}
async fn read_data<T: for<'de> Deserialize<'de>>(
    request: reqwest::RequestBuilder,
) -> Result<T, String> {
    let response = request
        .send()
        .await
        .map_err(|_| "Oak 网络请求失败，请重试")?;
    let status = response.status();
    let envelope: Envelope<T> = response
        .json()
        .await
        .map_err(|_| format!("Oak 响应格式异常（HTTP {status}）"))?;
    // 不回显服务端内容，避免错误消息意外包含凭据。
    if !status.is_success() || !envelope.success {
        return Err(format!(
            "Oak 请求失败（HTTP {status}），请检查账号授权和 Key 权限"
        ));
    }
    envelope.data.ok_or_else(|| "Oak 响应没有数据".into())
}
fn response_model(model: &KeyModel) -> bool {
    model.platform_protocols.iter().any(|p| p == "responses")
        || (model.verified && model.protocols.iter().any(|p| p == "responses"))
}
fn clean_models(models: Vec<String>) -> Vec<String> {
    let mut result = Vec::new();
    for model in models {
        let id = model.trim();
        if !id.is_empty()
            && !id.chars().any(|c| c.is_control() || c == ',')
            && !result.iter().any(|v| v == id)
        {
            result.push(id.to_owned());
        }
    }
    result
}
async fn binding(client: &reqwest::Client, token: &str) -> Result<OakBindingPayload, String> {
    let keys: KeyPage = read_data(
        client
            .get(format!("{OAK_BASE}/api/token/?p=1&size=100"))
            .bearer_auth(token),
    )
    .await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    for key in keys.items.into_iter().filter(|k| {
        k.status == 1
            && (k.expired_time <= 0 || k.expired_time > now)
            && (k.unlimited_quota || k.remain_quota > 0)
    }) {
        let policy: Policy = read_data(
            client
                .get(format!("{OAK_BASE}/api/hosting/tokens/{}/policy", key.id))
                .bearer_auth(token),
        )
        .await?;
        let models = if policy.legacy {
            read_data::<Vec<String>>(
                client
                    .get(format!("{OAK_BASE}/api/user/models"))
                    .bearer_auth(token),
            )
            .await?
        } else {
            let catalog: KeyModels = read_data(
                client
                    .get(format!("{OAK_BASE}/api/hosting/tokens/{}/models", key.id))
                    .bearer_auth(token),
            )
            .await?;
            catalog
                .models
                .into_iter()
                .filter(response_model)
                .map(|m| m.id)
                .collect()
        };
        let models = clean_models(models);
        let Some(model) = models.first() else {
            continue;
        };
        let revealed: RevealedKey = read_data(
            client
                .post(format!("{OAK_BASE}/api/token/{}/key", key.id))
                .bearer_auth(token),
        )
        .await?;
        let raw = revealed.key.trim();
        if raw.is_empty() {
            return Err("Oak 返回了空 API Key".into());
        }
        return Ok(OakBindingPayload {
            name: if key.name.trim().is_empty() {
                "Oak".into()
            } else {
                format!("Oak · {}", key.name)
            },
            base_url: format!("{OAK_BASE}/v1"),
            api_key: if raw.starts_with("sk-") {
                raw.to_owned()
            } else {
                format!("sk-{raw}")
            },
            model: model.clone(),
            revoke_pending: false,
            model_list: models.join("\n"),
        });
    }
    Err("Oak 账号没有可用的 Responses Key 或模型，请先在 Oak 网站配置。".into())
}
#[tauri::command]
pub async fn oak_bind_codex() -> Result<OakBindingPayload, String> {
    let _guard = BINDING
        .try_lock()
        .map_err(|_| "Oak 绑定正在进行，请完成浏览器授权")?;
    let verifier = random_token();
    let state = random_token();
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "无法监听 Oak 授权回调")?;
    let port = listener
        .local_addr()
        .map_err(|_| "无法读取回调端口")?
        .port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let mut auth = url::Url::parse(&format!("{OAK_BASE}/desktop/authorize"))
        .map_err(|_| "Oak 授权地址异常")?;
    auth.query_pairs_mut()
        .append_pair("redirect_uri", &redirect)
        .append_pair("code_challenge", &challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("device_name", "Acron++");
    crate::commands::open_url(auth.as_str()).map_err(|_| "无法打开系统浏览器")?;
    let code = tokio::time::timeout(Duration::from_secs(300), wait_callback(listener, &state))
        .await
        .map_err(|_| "Oak 授权已超时，请重试")??;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "无法初始化 Oak 连接")?;
    let issued: TokenData =
        read_data(client.post(format!("{OAK_BASE}/api/desktop/token")).json(
            &serde_json::json!({"code":code,"code_verifier":verifier,"redirect_uri":redirect}),
        ))
        .await?;
    if !issued
        .token
        .strip_prefix("nap_")
        .is_some_and(|s| s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err("Oak 返回的桌面令牌格式异常".into());
    }
    let result = binding(&client, &issued.token).await;
    // 成功和失败都会撤销临时授权。API Key 与桌面令牌相互独立。
    let response = client
        .delete(format!("{OAK_BASE}/api/desktop/token"))
        .bearer_auth(&issued.token)
        .send()
        .await;
    let revoked = match response {
        Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED => true,
        Ok(r) if r.status().is_success() => r
            .json::<Envelope<serde_json::Value>>()
            .await
            .is_ok_and(|body| body.success),
        _ => false,
    };
    finish_binding(result, revoked)
}

fn finish_binding(
    result: Result<OakBindingPayload, String>,
    revoked: bool,
) -> Result<OakBindingPayload, String> {
    if revoked {
        return result;
    }
    match result {
        Ok(mut payload) => {
            payload.revoke_pending = true;
            Ok(payload)
        }
        Err(message) => Err(format!(
            "{message}。请在 Oak 网站撤销本次 Acron++ 桌面授权。"
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_formats_and_unconfirmed_revocation() {
        for value in [
            serde_json::json!({"id":1,"status":1,"remainQuota":5,"expiredTime":123,"unlimitedQuota":true}),
            serde_json::json!({"id":1,"status":1,"remain_quota":5,"expired_time":123,"unlimited_quota":true}),
        ] {
            let key: OakKey = serde_json::from_value(value).unwrap();
            assert!(key.unlimited_quota);
            assert_eq!((key.remain_quota, key.expired_time), (5, 123));
        }
        let error = finish_binding(Err("failed".into()), false).err().unwrap();
        assert!(error.contains("撤销"));
    }

    #[tokio::test]
    async fn loopback_callback_returns_code_without_echoing_it() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { wait_callback(listener, "state").await });
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        stream
            .write_all(
                b"GET /callback?state=state&code=fixture HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await
            .unwrap();
        let mut page = String::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut page))
            .await
            .unwrap()
            .unwrap();
        assert!(page.contains("200 OK") && !page.contains("fixture"));
        assert_eq!(task.await.unwrap().unwrap(), "fixture");
    }

    #[test]
    fn pkce_matches_rfc7636() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(random_token().len(), 43);
    }
    #[test]
    fn callbacks_require_state_and_support_denial() {
        assert_eq!(
            parse_callback("GET /callback?code=ok&state=s HTTP/1.1", "s"),
            Some(Ok("ok".into()))
        );
        assert!(
            parse_callback("GET /callback?code=ok&state=x HTTP/1.1", "s")
                .unwrap()
                .is_err()
        );
        assert!(
            parse_callback(
                "GET /callback?code=ok&error=access_denied&state=s HTTP/1.1",
                "s"
            )
            .unwrap()
            .is_err()
        );
        assert!(parse_callback("POST /callback?code=ok&state=s HTTP/1.1", "s").is_none());
        assert!(parse_callback("GET /favicon.ico HTTP/1.1", "s").is_none());
    }
    #[test]
    fn only_verified_private_or_platform_responses_are_used() {
        let model = |verified, protocols, platform_protocols| KeyModel {
            id: "m".into(),
            verified,
            protocols,
            platform_protocols,
        };
        assert!(!response_model(&model(
            false,
            vec!["responses".into()],
            vec![]
        )));
        assert!(response_model(&model(
            true,
            vec!["responses".into()],
            vec![]
        )));
        assert!(response_model(&model(
            false,
            vec![],
            vec!["responses".into()]
        )));
        assert_eq!(
            clean_models(vec!["a".into(), " a ".into(), "b\nc".into(), "".into()]),
            vec!["a"]
        );
    }
}
