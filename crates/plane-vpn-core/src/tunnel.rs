//! WireGuard client tunnel engine built on `nordisk-boringtun`.
//!
//! A [`Tunnel`] owns a connected UDP socket to the WireGuard peer, the
//! BoringTun protocol state, a receive thread and a 250 ms timer thread.
//! IP packets are handed in with [`Tunnel::send_ip_packet`]; decrypted IP
//! packets from the peer are delivered to the [`PacketSink`] callback.
//!
//! This is the same data-plane core the iOS packet tunnel extension uses
//! through the C ABI in [`crate::ffi`].

use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use boringtun::noise::errors::WireGuardError;
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use serde::Serialize;

use crate::config::{decode_key_b64, split_endpoint, WgConfig};

/// Largest IP packet we are willing to buffer (WireGuard MTU is <= 1500).
pub const MAX_PACKET_SIZE: usize = 65_536;
const SOCKET_POLL: Duration = Duration::from_millis(200);
const TIMER_PERIOD: Duration = Duration::from_millis(250);

/// Callback invoked for every decrypted IP packet received from the tunnel.
/// `family` is `4` for IPv4 and `6` for IPv6. Called from engine threads.
pub type PacketSink = Arc<dyn Fn(&[u8], u8) + Send + Sync>;

/// Snapshot of the tunnel state for the UI / diagnostics.
#[derive(Debug, Clone, Serialize)]
pub struct TunnelStatus {
    /// A WireGuard session has completed its handshake.
    pub connected: bool,
    /// `"connecting"`, `"connected"` or `"error"`.
    pub state: String,
    /// Endpoint configured by the user (host:port).
    pub endpoint: String,
    /// Payload IP bytes sent/received through the tunnel.
    pub tx_bytes: u64,
    pub rx_bytes: u64,
    /// Seconds since the last completed handshake (None before first handshake).
    pub last_handshake_age_secs: Option<u64>,
    /// Last measured handshake RTT in milliseconds.
    pub rtt_ms: Option<u32>,
    /// Estimated packet loss (0.0–1.0).
    pub loss: f32,
    /// Fatal engine error, if any.
    pub error: Option<String>,
}

/// Copy a `TunnResult` into owned data so the mutable borrow of the scratch
/// buffer ends before the next BoringTun call.
enum Outcome {
    Done,
    Err(WireGuardError),
    Net(Vec<u8>),
    Tunnel(Vec<u8>, u8),
}

fn own(result: TunnResult<'_>) -> Outcome {
    match result {
        TunnResult::Done => Outcome::Done,
        TunnResult::Err(e) => Outcome::Err(e),
        TunnResult::WriteToNetwork(packet) => Outcome::Net(packet.to_vec()),
        TunnResult::WriteToTunnelV4(packet, _) => Outcome::Tunnel(packet.to_vec(), 4),
        TunnResult::WriteToTunnelV6(packet, _) => Outcome::Tunnel(packet.to_vec(), 6),
    }
}

/// Resolve `host:port` to a socket address, preferring IPv4 when both exist.
pub fn resolve_endpoint(endpoint: &str) -> Result<SocketAddr, String> {
    let (host, port) = split_endpoint(endpoint)?;
    let addrs: Vec<SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Не удалось разрешить адрес сервера «{host}»: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("Адрес сервера «{host}» не найден в DNS"));
    }
    Ok(addrs
        .iter()
        .find(|addr| addr.is_ipv4())
        .copied()
        .unwrap_or(addrs[0]))
}

struct Inner {
    tun: Mutex<Tunn>,
    socket: Arc<UdpSocket>,
    endpoint_display: String,
    stop: AtomicBool,
    error: Mutex<Option<String>>,
}

impl Inner {
    fn set_error(&self, message: String) {
        let mut slot = match self.error.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if slot.is_none() {
            *slot = Some(message);
        }
    }

    fn error(&self) -> Option<String> {
        match self.error.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Feed one datagram received from the peer into BoringTun and dispatch
    /// every resulting action (network packets and/or decrypted IP packets).
    fn process_incoming(&self, datagram: &[u8], sink: &PacketSink) {
        let mut net_out: Vec<Vec<u8>> = Vec::new();
        let mut ip_out: Vec<(Vec<u8>, u8)> = Vec::new();
        {
            let mut tun = match self.tun.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            let mut dst = vec![0u8; MAX_PACKET_SIZE];
            let mut outcome = own(tun.decapsulate(None, datagram, &mut dst));
            // Per BoringTun docs, keep calling decapsulate with an empty
            // datagram while it returns WriteToNetwork/WriteToTunnel.
            let mut guard = 0usize;
            loop {
                match outcome {
                    Outcome::Done => break,
                    Outcome::Err(_) => break,
                    Outcome::Net(packet) => {
                        net_out.push(packet);
                        outcome = own(tun.decapsulate(None, &[], &mut dst));
                    }
                    Outcome::Tunnel(packet, family) => {
                        ip_out.push((packet, family));
                        outcome = own(tun.decapsulate(None, &[], &mut dst));
                    }
                }
                guard += 1;
                if guard > 1024 {
                    break;
                }
            }
        }
        for packet in &net_out {
            let _ = self.socket.send(packet);
        }
        for (packet, family) in &ip_out {
            sink(packet, *family);
        }
    }

    /// Periodic BoringTun timer tick: retransmits handshakes, sends
    /// keepalives, rekeys and restarts expired connections.
    fn process_timer(&self, sink: &PacketSink) {
        let mut net_out: Vec<Vec<u8>> = Vec::new();
        let mut ip_out: Vec<(Vec<u8>, u8)> = Vec::new();
        {
            let mut tun = match self.tun.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            let mut dst = vec![0u8; MAX_PACKET_SIZE];
            match own(tun.update_timers(&mut dst)) {
                Outcome::Done => {}
                Outcome::Net(packet) => net_out.push(packet),
                Outcome::Tunnel(packet, family) => ip_out.push((packet, family)),
                Outcome::Err(WireGuardError::ConnectionExpired) => {
                    // Key material expired: start a fresh handshake.
                    match own(tun.format_handshake_initiation(&mut dst, true)) {
                        Outcome::Net(packet) => net_out.push(packet),
                        Outcome::Err(e) => self.set_error(format!(
                            "Не удалось перезапустить WireGuard handshake: {e:?}"
                        )),
                        _ => {}
                    }
                }
                Outcome::Err(_) => {
                    // Transient timer errors are handled on the next tick.
                }
            }
        }
        for packet in &net_out {
            let _ = self.socket.send(packet);
        }
        for (packet, family) in &ip_out {
            sink(packet, *family);
        }
    }
}

fn rx_loop(inner: Arc<Inner>, sink: PacketSink) {
    let mut buf = vec![0u8; MAX_PACKET_SIZE];
    while !inner.stop.load(Ordering::SeqCst) {
        match inner.socket.recv(&mut buf) {
            Ok(0) => continue,
            Ok(n) => inner.process_incoming(&buf[..n], &sink),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(e) => {
                if !inner.stop.load(Ordering::SeqCst) {
                    inner.set_error(format!("Ошибка приёма UDP от VPN-сервера: {e}"));
                }
                break;
            }
        }
    }
}

fn timer_loop(inner: Arc<Inner>, sink: PacketSink) {
    let mut elapsed_ms = 0u64;
    while !inner.stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(50));
        elapsed_ms += 50;
        if elapsed_ms < TIMER_PERIOD.as_millis() as u64 {
            continue;
        }
        elapsed_ms = 0;
        if inner.stop.load(Ordering::SeqCst) {
            break;
        }
        inner.process_timer(&sink);
    }
}

/// A running WireGuard tunnel.
pub struct Tunnel {
    inner: Arc<Inner>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Tunnel {
    /// Start a tunnel for `config`, sending all I/O through `sink` for
    /// decrypted inbound IP packets. The first handshake initiation is sent
    /// before this function returns.
    ///
    /// Do not call [`Tunnel::stop`] from inside the `sink` callback.
    pub fn start(config: &WgConfig, sink: PacketSink) -> Result<Tunnel, String> {
        let private_bytes = decode_key_b64(&config.private_key)
            .map_err(|e| format!("Некорректный приватный ключ WireGuard: {e}"))?;
        let peer_bytes = decode_key_b64(&config.peer_public_key)
            .map_err(|e| format!("Некорректный публичный ключ сервера: {e}"))?;
        let preshared: Option<[u8; 32]> = match config
            .preshared_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            Some(key) => Some(
                decode_key_b64(key).map_err(|e| format!("Некорректный PresharedKey: {e}"))?,
            ),
            None => None,
        };

        let endpoint = resolve_endpoint(&config.endpoint)?;
        let bind_addr = if endpoint.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let socket = UdpSocket::bind(bind_addr)
            .map_err(|e| format!("Не удалось открыть UDP-сокет ({bind_addr}): {e}"))?;
        socket
            .connect(endpoint)
            .map_err(|e| format!("Не удалось подключить UDP-сокет к {endpoint}: {e}"))?;
        let _ = socket.set_read_timeout(Some(SOCKET_POLL));

        // Sender index: random-looking value derived from the private key.
        let mut index = u32::from_le_bytes([
            private_bytes[4],
            private_bytes[5],
            private_bytes[6],
            private_bytes[7],
        ]);
        if index == 0 {
            index = 1;
        }
        let keepalive = if config.persistent_keepalive == 0 {
            None
        } else {
            Some(config.persistent_keepalive)
        };

        let mut tun = Tunn::new(
            StaticSecret::from(private_bytes),
            PublicKey::from(peer_bytes),
            preshared,
            keepalive,
            index,
            None,
        );

        // Send the first handshake initiation immediately.
        let mut handshake_buf = vec![0u8; 256];
        match own(tun.format_handshake_initiation(&mut handshake_buf, false)) {
            Outcome::Net(packet) => {
                socket
                    .send(&packet)
                    .map_err(|e| format!("Не удалось отправить handshake на {endpoint}: {e}"))?;
            }
            Outcome::Err(e) => {
                return Err(format!(
                    "Не удалось сформировать WireGuard handshake: {e:?}"
                ));
            }
            _ => {}
        }

        let socket = Arc::new(socket);
        let inner = Arc::new(Inner {
            tun: Mutex::new(tun),
            socket: socket.clone(),
            endpoint_display: config.endpoint.clone(),
            stop: AtomicBool::new(false),
            error: Mutex::new(None),
        });

        let rx_inner = inner.clone();
        let rx_sink = sink.clone();
        let rx_thread = thread::Builder::new()
            .name("plane-wg-rx".to_string())
            .spawn(move || rx_loop(rx_inner, rx_sink))
            .map_err(|e| format!("Не удалось запустить поток приёма: {e}"))?;

        let timer_inner = inner.clone();
        let timer_thread = match thread::Builder::new()
            .name("plane-wg-timer".to_string())
            .spawn(move || timer_loop(timer_inner, sink))
        {
            Ok(handle) => handle,
            Err(e) => {
                inner.stop.store(true, Ordering::SeqCst);
                let _ = rx_thread.join();
                return Err(format!("Не удалось запустить поток таймеров: {e}"));
            }
        };

        Ok(Tunnel {
            inner,
            threads: Mutex::new(vec![rx_thread, timer_thread]),
        })
    }

    /// Encrypt one outbound IP packet and send it to the peer.
    pub fn send_ip_packet(&self, packet: &[u8]) -> Result<(), String> {
        if self.inner.stop.load(Ordering::SeqCst) {
            return Err("Туннель остановлен".to_string());
        }
        if packet.is_empty() {
            return Ok(());
        }
        let version = packet[0] >> 4;
        if version != 4 && version != 6 {
            return Err("Пакет не является IPv4/IPv6-пакетом".to_string());
        }

        let mut net_out: Option<Vec<u8>> = None;
        {
            let mut tun = match self.inner.tun.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            // BoringTun requires dst >= src.len() + 32 and at least 148 bytes.
            let mut dst = vec![0u8; (packet.len() + 64).max(256)];
            match own(tun.encapsulate(packet, &mut dst)) {
                Outcome::Net(encrypted) => net_out = Some(encrypted),
                Outcome::Err(WireGuardError::ConnectionExpired) => {
                    // Keys expired; restart the handshake. The packet was
                    // queued by encapsulate() and will be sent after the
                    // new session is established.
                    match own(tun.format_handshake_initiation(&mut dst, true)) {
                        Outcome::Net(init) => net_out = Some(init),
                        Outcome::Err(e) => {
                            return Err(format!("Ошибка перезапуска handshake: {e:?}"))
                        }
                        _ => {}
                    }
                }
                Outcome::Err(e) => {
                    return Err(format!("Ошибка шифрования WireGuard: {e:?}"));
                }
                Outcome::Done => {}
                Outcome::Tunnel(_, _) => {}
            }
        }

        if let Some(encrypted) = net_out {
            self.inner
                .socket
                .send(&encrypted)
                .map_err(|e| format!("Ошибка отправки UDP на сервер: {e}"))?;
        }
        Ok(())
    }

    /// Current tunnel status snapshot.
    pub fn status(&self) -> TunnelStatus {
        let (handshake_age, tx, rx, loss, rtt) = match self.inner.tun.lock() {
            Ok(guard) => guard.stats(),
            Err(poisoned) => poisoned.into_inner().stats(),
        };
        let error = self.inner.error();
        let connected = handshake_age.is_some() && error.is_none();
        let state = if connected {
            "connected"
        } else if error.is_some() {
            "error"
        } else {
            "connecting"
        };
        TunnelStatus {
            connected,
            state: state.to_string(),
            endpoint: self.inner.endpoint_display.clone(),
            tx_bytes: tx as u64,
            rx_bytes: rx as u64,
            last_handshake_age_secs: handshake_age.map(|age| age.as_secs()),
            rtt_ms: rtt,
            loss,
            error,
        }
    }

    /// Stop the engine and wait for its threads (bounded by ~250 ms).
    /// Safe to call more than once.
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        let handles = match self.threads.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::generate_keypair;
    use std::net::Ipv4Addr;
    use std::sync::mpsc;
    use std::time::Instant;

    /// Build a minimal valid IPv4/UDP packet (20-byte header + 8-byte UDP).
    fn fake_ipv4_udp_packet() -> Vec<u8> {
        let mut packet = Vec::with_capacity(28);
        packet.push(0x45); // IPv4, IHL 5
        packet.push(0x00);
        packet.extend_from_slice(&28u16.to_be_bytes()); // total length
        packet.extend_from_slice(&[0x00, 0x01]); // identification
        packet.extend_from_slice(&[0x40, 0x00]); // DF
        packet.push(64); // TTL
        packet.push(17); // UDP
        packet.extend_from_slice(&[0x00, 0x00]); // checksum (not validated by BoringTun)
        packet.extend_from_slice(&Ipv4Addr::new(10, 0, 0, 2).octets());
        packet.extend_from_slice(&Ipv4Addr::new(10, 0, 0, 1).octets());
        // UDP header + 0 bytes payload.
        packet.extend_from_slice(&12345u16.to_be_bytes());
        packet.extend_from_slice(&53u16.to_be_bytes());
        packet.extend_from_slice(&8u16.to_be_bytes());
        packet.extend_from_slice(&[0x00, 0x00]);
        packet
    }

    /// A tiny WireGuard "server" that accepts the handshake and echoes
    /// decrypted IP packets back through the tunnel. Used only in tests.
    fn spawn_echo_peer(
        server_socket: UdpSocket,
        server_private: [u8; 32],
        client_public: [u8; 32],
        stop: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        server_socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        thread::spawn(move || {
            let mut tun = Tunn::new(
                StaticSecret::from(server_private),
                PublicKey::from(client_public),
                None,
                None,
                7,
                None,
            );
            let mut recv_buf = vec![0u8; MAX_PACKET_SIZE];
            let mut dst = vec![0u8; MAX_PACKET_SIZE];
            while !stop.load(Ordering::SeqCst) {
                let (n, src) = match server_socket.recv_from(&mut recv_buf) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let mut net_out: Vec<Vec<u8>> = Vec::new();
                let mut ip_out: Vec<Vec<u8>> = Vec::new();
                {
                    let mut outcome = own(tun.decapsulate(Some(src.ip()), &recv_buf[..n], &mut dst));
                    let mut guard = 0;
                    loop {
                        match outcome {
                            Outcome::Done | Outcome::Err(_) => break,
                            Outcome::Net(p) => {
                                net_out.push(p);
                                outcome = own(tun.decapsulate(None, &[], &mut dst));
                            }
                            Outcome::Tunnel(p, _) => {
                                ip_out.push(p);
                                outcome = own(tun.decapsulate(None, &[], &mut dst));
                            }
                        }
                        guard += 1;
                        if guard > 1024 {
                            break;
                        }
                    }
                    for ip in &ip_out {
                        if let Outcome::Net(encrypted) = own(tun.encapsulate(ip, &mut dst)) {
                            net_out.push(encrypted);
                        }
                    }
                }
                for p in net_out {
                    let _ = server_socket.send_to(&p, src);
                }
            }
        })
    }

    #[test]
    fn handshake_and_echo_through_real_boringtun_peer() {
        let (client_private, client_public) = generate_keypair();
        let (server_private, server_public) = generate_keypair();

        let server_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let server_addr = server_socket.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_peer = stop.clone();
        let server_thread = spawn_echo_peer(
            server_socket,
            decode_key_b64(&server_private).unwrap(),
            decode_key_b64(&client_public).unwrap(),
            stop_peer,
        );

        let config = WgConfig {
            private_key: client_private.clone(),
            public_key: client_public.clone(),
            address_v4: Some("10.0.0.2".parse().unwrap()),
            address_v6: None,
            dns: vec![],
            mtu: 1280,
            peer_public_key: server_public.clone(),
            preshared_key: None,
            endpoint: server_addr.to_string(),
            allowed_ips: vec!["0.0.0.0/0".into()],
            persistent_keepalive: 25,
            source: "test".into(),
            name: "test".into(),
        };

        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let sink: PacketSink = Arc::new(move |packet: &[u8], family: u8| {
            assert_eq!(family, 4);
            let _ = tx.send(packet.to_vec());
        });

        let tunnel = Tunnel::start(&config, sink).expect("tunnel starts");
        let packet = fake_ipv4_udp_packet();

        // Send while the handshake may still be in progress: BoringTun queues
        // the packet and flushes it once the session is established.
        tunnel.send_ip_packet(&packet).expect("send packet");

        let received = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("echoed IP packet arrived through the tunnel");
        assert_eq!(received, packet);

        // Status must report an established, connected tunnel with counters.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let status = tunnel.status();
            if status.connected {
                assert_eq!(status.state, "connected");
                assert!(status.tx_bytes >= packet.len() as u64);
                assert!(status.rx_bytes >= packet.len() as u64);
                assert!(status.last_handshake_age_secs.is_some());
                assert!(status.error.is_none());
                break;
            }
            assert!(Instant::now() < deadline, "tunnel never reported connected");
            thread::sleep(Duration::from_millis(20));
        }

        // A second packet uses the established session directly.
        tunnel.send_ip_packet(&packet).expect("send second packet");
        let received2 = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("second echoed packet");
        assert_eq!(received2, packet);

        tunnel.stop();
        stop.store(true, Ordering::SeqCst);
        server_thread.join().unwrap();
    }

    #[test]
    fn rejects_invalid_configuration() {
        let (private, public) = generate_keypair();
        let (_other_private, other_public) = generate_keypair();
        let base = WgConfig {
            private_key: private,
            public_key: public,
            address_v4: Some("10.0.0.2".parse().unwrap()),
            address_v6: None,
            dns: vec![],
            mtu: 1280,
            peer_public_key: other_public,
            preshared_key: None,
            endpoint: "127.0.0.1:1".into(),
            allowed_ips: vec![],
            persistent_keepalive: 0,
            source: "test".into(),
            name: "test".into(),
        };
        let sink: PacketSink = Arc::new(|_, _| {});

        let mut bad_key = base.clone();
        bad_key.private_key = "AAAA".into();
        let err = Tunnel::start(&bad_key, sink.clone()).err().unwrap();
        assert!(err.contains("приватный ключ"), "{err}");

        let mut bad_peer = base.clone();
        bad_peer.peer_public_key = "AAAA".into();
        let err = Tunnel::start(&bad_peer, sink.clone()).err().unwrap();
        assert!(err.contains("публичный ключ"), "{err}");

        let mut bad_endpoint = base.clone();
        bad_endpoint.endpoint = "2606:4700::1:2408".into();
        let err = Tunnel::start(&bad_endpoint, sink.clone()).err().unwrap();
        assert!(err.contains("квадратные скобки"), "{err}");

        let mut bad_psk = base.clone();
        bad_psk.preshared_key = Some("not-base64".into());
        let err = Tunnel::start(&bad_psk, sink.clone()).err().unwrap();
        assert!(err.contains("PresharedKey"), "{err}");

        let mut unresolved = base;
        unresolved.endpoint = "this-host-does-not-exist.invalid:2408".into();
        let err = Tunnel::start(&unresolved, sink).err().unwrap();
        assert!(err.contains("разрешить"), "{err}");
    }

    #[test]
    fn send_rejects_non_ip_packets_and_stops_cleanly() {
        let (private, public) = generate_keypair();
        let (_server_private, server_public) = generate_keypair();
        let config = WgConfig {
            private_key: private,
            public_key: public,
            address_v4: Some("10.0.0.2".parse().unwrap()),
            address_v6: None,
            dns: vec![],
            mtu: 1280,
            peer_public_key: server_public,
            preshared_key: None,
            endpoint: "127.0.0.1:9".into(),
            allowed_ips: vec![],
            persistent_keepalive: 0,
            source: "test".into(),
            name: "test".into(),
        };
        let sink: PacketSink = Arc::new(|_, _| {});
        let tunnel = Tunnel::start(&config, sink).expect("start");
        assert!(tunnel.send_ip_packet(&[0x00, 0x01, 0x02]).is_err());
        assert!(tunnel.send_ip_packet(&[]).is_ok());
        tunnel.stop();
        tunnel.stop(); // idempotent
        let err = tunnel.send_ip_packet(&[0x45; 20]).unwrap_err();
        assert!(err.contains("остановлен"), "{err}");
        let status = tunnel.status();
        assert!(!status.connected);
    }
}
