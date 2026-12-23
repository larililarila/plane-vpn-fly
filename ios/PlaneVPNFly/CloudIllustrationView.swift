import SwiftUI

/// A painted cloud in gold, orange and blue gradients over the starry night,
/// with a small paper plane flying out of it.
struct CloudIllustrationView: View {
    var body: some View {
        GeometryReader { geo in
            let size = geo.size
            ZStack {
                RadialGradient(
                    colors: [
                        Theme.gold.opacity(0.34),
                        Theme.orange.opacity(0.16),
                        Theme.blue.opacity(0.10),
                        .clear,
                    ],
                    center: UnitPoint(x: 0.5, y: 0.52),
                    startRadius: 4,
                    endRadius: size.width * 0.60
                )
                .blur(radius: 10)

                Canvas { context, canvasSize in
                    drawCloud(&context, size: canvasSize)
                }

                Image(systemName: "paperplane.fill")
                    .font(.system(size: size.width * 0.125, weight: .bold))
                    .foregroundStyle(
                        LinearGradient(
                            colors: [.white, Theme.gold.opacity(0.95)],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                    .rotationEffect(.degrees(-14))
                    .shadow(color: Theme.gold.opacity(0.65), radius: 12, x: 0, y: 3)
                    .position(x: size.width * 0.83, y: size.height * 0.24)
            }
        }
        .drawingGroup()
    }

    private typealias Puff = (x: Double, y: Double, rx: Double, ry: Double)

    private func drawCloud(_ context: inout GraphicsContext, size: CGSize) {
        let w = size.width
        let h = size.height

        let puffs: [Puff] = [
            (0.50, 0.29, 0.115, 0.085),
            (0.61, 0.355, 0.100, 0.085),
            (0.71, 0.445, 0.095, 0.080),
            (0.40, 0.365, 0.105, 0.085),
            (0.29, 0.45, 0.095, 0.080),
            (0.22, 0.545, 0.080, 0.065),
            (0.79, 0.545, 0.075, 0.060),
            (0.50, 0.43, 0.19, 0.13),
            (0.36, 0.52, 0.17, 0.115),
            (0.64, 0.52, 0.17, 0.115),
            (0.50, 0.565, 0.29, 0.10),
        ]

        // 1. Blue-violet shadow layer slightly shifted down and right.
        var shadow = context
        shadow.addFilter(.blur(radius: w * 0.022))
        for puff in puffs {
            shadow.fill(
                Path(ellipseIn: rect(puff, dx: 0.014, dy: 0.032, scale: 1.01, w: w, h: h)),
                with: .color(Theme.deepBlue.opacity(0.88))
            )
        }
        shadow.fill(
            Path(ellipseIn: rect((0.5, 0.62, 0.33, 0.055), w: w, h: h)),
            with: .color(Color(hex: 0x3D2E8C).opacity(0.55))
        )

        // 2. Outer watercolor halo.
        var halo = context
        halo.addFilter(.blur(radius: w * 0.035))
        for puff in puffs {
            halo.fill(
                Path(ellipseIn: rect(puff, scale: 1.08, w: w, h: h)),
                with: .color(Theme.gold.opacity(0.30))
            )
        }

        // 3. Main cloud body: every puff gets a warm-to-cool painted gradient.
        var body = context
        body.addFilter(.blur(radius: w * 0.009))
        for puff in puffs {
            let r = rect(puff, w: w, h: h)
            let gradient = Gradient(colors: [
                Color(hex: 0xFFF0C8),
                Theme.gold,
                Theme.amber,
                Theme.orange,
                Theme.blue,
                Color(hex: 0x3B5FC4),
            ])
            body.fill(
                Path(ellipseIn: r),
                with: .linearGradient(
                    gradient,
                    startPoint: CGPoint(x: r.minX + r.width * 0.22, y: r.minY),
                    endPoint: CGPoint(x: r.maxX, y: r.maxY)
                )
            )
        }

        // 4. Cream-gold highlights on the upper-left of the bigger puffs.
        var highlight = context
        highlight.addFilter(.blur(radius: w * 0.014))
        for puff in puffs where puff.rx >= 0.09 {
            let r = rect(puff, dx: -puff.rx * 0.22, dy: -puff.ry * 0.30, scale: 0.58, w: w, h: h)
            highlight.fill(Path(ellipseIn: r), with: .color(Color(hex: 0xFFEBC2).opacity(0.66)))
        }

        // 5. Blue/indigo shadows on the lower-right.
        var cool = context
        cool.addFilter(.blur(radius: w * 0.016))
        for puff in puffs where puff.rx >= 0.085 {
            let r = rect(puff, dx: puff.rx * 0.30, dy: puff.ry * 0.36, scale: 0.62, w: w, h: h)
            cool.fill(Path(ellipseIn: r), with: .color(Theme.blue.opacity(0.50)))
        }
        cool.fill(
            Path(ellipseIn: rect((0.50, 0.60, 0.30, 0.055), w: w, h: h)),
            with: .color(Color(hex: 0x2D50B8).opacity(0.62))
        )

        // 6. Painterly dabs along the cloud contour: loose brush strokes in
        // gold, orange, sky blue and violet that make the cloud read as painted.
        var rng = SplitMix64(seed: 0xC10D_0F_504C)
        let palette: [Color] = [
            Theme.gold.opacity(0.55),
            Theme.amber.opacity(0.50),
            Theme.orange.opacity(0.45),
            Theme.blue.opacity(0.50),
            Theme.ice.opacity(0.45),
            Color(hex: 0x7B5CD6).opacity(0.38),
            Color(hex: 0xFFF0C8).opacity(0.55),
        ]
        var dabs = context
        dabs.addFilter(.blur(radius: w * 0.004))
        for _ in 0..<74 {
            let angle = rng.nextDouble() * Double.pi * 2
            let dist = 0.55 + rng.nextDouble() * 0.55
            let cx = 0.5 + cos(angle) * 0.30 * dist * 1.05
            let cy = 0.50 + sin(angle) * 0.21 * dist * 0.95
            let rw = 0.018 + rng.nextDouble() * 0.036
            let rh = 0.010 + rng.nextDouble() * 0.022
            let color = palette[Int(rng.nextDouble() * Double(palette.count)) % palette.count]
            let r = CGRect(x: (cx - rw) * w, y: (cy - rh) * h, width: rw * 2 * w, height: rh * 2 * h)
            dabs.fill(Path(ellipseIn: r), with: .color(color))
        }

        // 7. A few splatter dots around the cloud edges.
        for _ in 0..<22 {
            let angle = rng.nextDouble() * Double.pi * 2
            let dist = 0.36 + rng.nextDouble() * 0.16
            let cx = 0.5 + cos(angle) * dist
            let cy = 0.52 + sin(angle) * dist * 0.72
            let radius = (0.9 + rng.nextDouble() * 2.0) * w / 300.0
            let color = rng.nextDouble() < 0.5 ? Theme.gold : Theme.ice
            let r = CGRect(x: cx * w - radius, y: cy * h - radius, width: radius * 2, height: radius * 2)
            context.fill(Path(ellipseIn: r), with: .color(color.opacity(0.55)))
        }

        // 8. Thin warm rim light along the top-left contour.
        var rim = context
        rim.addFilter(.blur(radius: w * 0.005))
        for puff in [(0.50, 0.29, 0.115, 0.085), (0.40, 0.365, 0.105, 0.085), (0.61, 0.355, 0.100, 0.085), (0.29, 0.45, 0.095, 0.080)] as [Puff] {
            let r = rect(puff, dy: -puff.ry * 0.24, scale: 0.74, w: w, h: h)
            rim.stroke(
                Path(ellipseIn: r),
                with: .color(Color(hex: 0xFFF3D6).opacity(0.42)),
                lineWidth: max(1.2, w * 0.008)
            )
        }
    }

    private func rect(
        _ puff: Puff,
        dx: Double = 0,
        dy: Double = 0,
        scale: Double = 1,
        w: CGFloat,
        h: CGFloat
    ) -> CGRect {
        let cx = puff.x + dx
        let cy = puff.y + dy
        let rx = puff.rx * scale
        let ry = puff.ry * scale
        return CGRect(
            x: (cx - rx) * w,
            y: (cy - ry) * h,
            width: rx * 2 * w,
            height: ry * 2 * h
        )
    }
}

/// Round globe badge with painted continents and a golden ring.
struct GlobeEmblemView: View {
    var size: CGFloat = 72

    var body: some View {
        ZStack {
            Circle()
                .fill(
                    RadialGradient(
                        colors: [
                            Color(hex: 0x8FCBFF),
                            Color(hex: 0x3B7BE8),
                            Color(hex: 0x163A8F),
                        ],
                        center: UnitPoint(x: 0.3, y: 0.24),
                        startRadius: 1,
                        endRadius: size * 0.66
                    )
                )

            Canvas { context, canvasSize in
                let c = CGPoint(x: canvasSize.width / 2, y: canvasSize.height / 2)
                let r = min(canvasSize.width, canvasSize.height) / 2
                let rect = CGRect(origin: .zero, size: canvasSize)

                context.clip(to: Path(ellipseIn: rect))

                // Warm "continents".
                var rng = SplitMix64(seed: 0x610B_E501)
                for _ in 0..<11 {
                    let px = canvasSize.width * (0.20 + rng.nextDouble() * 0.60)
                    let py = canvasSize.height * (0.22 + rng.nextDouble() * 0.56)
                    let rw = canvasSize.width * (0.06 + rng.nextDouble() * 0.11)
                    let rh = canvasSize.height * (0.04 + rng.nextDouble() * 0.08)
                    let blob = CGRect(x: px - rw, y: py - rh, width: rw * 2, height: rh * 2)
                    context.fill(
                        Path(ellipseIn: blob),
                        with: .color(rng.nextDouble() < 0.6 ? Theme.gold.opacity(0.46) : Theme.orange.opacity(0.36))
                    )
                }

                // Grid: parallels and meridians.
                var grid = Path()
                for factor in [-0.55, 0.0, 0.55] {
                    let y = c.y + r * factor
                    let half = sqrt(max(0, r * r - (r * factor) * (r * factor)))
                    grid.move(to: CGPoint(x: c.x - half, y: y))
                    grid.addLine(to: CGPoint(x: c.x + half, y: y))
                }
                for factor in [0.38, 0.72] {
                    let rx = r * factor
                    grid.addEllipse(in: CGRect(x: c.x - rx, y: c.y - r, width: rx * 2, height: r * 2))
                }
                grid.move(to: CGPoint(x: c.x, y: c.y - r))
                grid.addLine(to: CGPoint(x: c.x, y: c.y + r))
                context.stroke(
                    grid,
                    with: .color(.white.opacity(0.30)),
                    lineWidth: max(1, size * 0.016)
                )

                // Terminator shading for volume.
                context.fill(
                    Path(ellipseIn: rect),
                    with: .linearGradient(
                        Gradient(colors: [.clear, Color.black.opacity(0.38)]),
                        startPoint: CGPoint(x: c.x - r * 0.25, y: c.y - r * 0.25),
                        endPoint: CGPoint(x: c.x + r, y: c.y + r)
                    )
                )
            }
            .clipShape(Circle())

            Circle()
                .strokeBorder(
                    LinearGradient(
                        colors: [Color(hex: 0xFFEBC2), Theme.gold, Theme.orange],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    ),
                    lineWidth: size * 0.075
                )
            Circle()
                .strokeBorder(Color.white.opacity(0.14), lineWidth: 1)
                .padding(size * 0.03)
        }
        .frame(width: size, height: size)
        .shadow(color: Theme.gold.opacity(0.45), radius: size * 0.22, x: 0, y: size * 0.10)
    }
}

#Preview {
    ZStack {
        StarryBackgroundView()
        CloudIllustrationView()
            .frame(width: 340, height: 240)
    }
}
