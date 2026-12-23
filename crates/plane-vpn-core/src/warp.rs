//! Cloudflare WARP (free, no account) registration client.
//!
//! The flow mirrors what the official 1.1.1.1 Android client and `wgcf` do:
//! generate an X25519 keypair, POST it to the Cloudflare client API, and turn
//! the returned WireGuard configuration into a [`WgConfig`].
//!
//! HTTPS uses `ureq` with the platform TLS backend (`native-tls`: SChannel on
//! Windows, OpenSSL on Linux, Security.framework on iOS), so the crate needs
//! no C toolchain or bundled TLS stack when cross-compiling for iOS.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::{
    decode_key_b64, encode_key_b64, format_endpoint_host, generate_keypair, normalize_endpoint,
    split_endpoint, WgConfig, DEFAULT_MTU,
};
use crate::util::{now_unix, rfc3339_now};

pub const DEFAULT_API_BASE: &str = "https://api.cloudflareclient.com";
/// Newest first. Older versions are tried if the API answers 404 (version removed).
pub const API_VERSIONS: [&str; 2] = ["v0a5641", "v0a2158"];
pub const DEFAULT_WARP_ENDPOINT: &str = "engage.cloudflareclient.com:2408";
pub const WARP_USER_AGENT: &str = "1.1.1.1/6.38.9-5641 (Android 16.0.0)";
pub const WARP_CLIENT_VERSION: &str = "a-6.38.9-5641";
pub const WARP_KEEPALIVE: u16 = 25;
pub const WARP_DNS: [&str; 2] = ["1.1.1.1", "1.0.0.1"];

/// The result of a successful WARP registration. Contains secrets
/// (`config.private_key`, `token`) — keep it on-device only.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpRegistration {
    /// WireGuard configuration ready to use.
    pub config: WgConfig,
    /// Cloudflare device id.
    pub device_id: String,
    /// Cloudflare bearer token for this device.
    pub token: String,
    /// Whether WARP is enabled for the device.
    #[serde(default = "default_true")]
    pub warp_enabled: bool,
    /// Cloudflare account type (`free`, `plus`, ...).
    #[serde(default)]
    pub account_type: String,
    /// Registration time (Unix seconds).
    #[serde(default)]
    pub registered_at: u64,
}

fn default_true() -> bool {
    true
}

/// Build the JSON body for `POST /{version}/reg`.
///
/// The field set intentionally matches the official app's request
/// (see `wgcf`'s `registrationRequest`): only these ten keys are sent.
pub fn registration_payload(public_key: &str, timestamp: &str) -> Value {
    json!({
        "key": public_key,
        "install_id": "",
        "fcm_token": "",
        "tos": timestamp,
        "model": "PC",
        "serial_number": "",
        "os_version": "16.0.0",
        "key_type": "curve25519",
        "tunnel_type": "wireguard",
        "locale": "en_US",
    })
}

#[derive(Debug, Deserialize)]
struct RegResponse {
    #[serde(default)]
    id: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    warp_enabled: Option<bool>,
    #[serde(default)]
    account: Option<RegAccount>,
    #[serde(default)]
    config: Option<RegConfig>,
}

#[derive(Debug, Deserialize)]
struct RegAccount {
    #[serde(default)]
    account_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RegConfig {
    interface: RegInterface,
    #[serde(default)]
    peers: Vec<RegPeer>,
}

#[derive(Debug, Deserialize)]
struct RegInterface {
    addresses: RegAddresses,
}

#[derive(Debug, Deserialize)]
struct RegAddresses {
    #[serde(default)]
    v4: String,
    #[serde(default)]
    v6: String,
}

#[derive(Debug, Deserialize)]
struct RegPeer {
    #[serde(default)]
    public_key: String,
    #[serde(default)]
    endpoint: RegEndpoint,
}

/// Endpoint object returned by the WARP API.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct RegEndpoint {
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    v4: String,
    #[serde(default)]
    v6: String,
    #[serde(default)]
    ports: Vec<i32>,
}

/// Turn the API's endpoint description into `host:port`.
///
/// Mirrors `wgcf`'s `WireGuardEndpoint`: an explicit `host` wins, otherwise the
/// IPv4 (or IPv6) literal is used with the first listed port, defaulting to 2408.
pub(crate) fn warp_endpoint_from_api(endpoint: &RegEndpoint) -> Result<String, String> {
    let port: u16 = endpoint
        .ports
        .first()
        .copied()
        .filter(|p| (1..=65_535).contains(p))
        .map(|p| p as u16)
        .unwrap_or(2408);

    if let Some(host) = endpoint.host.as_deref().map(str::trim).filter(|h| !h.is_empty()) {
        // `host` may already include a port.
        if split_endpoint(host).is_ok() {
            return normalize_endpoint(host);
        }
        return Ok(format_endpoint_host(host, port));
    }

    let raw = if !endpoint.v4.trim().is_empty() {
        endpoint.v4.trim()
    } else {
        endpoint.v6.trim()
    };
    if raw.is_empty() {
        return Err("Ответ Cloudflare не содержит адреса WireGuard-сервера".to_string());
    }
    let host = extract_host(raw)
        .ok_or_else(|| format!("Некорректный адрес сервера в ответе Cloudflare: «{raw}»"))?;
    Ok(format_endpoint_host(&host, port))
}

/// Extract a bare host from strings like `1.2.3.4`, `1.2.3.4:0`, `[v6]:0`, `v6/128`.
fn extract_host(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    if let Some(rest) = s.strip_prefix('[') {
        let (host, _) = rest.split_once(']')?;
        return host.parse::<Ipv6Addr>().ok().map(|ip| ip.to_string());
    }
    // Strip a trailing `:port` (the API returns e.g. `198.51.100.4:0`;
    // port 0 is valid there and means "use the default port").
    if let Some((host, port)) = s.rsplit_once(':') {
        let host_ok = host.parse::<Ipv4Addr>().is_ok() || host.parse::<Ipv6Addr>().is_ok();
        if host_ok && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return Some(host.to_string());
        }
    }
    // Address with CIDR suffix.
    let without_prefix = s.split('/').next().unwrap_or("").trim();
    without_prefix.parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

fn parse_addresses(addresses: &RegAddresses) -> Result<(Option<Ipv4Addr>, Option<Ipv6Addr>), String> {
    let v4_raw = addresses.v4.split('/').next().unwrap_or("").trim();
    let v4 = if v4_raw.is_empty() {
        None
    } else {
        Some(
            v4_raw
                .parse::<Ipv4Addr>()
                .map_err(|_| format!("Cloudflare вернул некорректный IPv4-адрес: «{}»", addresses.v4))?,
        )
    };
    let v6_raw = addresses.v6.split('/').next().unwrap_or("").trim();
    let v6 = if v6_raw.is_empty() {
        None
    } else {
        Some(
            v6_raw
                .parse::<Ipv6Addr>()
                .map_err(|_| format!("Cloudflare вернул некорректный IPv6-адрес: «{}»", addresses.v6))?,
        )
    };
    if v4.is_none() && v6.is_none() {
        return Err("Ответ Cloudflare не содержит адресов интерфейса WireGuard".to_string());
    }
    Ok((v4, v6))
}

fn build_registration(
    resp: RegResponse,
    private_key: String,
    public_key: String,
    endpoint_override: Option<&str>,
) -> Result<WarpRegistration, String> {
    if resp.id.trim().is_empty() {
        return Err("Ответ Cloudflare не содержит идентификатора устройства".to_string());
    }
    let cfg = resp
        .config
        .ok_or("Ответ Cloudflare не содержит конфигурации WireGuard (config)")?;
    let peer = cfg
        .peers
        .into_iter()
        .next()
        .ok_or("Ответ Cloudflare не содержит пира WireGuard")?;
    let api_endpoint = warp_endpoint_from_api(&peer.endpoint)?;
    let endpoint = match endpoint_override {
        Some(ep) => normalize_endpoint(ep)?,
        None => api_endpoint,
    };
    let peer_public_key = encode_key_b64(
        &decode_key_b64(&peer.public_key)
            .map_err(|e| format!("Cloudflare вернул некорректный публичный ключ сервера: {e}"))?,
    );
    let (address_v4, address_v6) = parse_addresses(&cfg.interface.addresses)?;

    let mut dns: Vec<IpAddr> = Vec::new();
    for server in WARP_DNS {
        dns.push(server.parse::<IpAddr>().expect("static DNS address"));
    }

    let config = WgConfig {
        private_key,
        public_key,
        address_v4,
        address_v6,
        dns,
        mtu: DEFAULT_MTU,
        peer_public_key,
        preshared_key: None,
        endpoint,
        allowed_ips: vec!["0.0.0.0/0".to_string(), "::/0".to_string()],
        persistent_keepalive: WARP_KEEPALIVE,
        source: "warp".to_string(),
        name: "Cloudflare WARP".to_string(),
    };

    Ok(WarpRegistration {
        config,
        device_id: resp.id.trim().to_string(),
        token: resp.token.trim().to_string(),
        warp_enabled: resp.warp_enabled.unwrap_or(true),
        account_type: resp
            .account
            .and_then(|a| a.account_type)
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "free".to_string()),
        registered_at: now_unix(),
    })
}

fn api_error_message(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(message) = value.pointer("/errors/0/message").and_then(|m| m.as_str()) {
            let code = value
                .pointer("/errors/0/code")
                .and_then(|c| c.as_i64())
                .unwrap_or(0);
            return format!("{message} (код {code})");
        }
    }
    let snippet: String = body.chars().take(200).collect();
    if snippet.trim().is_empty() {
        "пустой ответ".to_string()
    } else {
        snippet.trim().to_string()
    }
}

enum PostError {
    Http(u16, String),
    Transport(String),
}

fn http_agent() -> ureq::Agent {
    // `ureq` 2.x never selects native-tls on its own: the connector has to be
    // passed explicitly, otherwise HTTPS requests fail with "Unknown Scheme".
    let connector = ureq::native_tls::TlsConnector::new()
        .expect("failed to initialize platform TLS connector");
    ureq::AgentBuilder::new()
        .tls_connector(Arc::new(connector))
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(25))
        .timeout_write(Duration::from_secs(25))
        .user_agent(WARP_USER_AGENT)
        .build()
}

fn post_registration(
    agent: &ureq::Agent,
    base: &str,
    version: &str,
    body: &str,
) -> Result<String, PostError> {
    let url = format!("{}/{}/reg", base.trim_end_matches('/'), version);
    let result = agent
        .post(&url)
        .set("CF-Client-Version", WARP_CLIENT_VERSION)
        .set("User-Agent", WARP_USER_AGENT)
        .set("Content-Type", "application/json; charset=UTF-8")
        .set("Accept", "*/*")
        .set("Connection", "Keep-Alive")
        .send_string(body);
    match result {
        Ok(response) => response
            .into_string()
            .map_err(|e| PostError::Transport(format!("ошибка чтения ответа: {e}"))),
        Err(ureq::Error::Status(code, response)) => {
            let text = response.into_string().unwrap_or_default();
            Err(PostError::Http(code, api_error_message(&text)))
        }
        Err(ureq::Error::Transport(t)) => Err(PostError::Transport(t.to_string())),
    }
}

/// Register a new free Cloudflare WARP device and return a ready WireGuard config.
///
/// * `api_base` — override the API origin (`""` → [`DEFAULT_API_BASE`]).
/// * `endpoint_override` — optional `host:port` to use instead of the endpoint
///   returned by Cloudflare (lets the app pick an alternative WARP endpoint).
pub fn register_warp(
    api_base: &str,
    endpoint_override: Option<&str>,
) -> Result<WarpRegistration, String> {
    let base = api_base.trim().trim_end_matches('/');
    let base = if base.is_empty() { DEFAULT_API_BASE } else { base };
    let endpoint_override = match endpoint_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ep) => {
            normalize_endpoint(ep).map_err(|e| format!("Некорректный адрес сервера: {e}"))?;
            Some(ep)
        }
        None => None,
    };

    let (private_key, public_key) = generate_keypair();
    let payload = registration_payload(&public_key, &rfc3339_now());
    let body = serde_json::to_string(&payload)
        .map_err(|e| format!("Не удалось сериализовать запрос регистрации: {e}"))?;

    let agent = http_agent();
    let mut last_err: Option<String> = None;
    let mut response_text: Option<String> = None;

    for (index, version) in API_VERSIONS.iter().enumerate() {
        let is_last = index + 1 == API_VERSIONS.len();
        match post_registration(&agent, base, version, &body) {
            Ok(text) => {
                response_text = Some(text);
                break;
            }
            Err(PostError::Http(code, message)) if code == 404 && !is_last => {
                last_err = Some(format!("HTTP {code}: {message}"));
                continue;
            }
            Err(PostError::Http(code, message)) => {
                return Err(format!(
                    "Cloudflare WARP API ответил ошибкой HTTP {code}: {message}"
                ));
            }
            Err(PostError::Transport(detail)) => {
                return Err(format!(
                    "Не удалось связаться с API Cloudflare WARP ({base}): {detail}. \
                     Проверьте интернет и доступность api.cloudflareclient.com — в некоторых сетях он заблокирован. \
                     В этом случае импортируйте готовый WireGuard-конфиг."
                ));
            }
        }
    }

    let text = match response_text {
        Some(text) => text,
        None => {
            return Err(format!(
                "Не удалось зарегистрироваться в Cloudflare WARP ({})",
                last_err.unwrap_or_else(|| "нет ответа API".to_string())
            ))
        }
    };

    let parsed: RegResponse = serde_json::from_str(&text)
        .map_err(|e| format!("Некорректный ответ Cloudflare WARP API: {e}"))?;
    build_registration(parsed, private_key, public_key, endpoint_override)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn sample_reg_json() -> String {
        json!({
            "id": "device-123",
            "token": "token-abc",
            "warp_enabled": true,
            "account": { "account_type": "free", "id": "acc-1" },
            "config": {
                "interface": {
                    "addresses": { "v4": "172.16.0.2", "v6": "2606:4700:110:8a36::2" }
                },
                "peers": [{
                    "public_key": "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=",
                    "endpoint": { "v4": "162.159.192.1:0", "v6": "", "ports": [2408, 500] }
                }]
            }
        })
        .to_string()
    }

    struct MockServer {
        base: String,
        requests: Arc<Mutex<Vec<String>>>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl MockServer {
        fn start(responses: Vec<(u16, String)>) -> MockServer {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
            let port = listener.local_addr().unwrap().port();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let requests_thread = requests.clone();
            let handle = thread::spawn(move || {
                for (status, body) in responses {
                    let (mut stream, _) = listener.accept().expect("accept");
                    let request = read_http_request(&mut stream);
                    requests_thread.lock().unwrap().push(request);
                    let reason = match status {
                        200 => "OK",
                        404 => "Not Found",
                        _ => "Error",
                    };
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
            });
            MockServer {
                base: format!("http://127.0.0.1:{port}"),
                requests,
                handle: Some(handle),
            }
        }

        fn finish(mut self) -> Vec<String> {
            if let Some(handle) = self.handle.take() {
                handle.join().expect("mock server thread");
            }
            let requests = self.requests.lock().unwrap().clone();
            requests
        }
    }

    fn read_http_request(stream: &mut TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        let header_end = loop {
            match stream.read(&mut buf) {
                Ok(0) => return String::from_utf8_lossy(&data).to_string(),
                Ok(n) => {
                    data.extend_from_slice(&buf[..n]);
                    if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                }
                Err(_) => return String::from_utf8_lossy(&data).to_string(),
            }
        };
        let headers = String::from_utf8_lossy(&data[..header_end]).to_string();
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.eq_ignore_ascii_case("content-length") {
                    value.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while data.len() < header_end + content_length {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => data.extend_from_slice(&buf[..n]),
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&data).to_string()
    }

    #[test]
    fn registration_payload_matches_wgcf() {
        let payload = registration_payload("public-key", "tos-time");
        let object = payload.as_object().unwrap();
        let expected = json!({
            "key": "public-key",
            "install_id": "",
            "fcm_token": "",
            "tos": "tos-time",
            "model": "PC",
            "serial_number": "",
            "os_version": "16.0.0",
            "key_type": "curve25519",
            "tunnel_type": "wireguard",
            "locale": "en_US",
        });
        assert_eq!(payload, expected);
        assert_eq!(object.len(), 10);
    }

    #[test]
    fn endpoint_from_api_matches_wgcf_cases() {
        let cases: Vec<(RegEndpoint, Option<&str>)> = vec![
            (
                RegEndpoint {
                    host: None,
                    v4: "192.0.2.10".into(),
                    v6: String::new(),
                    ports: vec![2408, 500],
                },
                Some("192.0.2.10:2408"),
            ),
            (
                RegEndpoint {
                    host: None,
                    v4: String::new(),
                    v6: "2001:db8::1".into(),
                    ports: vec![500],
                },
                Some("[2001:db8::1]:500"),
            ),
            (
                RegEndpoint {
                    host: None,
                    v4: "198.51.100.4:0".into(),
                    v6: String::new(),
                    ports: vec![2408, 500],
                },
                Some("198.51.100.4:2408"),
            ),
            (
                RegEndpoint {
                    host: None,
                    v4: String::new(),
                    v6: "[2001:db8::4]:0".into(),
                    ports: vec![2408, 500],
                },
                Some("[2001:db8::4]:2408"),
            ),
            (
                RegEndpoint {
                    host: None,
                    v4: "192.0.2.10".into(),
                    v6: String::new(),
                    ports: vec![],
                },
                Some("192.0.2.10:2408"),
            ),
            (
                RegEndpoint {
                    host: Some("engage.cloudflareclient.com:2408".into()),
                    v4: "192.0.2.10".into(),
                    v6: String::new(),
                    ports: vec![2408],
                },
                Some("engage.cloudflareclient.com:2408"),
            ),
            (
                RegEndpoint {
                    host: Some("engage.cloudflareclient.com".into()),
                    v4: String::new(),
                    v6: String::new(),
                    ports: vec![500],
                },
                Some("engage.cloudflareclient.com:500"),
            ),
            (
                RegEndpoint {
                    host: None,
                    v4: String::new(),
                    v6: String::new(),
                    ports: vec![],
                },
                None,
            ),
        ];
        for (endpoint, expected) in cases {
            let got = warp_endpoint_from_api(&endpoint).ok();
            assert_eq!(got.as_deref(), expected, "endpoint: {endpoint:?}");
        }
    }

    #[test]
    fn registers_and_falls_back_to_older_api_version() {
        let server = MockServer::start(vec![
            (
                404,
                r#"{"errors":[{"code":404,"message":"Not Found"}],"success":false}"#.to_string(),
            ),
            (200, sample_reg_json()),
        ]);
        let base = server.base.clone();
        let registration = register_warp(&base, Some("188.114.96.1:2408")).expect("registration");
        let requests = server.finish();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("POST /v0a5641/reg HTTP/1.1"), "{}", &requests[0][..requests[0].len().min(200)]);
        assert!(requests[1].starts_with("POST /v0a2158/reg HTTP/1.1"));
        for request in &requests {
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains(&format!("user-agent: {}", WARP_USER_AGENT.to_ascii_lowercase())));
            assert!(lower.contains(&format!("cf-client-version: {}", WARP_CLIENT_VERSION.to_ascii_lowercase())));
            let body = request.split("\r\n\r\n").nth(1).expect("body");
            let parsed: Value = serde_json::from_str(body).expect("json body");
            assert_eq!(parsed["locale"], "en_US");
            assert_eq!(parsed["key_type"], "curve25519");
            assert_eq!(parsed["tunnel_type"], "wireguard");
            assert_eq!(parsed["model"], "PC");
            // A real generated X25519 public key, not a placeholder.
            assert_eq!(decode_key_b64(parsed["key"].as_str().unwrap()).unwrap().len(), 32);
        }

        assert_eq!(registration.device_id, "device-123");
        assert_eq!(registration.token, "token-abc");
        assert!(registration.warp_enabled);
        assert_eq!(registration.account_type, "free");
        assert!(registration.registered_at > 1_700_000_000);

        let config = &registration.config;
        assert_eq!(config.endpoint, "188.114.96.1:2408");
        assert_eq!(config.source, "warp");
        assert_eq!(config.mtu, 1280);
        assert_eq!(config.persistent_keepalive, WARP_KEEPALIVE);
        assert_eq!(config.address_v4, Some("172.16.0.2".parse().unwrap()));
        assert_eq!(
            config.address_v6,
            Some("2606:4700:110:8a36::2".parse().unwrap())
        );
        assert_eq!(
            config.peer_public_key,
            "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo="
        );
        assert_eq!(
            config.dns,
            vec![
                "1.1.1.1".parse::<IpAddr>().unwrap(),
                "1.0.0.1".parse::<IpAddr>().unwrap()
            ]
        );
        assert_eq!(config.allowed_ips, vec!["0.0.0.0/0", "::/0"]);
        // The generated private key belongs to the public key that was registered.
        assert_eq!(
            crate::config::derive_public_key(&config.private_key).unwrap(),
            config.public_key
        );
    }

    #[test]
    fn uses_api_endpoint_when_no_override() {
        let server = MockServer::start(vec![(200, sample_reg_json())]);
        let registration = register_warp(&server.base, None).expect("registration");
        server.finish();
        assert_eq!(registration.config.endpoint, "162.159.192.1:2408");
    }

    #[test]
    fn reports_api_errors() {
        let server = MockServer::start(vec![(
            403,
            r#"{"errors":[{"code":1001,"message":"Invalid public key"}],"success":false}"#.to_string(),
        )]);
        let err = register_warp(&server.base, None).unwrap_err();
        server.finish();
        assert!(err.contains("HTTP 403"), "{err}");
        assert!(err.contains("Invalid public key"), "{err}");
    }

    #[test]
    fn reports_transport_errors_with_hint() {
        let err = register_warp("http://127.0.0.1:1", None).unwrap_err();
        assert!(err.contains("Не удалось связаться"), "{err}");
        assert!(err.contains("WireGuard-конфиг"), "{err}");
    }

    #[test]
    fn rejects_bad_responses() {
        // No config.
        let server = MockServer::start(vec![(
            200,
            r#"{"id":"dev","token":"t","account":{"account_type":"free"}}"#.to_string(),
        )]);
        let err = register_warp(&server.base, None).unwrap_err();
        server.finish();
        assert!(err.contains("config"), "{err}");

        // Invalid peer key.
        let server = MockServer::start(vec![(
            200,
            json!({
                "id": "dev",
                "token": "t",
                "config": {
                    "interface": { "addresses": { "v4": "172.16.0.2" } },
                    "peers": [{ "public_key": "AAAA", "endpoint": { "v4": "162.159.192.1", "ports": [2408] } }]
                }
            })
            .to_string(),
        )]);
        let err = register_warp(&server.base, None).unwrap_err();
        server.finish();
        assert!(err.contains("публичный ключ"), "{err}");
    }

    #[test]
    fn rejects_invalid_endpoint_override() {
        let err = register_warp("http://127.0.0.1:1", Some("no-port")).unwrap_err();
        assert!(err.contains("Некорректный адрес сервера"), "{err}");
    }
}
