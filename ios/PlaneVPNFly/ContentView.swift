import SwiftUI

struct ContentView: View {
    @EnvironmentObject private var manager: TunnelManager
    @State private var showServers = false
    @State private var showImport = false
    @State private var showAbout = false

    var body: some View {
        ZStack {
            StarryBackgroundView()
            GeometryReader { geo in
                ScrollView(showsIndicators: false) {
                    VStack(spacing: 0) {
                        header
                        illustration
                            .padding(.top, 2)
                        connectPanel
                            .padding(.top, 10)
                        Spacer(minLength: 20)
                        connectButton
                            .padding(.top, 18)
                        footer
                    }
                    .padding(.horizontal, 22)
                    .padding(.top, 10)
                    .padding(.bottom, 18)
                    .frame(maxWidth: 520)
                    .frame(minHeight: geo.size.height - 28)
                    .frame(maxWidth: .infinity)
                }
            }
        }
        .preferredColorScheme(.dark)
        .sheet(isPresented: $showServers) {
            ServerSheetView().environmentObject(manager)
        }
        .sheet(isPresented: $showImport) {
            ImportConfigView().environmentObject(manager)
        }
        .sheet(isPresented: $showAbout) {
            AboutSheetView().environmentObject(manager)
        }
        .alert("Ошибка", isPresented: errorAlertBinding) {
            Button("Понятно", role: .cancel) { manager.dismissError() }
        } message: {
            Text(manager.lastError ?? "")
        }
    }

    // MARK: - Header

    private var header: some View {
        VStack(spacing: 5) {
            Text("Plane VPN Fly")
                .font(Theme.title(35))
                .foregroundStyle(
                    LinearGradient(
                        colors: [Color(hex: 0xFFF4DA), Theme.gold, Color(hex: 0xF6C172)],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
                .shadow(color: Theme.gold.opacity(0.35), radius: 16, x: 0, y: 4)
            Text("Бесплатный VPN для iPhone · WireGuard · без подписок")
                .font(Theme.rounded(12.5, .medium))
                .foregroundStyle(Theme.textSecondary)
                .multilineTextAlignment(.center)
        }
        .padding(.top, 4)
    }

    // MARK: - Illustration

    private var illustration: some View {
        ZStack {
            CloudIllustrationView()
            GlobeEmblemView(size: 74)
                .offset(y: 64)
        }
        .frame(height: 236)
    }

    // MARK: - Connect panel

    private var connectPanel: some View {
        VStack(spacing: 15) {
            HStack(alignment: .center, spacing: 10) {
                Circle()
                    .fill(dotColor)
                    .frame(width: 9, height: 9)
                    .shadow(color: dotColor.opacity(0.9), radius: 6)
                VStack(alignment: .leading, spacing: 2) {
                    Text(manager.statusTitle)
                        .font(Theme.rounded(16.5, .semibold))
                        .foregroundStyle(Theme.textPrimary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                    Text(manager.statusSubtitle)
                        .font(Theme.rounded(12.5, .medium))
                        .foregroundStyle(Theme.textSecondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.72)
                }
                Spacer(minLength: 6)
                stateBadge
            }

            timerView

            if let status = manager.statusDetails, manager.isConnected {
                liveStats(status)
            }

            Divider().overlay(Theme.cardStroke)

            HStack(spacing: 4) {
                quickAction(icon: "globe.europe.africa.fill", title: "Сервер", value: serverShortValue) {
                    showServers = true
                }
                quickAction(icon: "doc.badge.plus", title: "Конфиг", value: configShortValue) {
                    showImport = true
                }
                quickAction(icon: "info.circle", title: "О приложении", value: "v\(appVersion)") {
                    showAbout = true
                }
            }
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 18)
        .background { panelBackground }
    }

    private var panelBackground: some View {
        RoundedRectangle(cornerRadius: 26, style: .continuous)
            .fill(Theme.card)
            .overlay(
                RoundedRectangle(cornerRadius: 26, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: [Color.white.opacity(0.07), Color.clear],
                            startPoint: .top,
                            endPoint: .center
                        )
                    )
            )
            .overlay(
                RoundedRectangle(cornerRadius: 26, style: .continuous)
                    .strokeBorder(Theme.cardStroke, lineWidth: 1)
            )
            .shadow(color: Color.black.opacity(0.35), radius: 24, x: 0, y: 12)
    }

    private var dotColor: Color {
        switch manager.phase {
        case .connected: return Theme.success
        case .connecting, .registering: return Theme.gold
        case .disconnecting: return Theme.amber
        case .idle: return Theme.textFaint
        }
    }

    private var stateBadge: some View {
        Text(badgeText)
            .font(Theme.rounded(10.5, .bold))
            .tracking(1.1)
            .foregroundStyle(badgeColor)
            .padding(.horizontal, 9)
            .padding(.vertical, 5)
            .background(Capsule().fill(badgeColor.opacity(0.14)))
            .overlay(Capsule().strokeBorder(badgeColor.opacity(0.35), lineWidth: 1))
    }

    private var badgeText: String {
        switch manager.phase {
        case .connected: return "ЗАЩИЩЕНО"
        case .connecting, .registering: return "ПОДКЛЮЧЕНИЕ"
        case .disconnecting: return "ОТКЛЮЧЕНИЕ"
        case .idle: return "НЕ АКТИВНО"
        }
    }

    private var badgeColor: Color {
        switch manager.phase {
        case .connected: return Theme.success
        case .connecting, .registering: return Theme.gold
        case .disconnecting: return Theme.amber
        case .idle: return Theme.textSecondary
        }
    }

    private var timerView: some View {
        TimelineView(.periodic(from: .now, by: 1)) { timeline in
            VStack(spacing: 4) {
                Text(formattedTime(elapsedSeconds(at: timeline.date)))
                    .font(Theme.timer(40))
                    .monospacedDigit()
                    .foregroundStyle(
                        manager.isConnected
                            ? AnyShapeStyle(Theme.warmGradient)
                            : AnyShapeStyle(Theme.textPrimary.opacity(0.72))
                    )
                Text(manager.isConnected ? "ВРЕМЯ ЗАЩИТЫ" : "ТАЙМЕР ПОДКЛЮЧЕНИЯ")
                    .font(Theme.rounded(10.5, .bold))
                    .tracking(1.9)
                    .foregroundStyle(Theme.textFaint)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 4)
        }
    }

    private func liveStats(_ status: TunnelStatus) -> some View {
        HStack(spacing: 8) {
            statPill(icon: "arrow.up", text: bytesText(status.txBytes))
            statPill(icon: "arrow.down", text: bytesText(status.rxBytes))
            if let rtt = status.rttMs {
                statPill(icon: "bolt.horizontal.fill", text: "\(rtt) мс")
            }
        }
    }

    private func statPill(icon: String, text: String) -> some View {
        HStack(spacing: 5) {
            Image(systemName: icon)
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(Theme.gold)
            Text(text)
                .font(Theme.rounded(11.5, .semibold))
                .foregroundStyle(Theme.textSecondary)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity)
        .background(Capsule().fill(Color.white.opacity(0.05)))
        .overlay(Capsule().strokeBorder(Theme.cardStroke, lineWidth: 1))
    }

    private func quickAction(
        icon: String,
        title: String,
        value: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            VStack(spacing: 6) {
                ZStack {
                    Circle()
                        .fill(Theme.blue.opacity(0.14))
                        .frame(width: 42, height: 42)
                    Circle()
                        .strokeBorder(Theme.blue.opacity(0.32), lineWidth: 1)
                        .frame(width: 42, height: 42)
                    Image(systemName: icon)
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(
                            LinearGradient(
                                colors: [Theme.ice, Theme.blue],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        )
                }
                Text(title)
                    .font(Theme.rounded(11.5, .semibold))
                    .foregroundStyle(Theme.textPrimary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                Text(value)
                    .font(Theme.rounded(10, .medium))
                    .foregroundStyle(Theme.textSecondary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 4)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    // MARK: - Bottom button and footer

    private var connectButton: some View {
        Button(action: handleButtonTap) {
            HStack(spacing: 10) {
                if manager.phase == .registering || manager.phase == .disconnecting {
                    ProgressView()
                        .progressViewStyle(.circular)
                        .tint(buttonForeground)
                } else {
                    Image(systemName: buttonIcon)
                        .font(.system(size: 16, weight: .bold))
                }
                Text(manager.buttonTitle)
                    .font(Theme.rounded(19, .bold))
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
            }
            .foregroundStyle(buttonForeground)
            .frame(maxWidth: .infinity)
            .frame(height: 62)
            .background { buttonBackground }
            .clipShape(Capsule())
            .overlay(Capsule().strokeBorder(Color.white.opacity(0.28), lineWidth: 1))
            .shadow(color: buttonGlow, radius: 22, x: 0, y: 10)
            .opacity(manager.phase.isBusy && manager.phase != .connecting ? 0.85 : 1)
        }
        .buttonStyle(.plain)
        .disabled(manager.phase == .registering || manager.phase == .disconnecting)
        .animation(.easeInOut(duration: 0.25), value: manager.phase)
    }

    private var buttonForeground: Color {
        manager.isConnected || manager.phase == .connecting || manager.phase == .disconnecting
            ? .white
            : Color(hex: 0x24160A)
    }

    private var buttonIcon: String {
        switch manager.phase {
        case .connected: return "stop.fill"
        case .connecting: return "xmark"
        default: return "power"
        }
    }

    @ViewBuilder
    private var buttonBackground: some View {
        if manager.isConnected {
            LinearGradient(
                colors: [Color(hex: 0x6FAEFF), Color(hex: 0x3C6FE0), Color(hex: 0x2B4C9B)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
        } else if manager.phase == .connecting || manager.phase == .disconnecting {
            LinearGradient(
                colors: [Color(hex: 0x5C86D8), Color(hex: 0x34509F)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
        } else {
            Theme.warmGradient
        }
    }

    private var buttonGlow: Color {
        if manager.isConnected || manager.phase == .connecting || manager.phase == .disconnecting {
            return Theme.blue.opacity(0.45)
        }
        return Theme.gold.opacity(0.42)
    }

    private var footer: some View {
        Text("Трафик шифруется WireGuard прямо на устройстве · Без аккаунтов и логов")
            .font(Theme.rounded(11.5, .medium))
            .foregroundStyle(Theme.textFaint)
            .multilineTextAlignment(.center)
            .padding(.top, 14)
    }

    // MARK: - Derived values

    private var appVersion: String {
        (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.0"
    }

    private var serverShortValue: String {
        if manager.configMode == .custom { return "Свой конфиг" }
        let option = ServerCatalog.option(id: manager.selectedServerID)
        if option.id == ServerCatalog.autoID { return "WARP · Авто" }
        if option.id == "engage" { return "WARP · engage" }
        if let endpoint = option.endpointOverride { return endpoint }
        return option.name
    }

    private var configShortValue: String {
        manager.configMode == .custom ? "Свой" : "WARP"
    }

    private var errorAlertBinding: Binding<Bool> {
        Binding(
            get: { manager.lastError != nil },
            set: { newValue in
                if !newValue { manager.dismissError() }
            }
        )
    }

    private func elapsedSeconds(at date: Date) -> Int {
        guard manager.isConnected, let start = manager.connectedDate else { return 0 }
        return max(0, Int(date.timeIntervalSince(start)))
    }

    private func formattedTime(_ seconds: Int) -> String {
        let value = max(0, seconds)
        return String(format: "%02d:%02d:%02d", value / 3600, (value % 3600) / 60, value % 60)
    }

    private func bytesText(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }

    private func handleButtonTap() {
        switch manager.phase {
        case .idle:
            manager.connect()
        case .connected, .connecting:
            manager.disconnect()
        case .registering, .disconnecting:
            break
        }
    }
}

#Preview {
    ContentView()
        .environmentObject(TunnelManager())
}
