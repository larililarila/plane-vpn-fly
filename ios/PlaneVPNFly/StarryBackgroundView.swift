import SwiftUI

/// Full-screen dark starry night with soft nebula glows.
struct StarryBackgroundView: View {
    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            ZStack {
                Theme.nightGradient
                RadialGradient(
                    colors: [Color(hex: 0x3B5BDB).opacity(0.36), .clear],
                    center: UnitPoint(x: 0.12, y: 0.16),
                    startRadius: 0,
                    endRadius: size.width * 0.78
                )
                RadialGradient(
                    colors: [Color(hex: 0x7A4BE0).opacity(0.20), .clear],
                    center: UnitPoint(x: 0.92, y: 0.52),
                    startRadius: 0,
                    endRadius: size.width * 0.68
                )
                RadialGradient(
                    colors: [Theme.orange.opacity(0.16), .clear],
                    center: UnitPoint(x: 0.5, y: 0.30),
                    startRadius: 0,
                    endRadius: size.width * 0.62
                )
                RadialGradient(
                    colors: [Color(hex: 0x21306B).opacity(0.55), .clear],
                    center: UnitPoint(x: 0.5, y: 1.05),
                    startRadius: 0,
                    endRadius: size.width * 0.9
                )
                Canvas { context, canvasSize in
                    drawStars(&context, size: canvasSize)
                }
            }
        }
        .ignoresSafeArea()
    }

    private func drawStars(_ context: inout GraphicsContext, size: CGSize) {
        var rng = SplitMix64(seed: 0x504C_414E_45)

        // Small to medium stars with varied brightness and tint.
        for _ in 0..<230 {
            let x = rng.nextDouble() * Double(size.width)
            let y = rng.nextDouble() * Double(size.height)
            let radius = 0.45 + pow(rng.nextDouble(), 2.1) * 1.85
            let brightness = 0.30 + rng.nextDouble() * 0.65
            let tintPick = rng.nextDouble()
            let tint: Color
            if tintPick < 0.70 {
                tint = .white
            } else if tintPick < 0.87 {
                tint = Theme.gold
            } else {
                tint = Theme.ice
            }
            let rect = CGRect(
                x: x - radius,
                y: y - radius,
                width: radius * 2,
                height: radius * 2
            )
            context.fill(Path(ellipseIn: rect), with: .color(tint.opacity(brightness)))
            if radius > 1.75 {
                let glowRect = rect.insetBy(dx: -radius * 2.2, dy: -radius * 2.2)
                context.fill(Path(ellipseIn: glowRect), with: .color(tint.opacity(0.10)))
            }
        }

        // A handful of four-point sparkles.
        for _ in 0..<10 {
            let x = rng.nextDouble() * Double(size.width)
            let y = rng.nextDouble() * 0.86 * Double(size.height)
            let s = 3.5 + rng.nextDouble() * 5.5
            let color: Color = rng.nextDouble() < 0.55 ? Theme.gold : .white
            var path = Path()
            path.move(to: CGPoint(x: x, y: y - s))
            path.addQuadCurve(
                to: CGPoint(x: x + s, y: y),
                control: CGPoint(x: x + s * 0.14, y: y - s * 0.14)
            )
            path.addQuadCurve(
                to: CGPoint(x: x, y: y + s),
                control: CGPoint(x: x + s * 0.14, y: y + s * 0.14)
            )
            path.addQuadCurve(
                to: CGPoint(x: x - s, y: y),
                control: CGPoint(x: x - s * 0.14, y: y + s * 0.14)
            )
            path.addQuadCurve(
                to: CGPoint(x: x, y: y - s),
                control: CGPoint(x: x - s * 0.14, y: y - s * 0.14)
            )
            context.fill(path, with: .color(color.opacity(0.60)))
            context.fill(
                Path(ellipseIn: CGRect(x: x - s * 0.35, y: y - s * 0.35, width: s * 0.7, height: s * 0.7)),
                with: .color(color.opacity(0.25))
            )
        }
    }
}

#Preview {
    StarryBackgroundView()
}
