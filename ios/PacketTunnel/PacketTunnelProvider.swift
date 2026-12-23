import Foundation
import NetworkExtension

/// Entry point for the Rust engine callback. May be called from engine threads.
private func planeTunnelPacketCallback(
    _ ctx: UnsafeMutableRawPointer?,
    _ packet: UnsafePointer<UInt8>?,
    _ len: Int,
    _ family: Int32
) {
    guard let ctx, let packet, len > 0 else { return }
    let provider = Unmanaged<PacketTunnelProvider>.fromOpaque(ctx).takeUnretainedValue()
    provider.handleIncomingPacket(packet, length: len, family: family)
}

/// Packet tunnel provider that bridges the iOS packet flow to the Rust
/// WireGuard engine (BoringTun) and tunes the tunnel network settings.
final class PacketTunnelProvider: NEPacketTunnelProvider {
    private let tunnelLock = NSLock()
    private var tunnelHandle: OpaquePointer?
    private var isRunning = false

    private let packetQueue = DispatchQueue(label: "com.planevpnfly.app.tunnel.packets")
    private let statusQueue = DispatchQueue(label: "com.planevpnfly.app.tunnel.status")
    private var handshakeTimer: DispatchSourceTimer?

    private static let handshakeTimeout: TimeInterval = 15

    // MARK: - Start / stop

    override func startTunnel(options: [String: NSObject]?, completionHandler: @escaping (Error?) -> Void) {
        guard let protocolConfiguration = self.protocolConfiguration as? NETunnelProviderProtocol,
              let configJson = protocolConfiguration.providerConfiguration?["wgConfig"] as? String,
              let config = CoreBridge.decodeConfig(configJson) else {
            completionHandler(Self.error("Не передана конфигурация WireGuard. Подключитесь заново из приложения."))
            return
        }
        guard config.addressV4 != nil || config.addressV6 != nil else {
            completionHandler(Self.error("В конфигурации нет адреса туннеля (Address)."))
            return
        }

        // Start the Rust engine first: it resolves the endpoint and binds the
        // UDP socket, so bad configs fail fast with a precise message before
        // the system routes any traffic into the tunnel.
        var errorBuffer = [CChar](repeating: 0, count: 512)
        let startedHandle = configJson.withCString { jsonPointer in
            plane_vpn_tunnel_start(
                jsonPointer,
                planeTunnelPacketCallback,
                Unmanaged.passUnretained(self).toOpaque(),
                &errorBuffer,
                errorBuffer.count
            )
        }
        guard let startedHandle else {
            let message = Self.string(from: errorBuffer) ?? "Не удалось запустить WireGuard-туннель."
            completionHandler(Self.error(message))
            return
        }
        tunnelLock.lock()
        tunnelHandle = startedHandle
        isRunning = true
        tunnelLock.unlock()

        let settings = buildSettings(for: config)
        packetFlow.setTunnelNetworkSettings(settings) { [weak self] error in
            guard let self else { return }
            if let error {
                self.stopEngine()
                completionHandler(Self.error("iOS не смогла применить настройки VPN: \(error.localizedDescription)"))
                return
            }
            completionHandler(nil)
            self.startReadLoop()
            self.startHandshakeWatchdog()
        }
    }

    override func stopTunnel(with reason: NEProviderStopReason, completionHandler: @escaping () -> Void) {
        handshakeTimer?.cancel()
        handshakeTimer = nil
        stopEngine()
        completionHandler()
    }

    /// App-side status requests arrive here; always answer with the Rust
    /// tunnel status JSON (or nil when no tunnel is running).
    override func handleAppMessage(_ messageData: Data, completionHandler: ((Data?) -> Void)?) {
        guard let completionHandler else { return }
        completionHandler(statusData())
    }

    // MARK: - Packet / status plumbing

    /// Called (from Rust engine threads) for every decrypted inbound IP packet.
    func handleIncomingPacket(_ packet: UnsafePointer<UInt8>, length: Int, family: Int32) {
        guard length > 0 else { return }
        let data = Data(bytes: packet, count: length)
        let protocolNumber = NSNumber(value: family == 6 ? AF_INET6 : AF_INET)
        packetQueue.async { [weak self] in
            guard let self else { return }
            guard self.runningSnapshot() else { return }
            self.packetFlow.writePackets([data], withProtocols: [protocolNumber])
        }
    }

    private func startReadLoop() {
        packetFlow.readPackets { [weak self] packets, _ in
            guard let self else { return }
            var stillRunning = false
            self.tunnelLock.lock()
            if self.isRunning, let handle = self.tunnelHandle {
                stillRunning = true
                for packet in packets where !packet.isEmpty {
                    packet.withUnsafeBytes { rawBuffer in
                        guard let base = rawBuffer.bindMemory(to: UInt8.self).baseAddress else { return }
                        _ = plane_vpn_tunnel_send(handle, base, packet.count)
                    }
                }
            }
            self.tunnelLock.unlock()
            if stillRunning {
                self.startReadLoop()
            }
        }
    }

    private func runningSnapshot() -> Bool {
        tunnelLock.lock()
        defer { tunnelLock.unlock() }
        return isRunning && tunnelHandle != nil
    }

    private func statusData() -> Data? {
        tunnelLock.lock()
        let handle = tunnelHandle
        tunnelLock.unlock()
        guard let handle else { return nil }

        var buffer = [CChar](repeating: 0, count: 1024)
        var result = plane_vpn_tunnel_status(handle, &buffer, buffer.count)
        if result < 0 {
            let needed = Int(-result)
            if needed > buffer.count && needed <= 65_536 {
                buffer = [CChar](repeating: 0, count: needed)
                result = plane_vpn_tunnel_status(handle, &buffer, buffer.count)
            }
        }
        guard result == 0, let end = buffer.firstIndex(of: 0) else { return nil }
        return Data(buffer[..<end].map { UInt8(bitPattern: $0) })
    }

    private func currentStatus() -> TunnelStatus? {
        guard let data = statusData() else { return nil }
        return try? JSONDecoder().decode(TunnelStatus.self, from: data)
    }

    private func stopEngine() {
        tunnelLock.lock()
        isRunning = false
        let handle = tunnelHandle
        tunnelHandle = nil
        if let handle {
            plane_vpn_tunnel_stop(handle)
            plane_vpn_tunnel_free(handle)
        }
        tunnelLock.unlock()
    }

    // MARK: - Handshake watchdog

    private func startHandshakeWatchdog() {
        let started = DispatchTime.now().uptimeNanoseconds
        let timer = DispatchSource.makeTimerSource(queue: statusQueue)
        timer.schedule(deadline: .now() + 1.0, repeating: 0.5)
        timer.setEventHandler { [weak self] in
            guard let self else {
                timer.cancel()
                return
            }
            guard self.runningSnapshot() else {
                timer.cancel()
                return
            }
            guard let status = self.currentStatus() else {
                return
            }
            if status.connected {
                timer.cancel()
                return
            }
            if let error = status.error {
                timer.cancel()
                self.cancelTunnelWithError(Self.error("VPN-туннель остановлен: \(error)"))
                return
            }
            let elapsed = Double(DispatchTime.now().uptimeNanoseconds - started) / 1_000_000_000
            if elapsed >= Self.handshakeTimeout {
                timer.cancel()
                self.cancelTunnelWithError(Self.error(
                    "Не удалось установить WireGuard-соединение за \(Int(Self.handshakeTimeout)) с. " +
                    "Сервер \(status.endpoint) не отвечает — возможно, UDP заблокирован в вашей сети. " +
                    "Попробуйте другой сервер или импортируйте свой WireGuard-конфиг."
                ))
            }
        }
        handshakeTimer = timer
        timer.resume()
    }

    // MARK: - Network settings

    private func buildSettings(for config: WgConfig) -> NEPacketTunnelNetworkSettings {
        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        settings.mtu = NSNumber(value: max(576, min(config.mtu, 1500)))

        if let addressV4 = config.addressV4 {
            let ipv4 = NEIPv4Settings(addresses: [addressV4], subnetMasks: ["255.255.255.255"])
            ipv4.includedRoutes = [NEIPv4Route.default()]
            settings.ipv4Settings = ipv4
        }
        if let addressV6 = config.addressV6 {
            let ipv6 = NEIPv6Settings(addresses: [addressV6], networkPrefixLengths: [NSNumber(value: 128)])
            ipv6.includedRoutes = [NEIPv6Route.default()]
            settings.ipv6Settings = ipv6
        }

        var servers = config.dns.filter { !$0.isEmpty }
        if servers.isEmpty {
            if config.addressV4 != nil {
                servers = ["1.1.1.1", "1.0.0.1"]
            } else {
                servers = ["2606:4700:4700::1111", "2606:4700:4700::1001"]
            }
        }
        let dns = NEDNSSettings(servers: servers)
        dns.matchDomains = [""]
        settings.dnsSettings = dns
        return settings
    }

    // MARK: - Helpers

    private static func error(_ message: String) -> NSError {
        NSError(
            domain: "com.planevpnfly.app.tunnel",
            code: 1,
            userInfo: [NSLocalizedDescriptionKey: message]
        )
    }

    private static func string(from buffer: [CChar]) -> String? {
        guard let end = buffer.firstIndex(of: 0) else { return nil }
        let bytes = buffer[..<end].map { UInt8(bitPattern: $0) }
        return String(bytes: bytes, encoding: .utf8)
    }
}
