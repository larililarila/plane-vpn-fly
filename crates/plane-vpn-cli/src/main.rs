//! `plane-vpn` — command line companion for Plane VPN Fly.
//!
//! Commands:
//!   register     register a free Cloudflare WARP device (no account/payment)
//!   profile      render a wg-quick profile from a registration/config JSON
//!   parse        parse a wg-quick .conf into JSON
//!   tunnel-test  bring up the Rust WireGuard engine and resolve a DNS name through it
//!   self-test    run a quick crypto self-test

mod dns;

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::process::ExitCode;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use plane_vpn_core::config::{normalize_endpoint, parse_wg_config, WgConfig};
use plane_vpn_core::tunnel::{PacketSink, Tunnel};
use plane_vpn_core::warp::{register_warp, WarpRegistration, DEFAULT_API_BASE};

const DEFAULT_DOMAIN: &str = "cloudflare.com";
const DNS_CLIENT_PORT: u16 = 53987;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("Ошибка: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help();
        return Ok(());
    };
    match command {
        "register" => cmd_register(&args[1..]),
        "profile" => cmd_profile(&args[1..]),
        "parse" => cmd_parse(&args[1..]),
        "tunnel-test" => cmd_tunnel_test(&args[1..]),
        "self-test" => {
            plane_vpn_core::self_test()?;
            println!("self-test: OK (X25519 key derivation)");
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("plane-vpn {}", plane_vpn_core::VERSION);
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        other => Err(format!(
            "неизвестная команда «{other}». Доступны: register, profile, parse, tunnel-test, self-test. Справка: plane-vpn help"
        )),
    }
}

fn print_help() {
    println!(
        r#"plane-vpn {} — ядро Plane VPN Fly (Rust + WireGuard/BoringTun)

Команды:
  register [--api-base URL] [--endpoint HOST:PORT] [--out FILE]
      Зарегистрировать бесплатное устройство Cloudflare WARP (без аккаунта и оплаты)
      и получить готовую WireGuard-конфигурацию. Файл содержит секретный ключ!

  profile --in FILE [--endpoint HOST:PORT] [--out FILE]
      Превратить JSON регистрации/конфигурации в обычный wg-quick профиль.

  parse --file WG_CONF [--out FILE]
      Разобрать wg-quick .conf и вывести JSON для приложения.

  tunnel-test --in FILE [--timeout SECONDS] [--domain NAME] [--dns IPV4] [--verbose]
      Поднять WireGuard-туннель через Rust-ядро, отправить DNS-запрос
      через туннель и проверить, что расшифрованный ответ вернулся.
      Это сквозная проверка handshake + шифрования + передачи данных.

  self-test
      Быстрая проверка криптографии.

Примеры:
  plane-vpn register --out warp.json
  plane-vpn profile --in warp.json --out wg.conf
  plane-vpn tunnel-test --in warp.json --timeout 25

Примечание: Cloudflare WARP не позволяет выбирать страну выхода — узел
назначается Cloudflare. Параметр --endpoint/адрес в приложении помогает
выбрать другой узел, если стандартный не работает в вашей сети."#,
        plane_vpn_core::VERSION
    );
}

/// Parse `--name value` / `--name=value` options and boolean `--flag` flags.
/// Rejects unknown options and positional arguments.
fn parse_args(
    args: &[String],
    value_opts: &[&str],
    flag_opts: &[&str],
) -> Result<(HashMap<String, String>, HashSet<String>), String> {
    let mut values: HashMap<String, String> = HashMap::new();
    let mut flags: HashSet<String> = HashSet::new();
    let mut i = 0usize;
    while i < args.len() {
        let arg = &args[i];
        if flag_opts.contains(&arg.as_str()) {
            flags.insert(arg.clone());
            i += 1;
            continue;
        }
        let mut matched = false;
        for opt in value_opts {
            if arg == opt {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| format!("для параметра {opt} требуется значение"))?;
                values.insert((*opt).to_string(), value.clone());
                i += 2;
                matched = true;
                break;
            }
            let prefix = format!("{opt}=");
            if let Some(value) = arg.strip_prefix(&prefix) {
                values.insert((*opt).to_string(), value.to_string());
                i += 1;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("неизвестный параметр: {arg}"));
        }
        return Err(format!("лишний аргумент: {arg}"));
    }
    Ok((values, flags))
}

#[cfg(unix)]
fn write_private_file(path: &str, contents: &str) -> Result<(), String> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("не удалось записать {path}: {e}"))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| format!("не удалось записать {path}: {e}"))
}

#[cfg(not(unix))]
fn write_private_file(path: &str, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|e| format!("не удалось записать {path}: {e}"))
}

fn load_config_file(path: &str) -> Result<WgConfig, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("не удалось прочитать {path}: {e}"))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{path}: некорректный JSON: {e}"))?;
    if value.get("config").is_some() && value.get("device_id").is_some() {
        let registration: WarpRegistration = serde_json::from_value(value)
            .map_err(|e| format!("{path}: некорректный файл регистрации WARP: {e}"))?;
        Ok(registration.config)
    } else {
        serde_json::from_value::<WgConfig>(value)
            .map_err(|e| format!("{path}: некорректная конфигурация WireGuard: {e}"))
    }
}

fn cmd_register(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_args(args, &["--api-base", "--endpoint", "--out"], &[])?;
    let api_base = values
        .get("--api-base")
        .cloned()
        .unwrap_or_else(|| DEFAULT_API_BASE.to_string());
    let endpoint = values.get("--endpoint").cloned();
    let out = values.get("--out").cloned();

    println!("Регистрация бесплатного устройства Cloudflare WARP ({api_base})...");
    let registration = register_warp(&api_base, endpoint.as_deref())?;

    if let Some(path) = &out {
        let json = serde_json::to_string_pretty(&registration)
            .map_err(|e| format!("не удалось сериализовать регистрацию: {e}"))?;
        write_private_file(path, &json)?;
        println!("Сохранено в {path} (файл содержит приватный ключ — не публикуйте его)");
    }
    println!("  Устройство: {} (аккаунт: {})", registration.device_id, registration.account_type);
    println!("  WireGuard endpoint: {}", registration.config.endpoint);
    if let Some(v4) = registration.config.address_v4 {
        println!("  IPv4 туннеля: {v4}");
    }
    if let Some(v6) = registration.config.address_v6 {
        println!("  IPv6 туннеля: {v6}");
    }
    if out.is_none() {
        println!("Подсказка: добавьте --out warp.json, чтобы сохранить конфигурацию.");
    }
    Ok(())
}

fn cmd_profile(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_args(args, &["--in", "--out", "--endpoint"], &[])?;
    let input = values
        .get("--in")
        .cloned()
        .ok_or("укажите файл регистрации/конфигурации: --in FILE")?;
    let out = values.get("--out").cloned();
    let mut config = load_config_file(&input)?;
    if let Some(endpoint) = values.get("--endpoint") {
        config.endpoint = normalize_endpoint(endpoint)
            .map_err(|e| format!("некорректный --endpoint: {e}"))?;
    }
    let profile = config.to_wireguard_string();
    match out {
        Some(path) => {
            write_private_file(&path, &profile)?;
            println!(
                "WireGuard-профиль сохранён: {path} (endpoint {}, IPv4 {}, MTU {})",
                config.endpoint,
                config
                    .address_v4
                    .map(|a| a.to_string())
                    .unwrap_or_else(|| "—".into()),
                config.mtu
            );
            println!("Файл профиля содержит приватный ключ — не публикуйте его.");
        }
        None => {
            print!("{profile}");
            eprintln!("(профиль содержит приватный ключ — не публикуйте вывод)");
        }
    }
    Ok(())
}

fn cmd_parse(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_args(args, &["--file", "--out"], &[])?;
    let input = values
        .get("--file")
        .cloned()
        .ok_or("укажите .conf файл: --file wg.conf")?;
    let out = values.get("--out").cloned();
    let text = fs::read_to_string(&input).map_err(|e| format!("не удалось прочитать {input}: {e}"))?;
    let config = parse_wg_config(&text)?;
    let json = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    match out {
        Some(path) => {
            write_private_file(&path, &json)?;
            println!("JSON сохранён: {path} (содержит приватный ключ)");
        }
        None => println!("{json}"),
    }
    Ok(())
}

fn build_dns_test_packet(
    source: Ipv4Addr,
    dns_server: Ipv4Addr,
    txid: u16,
    domain: &str,
) -> Result<Vec<u8>, String> {
    let query = dns::build_dns_query(txid, domain)?;
    Ok(dns::build_udp_ipv4_packet(
        source,
        dns_server,
        DNS_CLIENT_PORT,
        53,
        &query,
    ))
}

fn cmd_tunnel_test(args: &[String]) -> Result<(), String> {
    let (values, flags) =
        parse_args(args, &["--in", "--timeout", "--domain", "--dns"], &["--verbose"])?;
    let input = values
        .get("--in")
        .cloned()
        .ok_or("укажите файл регистрации/конфигурации: --in FILE")?;
    let timeout_secs: u64 = values
        .get("--timeout")
        .map(|v| v.parse().map_err(|_| "некорректное значение --timeout".to_string()))
        .transpose()?
        .unwrap_or(25);
    if timeout_secs == 0 || timeout_secs > 120 {
        return Err("--timeout должен быть от 1 до 120 секунд".to_string());
    }
    let domain = values
        .get("--domain")
        .cloned()
        .unwrap_or_else(|| DEFAULT_DOMAIN.to_string());
    let verbose = flags.contains("--verbose");
    let config = load_config_file(&input)?;

    let dns_server: Ipv4Addr = match values.get("--dns") {
        Some(value) => value
            .parse()
            .map_err(|_| format!("--dns должен быть IPv4-адресом: {value}"))?,
        None => config
            .dns
            .iter()
            .find_map(|ip| match ip {
                IpAddr::V4(v4) => Some(*v4),
                IpAddr::V6(_) => None,
            })
            .unwrap_or(Ipv4Addr::new(1, 1, 1, 1)),
    };
    let source: Ipv4Addr = config.address_v4.unwrap_or(Ipv4Addr::new(10, 0, 0, 2));

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let sink: PacketSink = Arc::new(move |packet: &[u8], family: u8| {
        if verbose {
            eprintln!("[callback] входящий IP-пакет: {} байт, IPv{family}", packet.len());
        }
        let _ = tx.send(packet.to_vec());
    });

    println!("Запуск WireGuard-туннеля через Rust-ядро...");
    println!("  Endpoint: {}", config.endpoint);
    println!("  Локальный IPv4: {source}");
    let tunnel = Tunnel::start(&config, sink)?;
    println!("  Первый handshake отправлен, ждём ответ сервера...");

    let txid: u16 = 0x504c;
    let packet = build_dns_test_packet(source, dns_server, txid, &domain)?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_send: Option<Instant> = None;
    let mut attempts = 0u32;
    let mut handshake_reported = false;

    while Instant::now() < deadline {
        let now = Instant::now();
        let should_send = match last_send {
            None => true,
            Some(t) => now.duration_since(t) >= Duration::from_secs(3),
        };
        if should_send {
            attempts += 1;
            if let Err(e) = tunnel.send_ip_packet(&packet) {
                tunnel.stop();
                return Err(format!("не удалось отправить DNS-запрос через туннель: {e}"));
            }
            if attempts == 1 {
                println!("  DNS-запрос: {domain} A → {dns_server}:53 (попытка {attempts})");
            } else {
                println!("  Повтор DNS-запроса (попытка {attempts})");
            }
            last_send = Some(now);
        }

        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(reply) => {
                if let Some(parsed) = dns::parse_dns_reply(&reply, DNS_CLIENT_PORT, dns_server) {
                    if parsed.txid == txid {
                        let status = tunnel.status();
                        tunnel.stop();
                        if parsed.rcode != 0 {
                            return Err(format!(
                                "DNS-сервер {dns_server} вернул ошибку RCODE={}",
                                parsed.rcode
                            ));
                        }
                        println!("УСПЕХ: DNS-ответ получен через зашифрованный WireGuard-туннель!");
                        if parsed.addresses.is_empty() {
                            println!("  A-записи отсутствуют, но DNS-ответ корректен");
                        } else {
                            for addr in &parsed.addresses {
                                println!("  {domain} → {addr}");
                            }
                        }
                        println!(
                            "  Handshake: {}, RTT: {}, TX: {} байт, RX: {} байт",
                            if status.connected { "выполнен" } else { "не подтверждён" },
                            status
                                .rtt_ms
                                .map(|v| format!("{v} мс"))
                                .unwrap_or_else(|| "—".into()),
                            status.tx_bytes,
                            status.rx_bytes
                        );
                        return Ok(());
                    }
                }
                if verbose {
                    eprintln!("[callback] пакет не является ожидаемым DNS-ответом");
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                tunnel.stop();
                return Err("поток туннеля неожиданно завершился".to_string());
            }
        }

        let status = tunnel.status();
        if status.connected && !handshake_reported {
            handshake_reported = true;
            println!(
                "  WireGuard handshake выполнен (RTT {} мс), ждём DNS-ответ...",
                status
                    .rtt_ms
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into())
            );
        }
        if let Some(error) = status.error {
            tunnel.stop();
            return Err(format!("ошибка туннеля: {error}"));
        }
    }

    let status = tunnel.status();
    tunnel.stop();
    Err(format!(
        "DNS-ответ не получен за {timeout_secs} с (handshake: {}, tx: {} байт, rx: {} байт). \
         Вероятно, Cloudflare WARP недоступен в этой сети или выбранный endpoint не отвечает.",
        if status.connected { "выполнен" } else { "не выполнен" },
        status.tx_bytes,
        status.rx_bytes
    ))
}
