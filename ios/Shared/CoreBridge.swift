import Foundation

private struct RegisterEnvelope: Decodable {
    let ok: Bool
    let registration: WarpRegistration?
    let error: String?
}

private struct ParseConfigEnvelope: Decodable {
    let ok: Bool
    let config: WgConfig?
    let error: String?
}

/// Swift wrapper around the C ABI of the Rust core (`plane_vpn_core.h`).
enum CoreBridge {
    /// Version of the linked Rust core.
    static func version() -> String {
        guard let ptr = plane_vpn_core_version() else { return "unknown" }
        return String(cString: ptr)
    }

    /// Register a new free Cloudflare WARP device using the Rust core.
    /// Network I/O happens synchronously: call from a background queue.
    static func registerWarp(
        apiBase: String? = nil,
        endpointOverride: String? = nil
    ) -> Result<WarpRegistration, CoreError> {
        let raw = withOptionalCString(apiBase) { base in
            withOptionalCString(endpointOverride) { endpoint in
                plane_vpn_register_warp(base, endpoint)
            }
        }
        guard let raw else {
            return .failure(CoreError(message: "Ядро Rust не вернуло результат регистрации"))
        }
        defer { plane_vpn_free_string(raw) }
        do {
            let envelope = try JSONDecoder().decode(RegisterEnvelope.self, from: Data(bytes: raw, count: strlen(raw)))
            if envelope.ok, let registration = envelope.registration {
                return .success(registration)
            }
            return .failure(CoreError(message: envelope.error ?? "Неизвестная ошибка регистрации WARP"))
        } catch {
            return .failure(CoreError(message: "Некорректный ответ ядра Rust: \(error.localizedDescription)"))
        }
    }

    /// Parse a WireGuard (`wg-quick`) configuration with the Rust core.
    static func parseWgConfig(_ text: String) -> Result<WgConfig, CoreError> {
        let raw = text.withCString { plane_vpn_parse_wg_config($0) }
        guard let raw else {
            return .failure(CoreError(message: "Ядро Rust не вернуло результат разбора конфигурации"))
        }
        defer { plane_vpn_free_string(raw) }
        do {
            let envelope = try JSONDecoder().decode(ParseConfigEnvelope.self, from: Data(bytes: raw, count: strlen(raw)))
            if envelope.ok, let config = envelope.config {
                return .success(config)
            }
            return .failure(CoreError(message: envelope.error ?? "Не удалось разобрать конфигурацию WireGuard"))
        } catch {
            return .failure(CoreError(message: "Некорректный ответ ядра Rust: \(error.localizedDescription)"))
        }
    }

    /// Encode a `WgConfig` to the snake_case JSON expected by the Rust engine.
    static func encodeConfig(_ config: WgConfig) -> String? {
        guard let data = try? JSONEncoder().encode(config) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Decode a `WgConfig` from the JSON stored in `providerConfiguration`.
    static func decodeConfig(_ json: String) -> WgConfig? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(WgConfig.self, from: data)
    }

    private static func withOptionalCString<R>(_ value: String?, _ body: (UnsafePointer<CChar>?) -> R) -> R {
        guard let value else { return body(nil) }
        return value.withCString { pointer in body(pointer) }
    }
}
