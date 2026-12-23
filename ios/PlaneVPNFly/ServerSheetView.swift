import SwiftUI

struct ServerSheetView: View {
    @EnvironmentObject private var manager: TunnelManager
    @Environment(\.dismiss) private var dismiss
    @State private var showResetConfirm = false

    var body: some View {
        NavigationStack {
            ZStack {
                StarryBackgroundView()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("Cloudflare WARP бесплатен и не требует аккаунта. Страну выхода выбрать нельзя: Cloudflare сам назначает ближайший узел. Если стандартный адрес не работает в вашей сети, попробуйте другой endpoint из списка.")
                            .font(Theme.rounded(13, .medium))
                            .foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.bottom, 2)

                        ForEach(ServerCatalog.options) { option in
                            Button {
                                manager.selectServer(option.id)
                                dismiss()
                            } label: {
                                serverRow(
                                    title: option.name,
                                    subtitle: option.detail,
                                    selected: manager.configMode == .warp && manager.selectedServerID == option.id
                                )
                            }
                            .buttonStyle(.plain)
                        }

                        if manager.hasCustomConfig {
                            Text("СВОЙ КОНФИГ")
                                .font(Theme.rounded(11, .bold))
                                .tracking(1.6)
                                .foregroundStyle(Theme.textFaint)
                                .padding(.top, 8)
                            Button {
                                manager.selectCustomMode()
                                dismiss()
                            } label: {
                                serverRow(
                                    title: "WireGuard-конфиг",
                                    subtitle: customConfigSubtitle,
                                    selected: manager.configMode == .custom
                                )
                            }
                            .buttonStyle(.plain)
                        }

                        Button {
                            showResetConfirm = true
                        } label: {
                            Label("Сбросить регистрацию WARP", systemImage: "arrow.clockwise")
                                .font(Theme.rounded(14, .semibold))
                                .foregroundStyle(Theme.danger)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 13)
                                .background(
                                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                                        .strokeBorder(Theme.danger.opacity(0.45), lineWidth: 1)
                                )
                        }
                        .buttonStyle(.plain)
                        .padding(.top, 10)

                        Text("Ключи WARP и импортированные конфиги хранятся только в связке ключей этого iPhone.")
                            .font(Theme.rounded(11.5, .medium))
                            .foregroundStyle(Theme.textFaint)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.top, 2)
                    }
                    .padding(20)
                }
            }
            .navigationTitle("Сервер")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button("Готово") { dismiss() }
                        .font(Theme.rounded(15, .semibold))
                        .foregroundStyle(Theme.gold)
                }
            }
            .toolbarBackground(Theme.nightMid, for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .confirmationDialog(
                "Сбросить регистрацию WARP?",
                isPresented: $showResetConfirm,
                titleVisibility: .visible
            ) {
                Button("Сбросить", role: .destructive) {
                    manager.resetWarpRegistration()
                }
                Button("Отмена", role: .cancel) {}
            } message: {
                Text("При следующем подключении будет создано новое бесплатное устройство WARP. Текущий ключ будет удалён с телефона.")
            }
        }
        .preferredColorScheme(.dark)
    }

    private var customConfigSubtitle: String {
        guard let config = manager.loadCustomConfig() else { return "Конфигурация WireGuard" }
        let address = config.addressV4 ?? config.addressV6 ?? "—"
        return "\(config.endpoint) · \(address)"
    }

    private func serverRow(title: String, subtitle: String, selected: Bool) -> some View {
        HStack(spacing: 12) {
            ZStack {
                Circle()
                    .fill(selected ? AnyShapeStyle(Theme.warmGradient) : AnyShapeStyle(Theme.blue.opacity(0.14)))
                    .frame(width: 34, height: 34)
                Image(systemName: "globe")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(selected ? Color(hex: 0x24160A) : Theme.ice)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(Theme.rounded(15, .semibold))
                    .foregroundStyle(Theme.textPrimary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                Text(subtitle)
                    .font(Theme.rounded(12, .medium))
                    .foregroundStyle(Theme.textSecondary)
                    .lineLimit(2)
            }
            Spacer(minLength: 8)
            Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(selected ? Theme.gold : Theme.textFaint.opacity(0.55))
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .fill(selected ? Color(hex: 0x1C254E).opacity(0.92) : Theme.card.opacity(0.62))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(selected ? Theme.gold.opacity(0.55) : Theme.cardStroke, lineWidth: 1)
        )
        .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}
