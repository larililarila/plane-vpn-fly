import Foundation
import NetworkExtension

enum ConnectionPhase: Equatable {
    case idle
    case registering
    case connecting
    case connected
    case disconnecting

    var isBusy: Bool {
        self == .registering || self == .connecting || self == .disconnecting
    }
}

enum ConfigMode: String {
    case warp
    case custom
}

/// Owns the `NETunnelProviderManager`, WARP registration and the connection
/// state machine used by the SwiftUI interface.
final class TunnelManager: NSObject, ObservableObject {
    static let providerBundleIdentifier = "com.planevpnfly.app.tunnel"
    private static let selectedServerKey = "selectedServerID"
    private static let configModeKey = "configMode"

    @Published private(set) var phase: ConnectionPhase = .idle
    @Published private(set) var connectedDate: Date?
    @Published private(set) var statusDetails: TunnelStatus?
    @Published var lastError: String?
    @Published private(set) var hasCustomConfig: Bool = false

    @Published var selectedServerID: String = ServerCatalog.autoID {
        didSet {
            UserDefaults.standard.set(selectedServerID, forKey: Self.selectedServerKey)
            if configMode == .custom {
                configMode = .warp
            }
        }
    }

    @Published var configMode: ConfigMode = .warp {
        didSet {
            if oldValue != configMode {
                UserDefaults.standard.set(configMode.rawValue, forKey: Self.configModeKey)
            }
        }
    }

    private var manager: NETunnelProviderManager?
    private var statusTimer: Timer?
    private var statusObserver: NSObjectProtocol?
    private var isStartRequested = false
    private var startTunnelCalled = false

    override init() {
        super.init()
        let defaults = UserDefaults.standard
        if let stored = defaults.string(forKey: Self.selectedServerKey),
           ServerCatalog.options.contains(where: { $0.id == stored }) {
            selectedServerID = stored
        }
        refreshCustomConfigFlag()
        if defaults.string(forKey: Self.configModeKey) == ConfigMode.custom.rawValue, hasCustomConfig {
            configMode = .custom
        }
        statusObserver = NotificationCenter.default.addObserver(
            forName: .NEVPNStatusDidChange,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.handleStatusChange()
        }
        reloadManager { [weak self] in
            self?.handleStatusChange()
        }
    }

    deinit {
        if let statusObserver {
            NotificationCenter.default.removeObserver(statusObserver)
        }
        statusTimer?.invalidate()
    }

    // MARK: - Derived state

    var isConnected: Bool { phase == .connected }

    var canDisconnect: Bool { phase == .connected || phase == .connecting }

    var buttonTitle: String {
        switch phase {
        case .idle: return "Подключиться"
        case .registering: return "Регистрация WARP…"
        case .connecting: return "Подключение…"
        case .connected: return "Отключиться"
        case .disconnecting: return "Отключение…"
        }
    }

    var statusTitle: String {
        switch phase {
        case .idle: return "Не подключено"
        case .registering: return "Получаем бесплатный ключ WARP…"
        case .connecting: return "Устанавливаем соединение…"
        case .connected: return "Защищённое соединение"
        case .disconnecting: return "Отключение…"
        }
    }

    var statusSubtitle: String {
        switch phase {
        case .idle:
            return "Трафик не защищён"
        case .registering:
            return "Запрос к api.cloudflareclient.com"
        case .connecting:
            return configMode == .custom ? "Свой конфиг WireGuard" : "Сервер: \(activeServerName)"
        case .connected:
            if let status = statusDetails {
                let endpoint = status.endpoint.isEmpty ? activeServerName : status.endpoint
                return "Сервер: \(endpoint)"
            }
            return configMode == .custom ? "Свой конфиг WireGuard" : "Сервер: \(activeServerName)"
        case .disconnecting:
            return "Закрываем туннель"
        }
    }

    var activeServerName: String {
        if configMode == .custom { return "Свой конфиг WireGuard" }
        return ServerCatalog.option(id: selectedServerID).name
    }

    // MARK: - Connect / disconnect

    func connect() {
        guard phase == .idle else { return }
        lastError = nil

        if configMode == .custom {
            guard let json = KeychainStore.loadString(account: KeychainAccount.customConfig),
                  CoreBridge.decodeConfig(json) != nil else {
                lastError = "Сохранённый конфиг WireGuard не найден или повреждён. Импортируйте его заново."
                configMode = .warp
                return
            }
            beginStart()
            startTunnel(withConfigJson: json)
            return
        }

        let serverID = selectedServerID
        if let cached = loadSavedWarpRegistration() {
            let config = warpConfig(from: cached, serverID: serverID)
            guard let json = CoreBridge.encodeConfig(config) else {
                lastError = "Не удалось подготовить конфигурацию WARP."
                return
            }
            beginStart()
            startTunnel(withConfigJson: json)
            return
        }

        // No registration yet: register a free WARP device in the background.
        beginStart()
        phase = .registering
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result = CoreBridge.registerWarp(apiBase: nil, endpointOverride: nil)
            DispatchQueue.main.async {
                guard let self else { return }
                switch result {
                case .success(let registration):
                    guard let encoded = try? JSONEncoder().encode(registration),
                          let text = String(data: encoded, encoding: .utf8),
                          KeychainStore.saveString(text, account: KeychainAccount.warpRegistration) else {
                        self.failStart("Не удалось сохранить регистрацию WARP в связке ключей устройства.")
                        return
                    }
                    let config = self.warpConfig(from: registration, serverID: serverID)
                    guard let json = CoreBridge.encodeConfig(config) else {
                        self.failStart("Не удалось подготовить конфигурацию WARP.")
                        return
                    }
                    self.phase = .connecting
                    self.startTunnel(withConfigJson: json)
                case .failure(let error):
                    self.failStart(error.message)
                }
            }
        }
    }

    func disconnect() {
        guard canDisconnect else { return }
        isStartRequested = false
        startTunnelCalled = false
        phase = .disconnecting
        manager?.connection.stopVPNTunnel()
        // Safety net: if the system never reports .disconnected, return to idle.
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
            guard let self else { return }
            if self.phase == .disconnecting {
                self.phase = .idle
                self.connectedDate = nil
            }
        }
    }

    func dismissError() {
        lastError = nil
    }

    // MARK: - Configuration management

    func refreshCustomConfigFlag() {
        hasCustomConfig = KeychainStore.loadString(account: KeychainAccount.customConfig) != nil
    }

    func loadCustomConfig() -> WgConfig? {
        guard let text = KeychainStore.loadString(account: KeychainAccount.customConfig) else { return nil }
        return CoreBridge.decodeConfig(text)
    }

    @discardableResult
    func saveCustomConfig(_ config: WgConfig) -> Bool {
        guard let json = CoreBridge.encodeConfig(config),
              KeychainStore.saveString(json, account: KeychainAccount.customConfig) else {
            return false
        }
        hasCustomConfig = true
        configMode = .custom
        return true
    }

    func deleteCustomConfig() {
        KeychainStore.delete(account: KeychainAccount.customConfig)
        hasCustomConfig = false
        if configMode == .custom {
            configMode = .warp
        }
    }

    func selectServer(_ id: String) {
        selectedServerID = id
    }

    func selectCustomMode() {
        guard hasCustomConfig else { return }
        configMode = .custom
    }

    func resetWarpRegistration() {
        KeychainStore.delete(account: KeychainAccount.warpRegistration)
    }

    // MARK: - Private helpers

    private func beginStart() {
        isStartRequested = true
        startTunnelCalled = false
        phase = .connecting
    }

    private func failStart(_ message: String) {
        isStartRequested = false
        startTunnelCalled = false
        phase = .idle
        lastError = message
    }

    private func warpConfig(from registration: WarpRegistration, serverID: String) -> WgConfig {
        var config = registration.config
        if let override = ServerCatalog.option(id: serverID).endpointOverride {
            config.endpoint = override
        }
        return config
    }

    private func loadSavedWarpRegistration() -> WarpRegistration? {
        guard let text = KeychainStore.loadString(account: KeychainAccount.warpRegistration),
              let data = text.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(WarpRegistration.self, from: data)
    }

    private func reloadManager(completion: (() -> Void)? = nil) {
        NETunnelProviderManager.loadAllFromPreferences { [weak self] managers, _ in
            DispatchQueue.main.async {
                guard let self else { return }
                self.manager = (managers ?? []).first { manager in
                    (manager.protocolConfiguration as? NETunnelProviderProtocol)?.providerBundleIdentifier
                        == Self.providerBundleIdentifier
                }
                completion?()
            }
        }
    }

    private func startTunnel(withConfigJson configJson: String) {
        let bundleID = Self.providerBundleIdentifier
        NETunnelProviderManager.loadAllFromPreferences { [weak self] managers, _ in
            DispatchQueue.main.async {
                guard let self else { return }
                let existing = (managers ?? []).first { manager in
                    (manager.protocolConfiguration as? NETunnelProviderProtocol)?.providerBundleIdentifier == bundleID
                }
                let manager = existing ?? NETunnelProviderManager()
                let proto: NETunnelProviderProtocol
                if let existingProto = manager.protocolConfiguration as? NETunnelProviderProtocol {
                    proto = existingProto
                } else {
                    proto = NETunnelProviderProtocol()
                }
                proto.providerBundleIdentifier = bundleID
                proto.serverAddress = "Plane VPN Fly"
                proto.providerConfiguration = ["wgConfig": configJson]
                proto.disconnectOnSleep = false
                manager.protocolConfiguration = proto
                manager.localizedDescription = "Plane VPN Fly"
                manager.isEnabled = true
                manager.isOnDemandEnabled = false

                manager.saveToPreferences { error in
                    DispatchQueue.main.async {
                        guard let self else { return }
                        if let error {
                            self.failStart("Не удалось сохранить настройки VPN: \(error.localizedDescription)")
                            return
                        }
                        self.manager = manager
                        manager.loadFromPreferences { error in
                            DispatchQueue.main.async {
                                guard let self else { return }
                                if let error {
                                    self.failStart("Не удалось загрузить настройки VPN: \(error.localizedDescription)")
                                    return
                                }
                                guard let session = manager.connection as? NETunnelProviderSession else {
                                    self.failStart("Система не поддерживает туннельные VPN-подключения.")
                                    return
                                }
                                do {
                                    try session.startTunnel(options: nil)
                                    self.startTunnelCalled = true
                                    if self.phase != .connected {
                                        self.phase = .connecting
                                    }
                                } catch {
                                    self.failStart("Не удалось запустить VPN: \(error.localizedDescription)")
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    private func handleStatusChange() {
        guard let manager else { return }
        switch manager.connection.status {
        case .connected:
            isStartRequested = false
            startTunnelCalled = false
            if phase != .connected {
                phase = .connected
                if connectedDate == nil { connectedDate = Date() }
                startStatusPolling()
                pollStatus()
            }
        case .connecting, .reasserting:
            if phase != .disconnecting {
                phase = .connecting
            }
        case .disconnecting:
            phase = .disconnecting
        case .disconnected:
            stopStatusPolling()
            let wasStarting = isStartRequested && startTunnelCalled
            isStartRequested = false
            startTunnelCalled = false
            connectedDate = nil
            statusDetails = nil
            phase = .idle
            if wasStarting {
                fetchLastDisconnectError { [weak self] error in
                    guard let self else { return }
                    if let error {
                        self.lastError = error.localizedDescription
                    } else {
                        self.lastError = "Не удалось подключиться к VPN. Проверьте, что в настройках VPN разрешено добавление конфигураций, и попробуйте ещё раз."
                    }
                }
            }
        case .invalid:
            break
        @unknown default:
            break
        }
    }

    private func fetchLastDisconnectError(completion: @escaping (Error?) -> Void) {
        guard let connection = manager?.connection else {
            completion(nil)
            return
        }
        connection.fetchLastDisconnectError { error in
            DispatchQueue.main.async { completion(error) }
        }
    }

    private func startStatusPolling() {
        stopStatusPolling()
        let timer = Timer(timeInterval: 2.0, repeats: true) { [weak self] _ in
            self?.pollStatus()
        }
        RunLoop.main.add(timer, forMode: .common)
        statusTimer = timer
    }

    private func stopStatusPolling() {
        statusTimer?.invalidate()
        statusTimer = nil
    }

    private func pollStatus() {
        guard phase == .connected,
              let manager,
              let session = manager.connection as? NETunnelProviderSession else { return }
        do {
            try session.sendProviderMessage(Data("status".utf8)) { [weak self] response in
                guard let response,
                      let status = try? JSONDecoder().decode(TunnelStatus.self, from: response) else { return }
                DispatchQueue.main.async {
                    guard let self else { return }
                    if self.phase == .connected {
                        self.statusDetails = status
                    }
                }
            }
        } catch {
            // Provider session is not ready yet; the next tick will retry.
        }
    }
}
