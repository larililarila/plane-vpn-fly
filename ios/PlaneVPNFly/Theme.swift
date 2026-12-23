import SwiftUI

extension Color {
    init(hex: UInt32, opacity: Double = 1.0) {
        let red = Double((hex >> 16) & 0xFF) / 255.0
        let green = Double((hex >> 8) & 0xFF) / 255.0
        let blue = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: red, green: green, blue: blue, opacity: opacity)
    }
}

/// Palette and fonts inspired by a starry night with a painted gold/orange/blue cloud.
enum Theme {
    static let nightTop = Color(hex: 0x050817)
    static let nightMid = Color(hex: 0x0C1330)
    static let nightBottom = Color(hex: 0x1A2150)

    static let gold = Color(hex: 0xF6B756)
    static let amber = Color(hex: 0xF39A3E)
    static let orange = Color(hex: 0xE8743B)
    static let blue = Color(hex: 0x5C9BF5)
    static let deepBlue = Color(hex: 0x2B4C9B)
    static let ice = Color(hex: 0xBFD7FF)

    static let textPrimary = Color(hex: 0xF8F4EA)
    static let textSecondary = Color(hex: 0xA9B2D4)
    static let textFaint = Color(hex: 0x7C86AC)

    static let card = Color(hex: 0x101838).opacity(0.74)
    static let cardStroke = Color(hex: 0x9DB2F0).opacity(0.22)
    static let success = Color(hex: 0x7EE0A6)
    static let danger = Color(hex: 0xFF7A7A)

    static let nightGradient = LinearGradient(
        colors: [nightTop, nightMid, nightBottom],
        startPoint: .top,
        endPoint: .bottom
    )

    static let warmGradient = LinearGradient(
        colors: [Color(hex: 0xFFD98A), gold, amber, orange],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )

    static let coolGradient = LinearGradient(
        colors: [Color(hex: 0x8FC1FF), blue, Color(hex: 0x3C63C9)],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )

    static func title(_ size: CGFloat) -> Font {
        .system(size: size, weight: .heavy, design: .rounded)
    }

    static func rounded(_ size: CGFloat, _ weight: Font.Weight = .semibold) -> Font {
        .system(size: size, weight: weight, design: .rounded)
    }

    static func timer(_ size: CGFloat) -> Font {
        .system(size: size, weight: .semibold, design: .monospaced)
    }
}

/// Deterministic pseudo-random generator (SplitMix64), used for stars and
/// painted cloud dabs so the artwork is stable between renders.
struct SplitMix64 {
    private var state: UInt64

    init(seed: UInt64) {
        state = seed
    }

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }

    mutating func nextDouble() -> Double {
        Double(next() >> 11) / Double(UInt64(1) << 53)
    }
}
