import Foundation

/// An error carrying a user-facing (Russian) message from the Rust core.
struct CoreError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

/// WireGuard client configuration. Mirrors `plane_vpn_core::config::WgConfig`
/// (JSON keys are snake_case, matching the Rust serde representation).
struct WgConfig: Codable, Equatable {
    var privateKey: String
    var publicKey: String
    var addressV4: String?
    var addressV6: String?
    var dns: [String]
    var mtu: Int
    var peerPublicKey: String
    var presharedKey: String?
    var endpoint: String
    var allowedIps: [String]
    var persistentKeepalive: Int
    var source: String
    var name: String

    enum CodingKeys: String, CodingKey {
        case privateKey = "private_key"
        case publicKey = "public_key"
        case addressV4 = "address_v4"
        case addressV6 = "address_v6"
        case dns
        case mtu
        case peerPublicKey = "peer_public_key"
        case presharedKey = "preshared_key"
        case endpoint
        case allowedIps = "allowed_ips"
        case persistentKeepalive = "persistent_keepalive"
        case source
        case name
    }

    var isWarp: Bool { source == "warp" }
}

/// A registered free Cloudflare WARP device. Mirrors
/// `plane_vpn_core::warp::WarpRegistration`. Contains secrets: store in Keychain only.
struct WarpRegistration: Codable {
    var config: WgConfig
    var deviceId: String
    var token: String
    var warpEnabled: Bool
    var accountType: String
    var registeredAt: UInt64

    enum CodingKeys: String, CodingKey {
        case config
        case deviceId = "device_id"
        case token
        case warpEnabled = "warp_enabled"
        case accountType = "account_type"
        case registeredAt = "registered_at"
    }
}

/// Snapshot of the running tunnel, produced by `plane_vpn_tunnel_status`.
struct TunnelStatus: Codable, Equatable {
    var connected: Bool
    var state: String
    var endpoint: String
    var txBytes: UInt64
    var rxBytes: UInt64
    var lastHandshakeAgeSecs: UInt64?
    var rttMs: UInt32?
    var loss: Float
    var error: String?

    enum CodingKeys: String, CodingKey {
        case connected
        case state
        case endpoint
        case txBytes = "tx_bytes"
        case rxBytes = "rx_bytes"
        case lastHandshakeAgeSecs = "last_handshake_age_secs"
        case rttMs = "rtt_ms"
        case loss
        case error
    }

    var displayState: String {
        switch state {
        case "connected": return "Подключено"
        case "connecting": return "Подключение…"
        default: return "Ошибка"
        }
    }
}

/// A selectable WARP endpoint (or "Auto").
struct ServerOption: Identifiable, Hashable {
    let id: String
    let name: String
    let detail: String
    let endpointOverride: String?
}

enum ServerCatalog {
    static let autoID = "auto"
    static let customID = "custom"

    static let options: [ServerOption] = [
        ServerOption(
            id: autoID,
            name: "Авто (рекомендуется)",
            detail: "Cloudflare сам назначит ближайший сервер",
            endpointOverride: nil
        ),
        ServerOption(
            id: "engage",
            name: "engage.cloudflareclient.com",
            detail: "Стандартный домен WARP · порт 2408",
            endpointOverride: "engage.cloudflareclient.com:2408"
        ),
        ServerOption(
            id: "162.159.192.1:2408",
            name: "162.159.192.1",
            detail: "WARP · порт 2408",
            endpointOverride: "162.159.192.1:2408"
        ),
        ServerOption(
            id: "162.159.193.1:2408",
            name: "162.159.193.1",
            detail: "WARP · порт 2408",
            endpointOverride: "162.159.193.1:2408"
        ),
        ServerOption(
            id: "188.114.96.1:2408",
            name: "188.114.96.1",
            detail: "WARP · порт 2408",
            endpointOverride: "188.114.96.1:2408"
        ),
        ServerOption(
            id: "188.114.97.1:2408",
            name: "188.114.97.1",
            detail: "WARP · порт 2408",
            endpointOverride: "188.114.97.1:2408"
        ),
        ServerOption(
            id: "188.114.98.1:2408",
            name: "188.114.98.1",
            detail: "WARP · порт 2408",
            endpointOverride: "188.114.98.1:2408"
        ),
        ServerOption(
            id: "188.114.99.1:2408",
            name: "188.114.99.1",
            detail: "WARP · порт 2408",
            endpointOverride: "188.114.99.1:2408"
        ),
        ServerOption(
            id: "162.159.192.1:500",
            name: "162.159.192.1",
            detail: "WARP · порт 500 (UDP)",
            endpointOverride: "162.159.192.1:500"
        ),
        ServerOption(
            id: "162.159.192.1:4500",
            name: "162.159.192.1",
            detail: "WARP · порт 4500 (UDP)",
            endpointOverride: "162.159.192.1:4500"
        ),
    ]

    static func option(id: String) -> ServerOption {
        options.first(where: { $0.id == id }) ?? options[0]
    }
}

enum KeychainAccount {
    static let warpRegistration = "warp.registration.json"
    static let customConfig = "custom.wgconfig.json"
}
