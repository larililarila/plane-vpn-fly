//! WireGuard configuration model, key helpers and `wg-quick` style parser.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

pub const DEFAULT_MTU: u16 = 1280;
pub const MIN_MTU: u16 = 576;
pub const MAX_MTU: u16 = 1500;
pub const DEFAULT_ALLOWED_IPS: [&str; 2] = ["0.0.0.0/0", "::/0"];

/// A complete single-peer WireGuard client configuration.
///
/// This is the JSON structure that the iOS app stores and passes to the
/// packet tunnel extension (and that the Rust engine consumes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WgConfig {
    /// Local static private key, base64 (32 bytes).
    pub private_key: String,
    /// Local static public key, base64 (derived from `private_key`).
    pub public_key: String,
    /// IPv4 address assigned to the tunnel interface inside the VPN.
    #[serde(default)]
    pub address_v4: Option<Ipv4Addr>,
    /// IPv6 address assigned to the tunnel interface inside the VPN.
    #[serde(default)]
    pub address_v6: Option<Ipv6Addr>,
    /// DNS servers to use while the tunnel is up.
    #[serde(default)]
    pub dns: Vec<IpAddr>,
    /// Tunnel MTU.
    pub mtu: u16,
    /// Remote peer static public key, base64.
    pub peer_public_key: String,
    /// Optional WireGuard preshared key, base64.
    #[serde(default)]
    pub preshared_key: Option<String>,
    /// Remote peer UDP endpoint, `host:port` (`[ipv6]:port` for IPv6).
    pub endpoint: String,
    /// Networks routed through the tunnel (informational; the app routes all traffic).
    #[serde(default)]
    pub allowed_ips: Vec<String>,
    /// PersistentKeepalive in seconds (0 = disabled).
    #[serde(default)]
    pub persistent_keepalive: u16,
    /// Where the config came from: `"warp"` or `"custom"`.
    #[serde(default)]
    pub source: String,
    /// Human readable display name.
    #[serde(default)]
    pub name: String,
}

impl WgConfig {
    /// Render a standard `wg-quick` profile (contains the private key).
    pub fn to_wireguard_string(&self) -> String {
        let mut out = String::new();
        out.push_str("[Interface]\n");
        let _ = writeln!(out, "PrivateKey = {}", self.private_key);
        let mut addresses: Vec<String> = Vec::new();
        if let Some(v4) = self.address_v4 {
            addresses.push(format!("{v4}/32"));
        }
        if let Some(v6) = self.address_v6 {
            addresses.push(format!("{v6}/128"));
        }
        if !addresses.is_empty() {
            let _ = writeln!(out, "Address = {}", addresses.join(", "));
        }
        if !self.dns.is_empty() {
            let dns: Vec<String> = self.dns.iter().map(|d| d.to_string()).collect();
            let _ = writeln!(out, "DNS = {}", dns.join(", "));
        }
        let _ = writeln!(out, "MTU = {}", self.mtu);
        out.push_str("\n[Peer]\n");
        let _ = writeln!(out, "PublicKey = {}", self.peer_public_key);
        if let Some(psk) = self.preshared_key.as_deref().filter(|k| !k.trim().is_empty()) {
            let _ = writeln!(out, "PresharedKey = {}", psk.trim());
        }
        let allowed = if self.allowed_ips.is_empty() {
            DEFAULT_ALLOWED_IPS.iter().map(|s| s.to_string()).collect::<Vec<_>>()
        } else {
            self.allowed_ips.clone()
        };
        let _ = writeln!(out, "AllowedIPs = {}", allowed.join(", "));
        let _ = writeln!(out, "Endpoint = {}", self.endpoint);
        if self.persistent_keepalive > 0 {
            let _ = writeln!(out, "PersistentKeepalive = {}", self.persistent_keepalive);
        }
        out
    }
}

/// Decode a base64 WireGuard key and verify it is exactly 32 bytes.
pub fn decode_key_b64(key: &str) -> Result<[u8; 32], String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("пустой ключ".to_string());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|_| "ключ не является корректной base64-строкой".to_string())?;
    if bytes.len() != 32 {
        return Err(format!(
            "ключ WireGuard должен быть длиной 32 байта, получено {}",
            bytes.len()
        ));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

pub fn encode_key_b64(key: &[u8; 32]) -> String {
    base64::engine::general_purpose::STANDARD.encode(key)
}

/// Derive the X25519 public key for a base64 private key.
pub fn derive_public_key(private_key_b64: &str) -> Result<String, String> {
    let secret = boringtun::x25519::StaticSecret::from(decode_key_b64(private_key_b64)?);
    let public = boringtun::x25519::PublicKey::from(&secret);
    Ok(encode_key_b64(public.as_bytes()))
}

/// Generate a fresh X25519 keypair as base64 strings `(private, public)`.
pub fn generate_keypair() -> (String, String) {
    let secret = boringtun::x25519::StaticSecret::random();
    let public = boringtun::x25519::PublicKey::from(&secret);
    (encode_key_b64(secret.as_bytes()), encode_key_b64(public.as_bytes()))
}

/// Split `host:port`, `1.2.3.4:port` or `[ipv6]:port` into host and port.
pub fn split_endpoint(endpoint: &str) -> Result<(String, u16), String> {
    let s = endpoint.trim();
    if s.is_empty() {
        return Err("адрес сервера не указан".to_string());
    }
    if let Some(rest) = s.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| "не закрыта квадратная скобка в IPv6-адресе".to_string())?;
        let port_str = after
            .strip_prefix(':')
            .ok_or_else(|| "после IPv6-адреса должен идти порт: [адрес]:порт".to_string())?;
        let port = parse_port(port_str)?;
        if host.is_empty() {
            return Err("пустой адрес сервера".to_string());
        }
        return Ok((host.to_string(), port));
    }
    let colons = s.matches(':').count();
    if colons == 1 {
        let (host, port_str) = s.split_once(':').unwrap();
        let host = host.trim();
        if host.is_empty() {
            return Err("пустой адрес сервера".to_string());
        }
        let port = parse_port(port_str)?;
        return Ok((host.to_string(), port));
    }
    if colons > 1 {
        return Err(
            "IPv6-адрес сервера должен быть заключён в квадратные скобки, например [2606:4700::1]:2408"
                .to_string(),
        );
    }
    Err("адрес сервера должен быть в формате host:port".to_string())
}

fn parse_port(port_str: &str) -> Result<u16, String> {
    let port: u32 = port_str
        .trim()
        .parse()
        .map_err(|_| format!("некорректный порт: {port_str:?}"))?;
    if port == 0 || port > 65_535 {
        return Err(format!("порт вне диапазона 1–65535: {port}"));
    }
    Ok(port as u16)
}

/// Format `host` + `port` as `host:port`, bracketing IPv6 literals.
pub fn format_endpoint_host(host: &str, port: u16) -> String {
    let host = host.trim();
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Normalise an endpoint string (`[v6]:port`, `v4:port`, `host:port`).
pub fn normalize_endpoint(endpoint: &str) -> Result<String, String> {
    let (host, port) = split_endpoint(endpoint)?;
    Ok(format_endpoint_host(&host, port))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Interface,
    Peer,
}

/// Parse a `wg-quick` style WireGuard configuration with a single `[Peer]`.
///
/// AmneziaWG obfuscation parameters are detected and rejected explicitly,
/// because plain WireGuard cannot talk to an AmneziaWG server.
pub fn parse_wg_config(text: &str) -> Result<WgConfig, String> {
    let mut section: Option<Section> = None;
    let mut saw_interface = false;
    let mut interface: HashMap<String, (String, usize)> = HashMap::new();
    let mut peer: HashMap<String, (String, usize)> = HashMap::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        // Strip inline comments (`#` never appears in keys, endpoints or base64).
        let line = match line.split_once('#') {
            Some((before, _)) => before.trim(),
            None => line,
        };
        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') {
            if !line.ends_with(']') {
                return Err(format!("Строка {line_no}: некорректный заголовок секции"));
            }
            let name = line[1..line.len() - 1].trim().to_ascii_lowercase();
            match name.as_str() {
                "interface" => {
                    if saw_interface {
                        return Err(format!("Строка {line_no}: секция [Interface] указана повторно"));
                    }
                    if section == Some(Section::Peer) {
                        return Err(format!(
                            "Строка {line_no}: секция [Interface] должна идти перед [Peer]"
                        ));
                    }
                    saw_interface = true;
                    section = Some(Section::Interface);
                }
                "peer" => {
                    if !saw_interface {
                        return Err(format!(
                            "Строка {line_no}: секция [Peer] должна идти после [Interface]"
                        ));
                    }
                    if section == Some(Section::Peer) {
                        return Err(format!(
                            "Строка {line_no}: поддерживается только один пир (Peer); конфигурации с несколькими серверами не поддерживаются"
                        ));
                    }
                    section = Some(Section::Peer);
                }
                other => {
                    return Err(format!("Строка {line_no}: неизвестная секция [{other}]"));
                }
            }
            continue;
        }

        let (key_raw, value_raw) = line
            .split_once('=')
            .ok_or_else(|| format!("Строка {line_no}: ожидается «ключ = значение»"))?;
        let key = key_raw.trim().to_ascii_lowercase();
        let value = value_raw.trim().to_string();
        if key.is_empty() {
            return Err(format!("Строка {line_no}: пустое имя параметра"));
        }
        // AmneziaWG / obfuscation parameters.
        if matches!(
            key.as_str(),
            "jc" | "jmin" | "jmax" | "s1" | "s2" | "h1" | "h2" | "h3" | "h4" | "i1" | "i2" | "i3" | "i4" | "i5"
                | "j1" | "j2" | "j3" | "itime"
        ) {
            return Err(format!(
                "Строка {line_no}: параметр «{key_raw}» относится к AmneziaWG. Этот конфиг не подойдёт — нужен обычный WireGuard (AmneziaWG с обфускацией не поддерживается)."
            ));
        }
        match section {
            Some(Section::Interface) => {
                interface.insert(key, (value, line_no));
            }
            Some(Section::Peer) => {
                peer.insert(key, (value, line_no));
            }
            None => {
                return Err(format!(
                    "Строка {line_no}: параметр вне секции [Interface] или [Peer]"
                ));
            }
        }
    }

    if !saw_interface {
        return Err("В конфигурации нет секции [Interface]".to_string());
    }
    if section != Some(Section::Peer) || peer.is_empty() {
        return Err("В конфигурации нет секции [Peer] с параметрами сервера".to_string());
    }

    let get = |map: &HashMap<String, (String, usize)>, key: &str| -> Option<(String, usize)> {
        map.get(key).cloned()
    };

    // --- [Interface] -----------------------------------------------------
    let (private_raw, private_line) =
        get(&interface, "privatekey").ok_or("В секции [Interface] нет PrivateKey")?;
    let private_key = decode_key_b64(&private_raw)
        .map_err(|e| format!("Строка {private_line}: PrivateKey — {e}"))?;
    let private_key = encode_key_b64(&private_key);
    let public_key = derive_public_key(&private_key)?;

    let (address_raw, address_line) =
        get(&interface, "address").ok_or("В секции [Interface] нет Address")?;
    let mut address_v4: Option<Ipv4Addr> = None;
    let mut address_v6: Option<Ipv6Addr> = None;
    for part in address_raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let ip_part = part.split('/').next().unwrap_or("").trim();
        match IpAddr::from_str(ip_part) {
            Ok(IpAddr::V4(v4)) => {
                if address_v4.is_none() {
                    address_v4 = Some(v4);
                }
            }
            Ok(IpAddr::V6(v6)) => {
                if address_v6.is_none() {
                    address_v6 = Some(v6);
                }
            }
            Err(_) => {
                return Err(format!(
                    "Строка {address_line}: Address — некорректный IP-адрес «{part}»"
                ));
            }
        }
    }
    if address_v4.is_none() && address_v6.is_none() {
        return Err(format!(
            "Строка {address_line}: Address не содержит ни одного IP-адреса"
        ));
    }

    let mut dns: Vec<IpAddr> = Vec::new();
    if let Some((dns_raw, dns_line)) = get(&interface, "dns") {
        for part in dns_raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let ip = IpAddr::from_str(part).map_err(|_| {
                format!("Строка {dns_line}: DNS — некорректный IP-адрес «{part}»")
            })?;
            if !dns.contains(&ip) {
                dns.push(ip);
            }
        }
    }

    let mut mtu: u16 = DEFAULT_MTU;
    if let Some((mtu_raw, mtu_line)) = get(&interface, "mtu") {
        let parsed: u32 = mtu_raw
            .parse()
            .map_err(|_| format!("Строка {mtu_line}: MTU — ожидается число, получено «{mtu_raw}»"))?;
        if parsed == 0 {
            mtu = DEFAULT_MTU;
        } else if parsed < MIN_MTU as u32 || parsed > MAX_MTU as u32 {
            return Err(format!(
                "Строка {mtu_line}: MTU {parsed} вне поддерживаемого диапазона {MIN_MTU}–{MAX_MTU}"
            ));
        } else {
            mtu = parsed as u16;
        }
    }

    // --- [Peer] ----------------------------------------------------------
    let (peer_public_raw, peer_public_line) =
        get(&peer, "publickey").ok_or("В секции [Peer] нет PublicKey")?;
    let peer_public_key = encode_key_b64(
        &decode_key_b64(&peer_public_raw)
            .map_err(|e| format!("Строка {peer_public_line}: PublicKey — {e}"))?,
    );

    let preshared_key = match get(&peer, "presharedkey") {
        Some((raw, line)) if !raw.trim().is_empty() => Some(encode_key_b64(
            &decode_key_b64(&raw)
                .map_err(|e| format!("Строка {line}: PresharedKey — {e}"))?,
        )),
        _ => None,
    };

    let (endpoint_raw, endpoint_line) =
        get(&peer, "endpoint").ok_or("В секции [Peer] нет Endpoint")?;
    let endpoint = normalize_endpoint(&endpoint_raw)
        .map_err(|e| format!("Строка {endpoint_line}: Endpoint — {e}"))?;

    let mut allowed_ips: Vec<String> = Vec::new();
    if let Some((allowed_raw, _)) = get(&peer, "allowedips") {
        for part in allowed_raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let looks_like_cidr = part
                .split_once('/')
                .map(|(addr, prefix)| {
                    IpAddr::from_str(addr.trim()).is_ok()
                        && prefix.trim().parse::<u16>().is_ok()
                })
                .unwrap_or(false);
            if !looks_like_cidr {
                return Err(format!(
                    "Секция [Peer]: AllowedIPs — некорректная подсеть «{part}» (ожидается адрес/префикс, например 0.0.0.0/0)"
                ));
            }
            if !allowed_ips.iter().any(|a| a == part) {
                allowed_ips.push(part.to_string());
            }
        }
    }
    if allowed_ips.is_empty() {
        allowed_ips = DEFAULT_ALLOWED_IPS.iter().map(|s| s.to_string()).collect();
    }

    let mut persistent_keepalive: u16 = 0;
    if let Some((ka_raw, ka_line)) = get(&peer, "persistentkeepalive") {
        if !ka_raw.is_empty() {
            let parsed: u32 = ka_raw.parse().map_err(|_| {
                format!("Строка {ka_line}: PersistentKeepalive — ожидается число секунд")
            })?;
            if parsed > 65_535 {
                return Err(format!(
                    "Строка {ka_line}: PersistentKeepalive {parsed} вне диапазона 0–65535"
                ));
            }
            persistent_keepalive = parsed as u16;
        }
    }

    Ok(WgConfig {
        private_key,
        public_key,
        address_v4,
        address_v6,
        dns,
        mtu,
        peer_public_key,
        preshared_key,
        endpoint,
        allowed_ips,
        persistent_keepalive,
        source: "custom".to_string(),
        name: "WireGuard".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[Interface]
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Address = 172.16.0.2/32, 2606:4700:110:8a36::2/128
DNS = 1.1.1.1, 1.0.0.1, 2606:4700:4700::1111
MTU = 1280
ListenPort = 51820
Table = off

[Peer]
PublicKey = bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = engage.cloudflareclient.com:2408
PersistentKeepalive = 25
";

    #[test]
    fn parses_warp_style_profile() {
        let cfg = parse_wg_config(SAMPLE).unwrap();
        assert_eq!(cfg.private_key, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=");
        assert_eq!(cfg.address_v4, Some("172.16.0.2".parse::<Ipv4Addr>().unwrap()));
        assert_eq!(
            cfg.address_v6,
            Some("2606:4700:110:8a36::2".parse::<Ipv6Addr>().unwrap())
        );
        assert_eq!(
            cfg.dns,
            vec![
                "1.1.1.1".parse::<IpAddr>().unwrap(),
                "1.0.0.1".parse::<IpAddr>().unwrap(),
                "2606:4700:4700::1111".parse::<IpAddr>().unwrap()
            ]
        );
        assert_eq!(cfg.mtu, 1280);
        assert_eq!(
            cfg.peer_public_key,
            "bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo="
        );
        assert_eq!(cfg.endpoint, "engage.cloudflareclient.com:2408");
        assert_eq!(cfg.allowed_ips, vec!["0.0.0.0/0", "::/0"]);
        assert_eq!(cfg.persistent_keepalive, 25);
        assert_eq!(cfg.source, "custom");
        // The sample private key is all-zero, so its public key is a known value.
        assert_eq!(derive_public_key(&cfg.private_key).unwrap(), cfg.public_key);
    }

    #[test]
    fn round_trips_through_profile_text() {
        let cfg = parse_wg_config(SAMPLE).unwrap();
        let text = cfg.to_wireguard_string();
        assert!(text.contains("Address = 172.16.0.2/32, 2606:4700:110:8a36::2/128"));
        assert!(text.contains("PersistentKeepalive = 25"));
        let again = parse_wg_config(&text).unwrap();
        assert_eq!(cfg, again);
    }

    #[test]
    fn supports_preshared_key_ipv6_endpoint_and_comments() {
        let text = "\
# comment
; another comment
[Interface] # inline comment
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= # key
Address = 10.7.0.2/32
MTU = 1400
[Peer]
PublicKey = bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=
PresharedKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Endpoint = [2606:4700:110:8a36::1]:2408
AllowedIPs = 0.0.0.0/0
";
        let cfg = parse_wg_config(text).unwrap();
        assert_eq!(cfg.address_v4, Some("10.7.0.2".parse().unwrap()));
        assert_eq!(cfg.address_v6, None);
        assert_eq!(cfg.mtu, 1400);
        assert!(cfg.preshared_key.is_some());
        assert_eq!(cfg.endpoint, "[2606:4700:110:8a36::1]:2408");
        assert_eq!(cfg.persistent_keepalive, 0);
        assert!(cfg.dns.is_empty());
    }

    #[test]
    fn defaults_mtu_and_allowed_ips() {
        let text = "\
[Interface]
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Address = 10.0.0.2
[Peer]
PublicKey = bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=
Endpoint = 162.159.192.1:2408
";
        let cfg = parse_wg_config(text).unwrap();
        assert_eq!(cfg.mtu, 1280);
        assert_eq!(cfg.allowed_ips, vec!["0.0.0.0/0", "::/0"]);
        assert_eq!(cfg.persistent_keepalive, 0);
    }

    #[test]
    fn rejects_bad_keys_and_missing_fields() {
        assert!(parse_wg_config("").is_err());
        assert!(parse_wg_config("[Interface]\nAddress = 10.0.0.2\n").is_err());
        let bad_key = SAMPLE.replace(
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            "not-a-key",
        );
        assert!(parse_wg_config(&bad_key).unwrap_err().contains("PrivateKey"));
        let missing_endpoint = SAMPLE.replace("Endpoint = engage.cloudflareclient.com:2408", "");
        assert!(parse_wg_config(&missing_endpoint).unwrap_err().contains("Endpoint"));
        let missing_address = SAMPLE.replace(
            "Address = 172.16.0.2/32, 2606:4700:110:8a36::2/128",
            "",
        );
        assert!(parse_wg_config(&missing_address).unwrap_err().contains("Address"));
    }

    #[test]
    fn rejects_multiple_peers() {
        let text = format!(
            "{SAMPLE}\n[Peer]\nPublicKey = bmXOC+F1FxEMF9dyiK2H5/1SUtzH0JuVo51h2wPfgyo=\nEndpoint = 1.2.3.4:2408\n"
        );
        let err = parse_wg_config(&text).unwrap_err();
        assert!(err.contains("один пир"), "unexpected error: {err}");
    }

    #[test]
    fn rejects_amneziawg_parameters() {
        let text = SAMPLE.replace("MTU = 1280", "MTU = 1280\nJc = 4\nJmin = 50");
        let err = parse_wg_config(&text).unwrap_err();
        assert!(err.contains("AmneziaWG"), "unexpected error: {err}");
    }

    #[test]
    fn rejects_bad_endpoint_and_mtu() {
        let bad_ep = SAMPLE.replace("engage.cloudflareclient.com:2408", "2606:4700::1:2408");
        assert!(parse_wg_config(&bad_ep).unwrap_err().contains("Endpoint"));
        let bad_ep2 = SAMPLE.replace("engage.cloudflareclient.com:2408", "host:notaport");
        assert!(parse_wg_config(&bad_ep2).unwrap_err().contains("Endpoint"));
        let bad_mtu = SAMPLE.replace("MTU = 1280", "MTU = 99999");
        assert!(parse_wg_config(&bad_mtu).unwrap_err().contains("MTU"));
        let bad_allowed = SAMPLE.replace("AllowedIPs = 0.0.0.0/0, ::/0", "AllowedIPs = 0.0.0.0/0, nonsense");
        assert!(parse_wg_config(&bad_allowed).unwrap_err().contains("AllowedIPs"));
    }

    #[test]
    fn keypair_is_consistent_and_random() {
        let (priv_a, pub_a) = generate_keypair();
        let (priv_b, pub_b) = generate_keypair();
        assert_ne!(priv_a, priv_b);
        assert_ne!(pub_a, pub_b);
        assert_eq!(derive_public_key(&priv_a).unwrap(), pub_a);
        assert_eq!(derive_public_key(&priv_b).unwrap(), pub_b);
        assert_eq!(decode_key_b64(&priv_a).unwrap().len(), 32);
        assert_eq!(decode_key_b64(&pub_a).unwrap().len(), 32);
    }

    #[test]
    fn endpoint_helpers() {
        assert_eq!(split_endpoint("1.2.3.4:2408").unwrap(), ("1.2.3.4".into(), 2408));
        assert_eq!(
            split_endpoint("[2606:4700::1]:500").unwrap(),
            ("2606:4700::1".into(), 500)
        );
        assert_eq!(
            split_endpoint("engage.cloudflareclient.com:2408").unwrap(),
            ("engage.cloudflareclient.com".into(), 2408)
        );
        assert!(split_endpoint("2606:4700::1:2408").is_err());
        assert!(split_endpoint("host:0").is_err());
        assert!(split_endpoint("host:70000").is_err());
        assert!(split_endpoint("hostonly").is_err());
        assert!(split_endpoint(":2408").is_err());
        assert_eq!(
            normalize_endpoint("[2606:4700::1]:2408").unwrap(),
            "[2606:4700::1]:2408"
        );
        assert_eq!(
            format_endpoint_host("2606:4700::1", 2408),
            "[2606:4700::1]:2408"
        );
    }
}
