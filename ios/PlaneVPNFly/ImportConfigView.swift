import SwiftUI
import UIKit

struct ImportConfigView: View {
    @EnvironmentObject private var manager: TunnelManager
    @Environment(\.dismiss) private var dismiss

    @State private var text = ""
    @State private var errorMessage: String?
    @State private var parsed: WgConfig?
    @State private var showDeleteConfirm = false

    var body: some View {
        NavigationStack {
            ZStack {
                StarryBackgroundView()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 14) {
                        Text("Вставьте обычный конфиг WireGuard (.conf) с секциями [Interface] и [Peer]. Он будет проверен Rust-ядром и сохранён только в связке ключей устройства.")
                            .font(Theme.rounded(13, .medium))
                            .foregroundStyle(Theme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)

                        editor

                        HStack(spacing: 10) {
                            secondaryButton(title: "Из буфера", icon: "doc.on.clipboard") {
                                if let clipboard = UIPasteboard.general.string,
                                   !clipboard.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                    text = clipboard
                                    errorMessage = nil
                                    parsed = nil
                                } else {
                                    errorMessage = "Буфер обмена пуст."
                                }
                            }
                            secondaryButton(title: "Очистить", icon: "xmark.circle") {
                                text = ""
                                errorMessage = nil
                                parsed = nil
                            }
                        }

                        Button {
                            parseConfig()
                        } label: {
                            Label("Проверить конфиг", systemImage: "checkmark.shield.fill")
                                .font(Theme.rounded(16, .bold))
                                .foregroundStyle(Color(hex: 0x24160A))
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 15)
                                .background(Theme.warmGradient)
                                .clipShape(Capsule())
                        }
                        .buttonStyle(.plain)

                        if let errorMessage {
                            errorCard(errorMessage)
                        }

                        if let parsed {
                            summaryCard(parsed)
                        }

                        if manager.hasCustomConfig {
                            savedCustomSection
                        }

                        Text("Поддерживается только обычный WireGuard. Конфиги AmneziaWG с обфускацией (Jc, Jmin, H1…) не подойдут. Сервер из конфига должен быть доступен из вашей сети по UDP.")
                            .font(Theme.rounded(11.5, .medium))
                            .foregroundStyle(Theme.textFaint)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(20)
                }
            }
            .navigationTitle("Свой конфиг")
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
                "Удалить сохранённый конфиг?",
                isPresented: $showDeleteConfirm,
                titleVisibility: .visible
            ) {
                Button("Удалить", role: .destructive) {
                    manager.deleteCustomConfig()
                }
                Button("Отмена", role: .cancel) {}
            } message: {
                Text("Если вы используете этот конфиг для подключения, VPN переключится на бесплатный Cloudflare WARP.")
            }
        }
        .preferredColorScheme(.dark)
    }

    // MARK: - Pieces

    private var editor: some View {
        TextEditor(text: $text)
            .font(.system(size: 12.5, design: .monospaced))
            .foregroundStyle(Theme.textPrimary)
            .scrollContentBackground(.hidden)
            .autocorrectionDisabled(true)
            .textInputAutocapitalization(.never)
            .padding(10)
            .frame(minHeight: 190)
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(Color(hex: 0x080E24).opacity(0.88))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(Theme.cardStroke, lineWidth: 1)
            )
            .overlay(alignment: .topLeading) {
                if text.isEmpty {
                    Text("[Interface]\nPrivateKey = ...\nAddress = 10.0.0.2/32\nDNS = 1.1.1.1\n\n[Peer]\nPublicKey = ...\nEndpoint = host:51820\nAllowedIPs = 0.0.0.0/0, ::/0")
                        .font(.system(size: 12.5, design: .monospaced))
                        .foregroundStyle(Theme.textFaint.opacity(0.75))
                        .padding(.horizontal, 15)
                        .padding(.vertical, 18)
                        .allowsHitTesting(false)
                }
            }
    }

    private func secondaryButton(title: String, icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: icon)
                .font(Theme.rounded(13.5, .semibold))
                .foregroundStyle(Theme.textPrimary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 12)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(Theme.card.opacity(0.8))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(Theme.cardStroke, lineWidth: 1)
                )
        }
        .buttonStyle(.plain)
    }

    private func errorCard(_ message: String) -> some View {
        HStack(alignment: .top, spacing: 9) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(Theme.danger)
            Text(message)
                .font(Theme.rounded(13, .medium))
                .foregroundStyle(Color(hex: 0xFFD5D5))
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(13)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Theme.danger.opacity(0.12))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(Theme.danger.opacity(0.35), lineWidth: 1)
        )
    }

    private func summaryCard(_ config: WgConfig) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Label("Конфиг корректен", systemImage: "checkmark.seal.fill")
                .font(Theme.rounded(14.5, .bold))
                .foregroundStyle(Theme.success)
            summaryRow("Сервер", config.endpoint)
            summaryRow("Адрес", [config.addressV4, config.addressV6].compactMap { $0 }.joined(separator: " · "))
            summaryRow("DNS", config.dns.isEmpty ? "по умолчанию (1.1.1.1)" : config.dns.joined(separator: ", "))
            summaryRow("MTU", "\(config.mtu)")
            summaryRow("AllowedIPs", config.allowedIps.joined(separator: ", "))
            if config.persistentKeepalive > 0 {
                summaryRow("Keepalive", "\(config.persistentKeepalive) с")
            }
            Button {
                save(config)
            } label: {
                Label("Сохранить и выбрать", systemImage: "square.and.arrow.down.fill")
                    .font(Theme.rounded(15.5, .bold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                    .background(Theme.coolGradient)
                    .clipShape(Capsule())
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .fill(Theme.card)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(Theme.success.opacity(0.35), lineWidth: 1)
        )
    }

    private var savedCustomSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("СОХРАНЁННЫЙ КОНФИГ")
                .font(Theme.rounded(11, .bold))
                .tracking(1.5)
                .foregroundStyle(Theme.textFaint)
            if let current = manager.loadCustomConfig() {
                summaryRow("Сервер", current.endpoint)
                summaryRow("Адрес", current.addressV4 ?? current.addressV6 ?? "—")
            }
            Button {
                showDeleteConfirm = true
            } label: {
                Label("Удалить сохранённый конфиг", systemImage: "trash")
                    .font(Theme.rounded(13.5, .semibold))
                    .foregroundStyle(Theme.danger)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(Theme.danger.opacity(0.45), lineWidth: 1)
                    )
            }
            .buttonStyle(.plain)
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .fill(Theme.card.opacity(0.7))
        )
    }

    private func summaryRow(_ key: String, _ value: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text(key)
                .font(Theme.rounded(12, .semibold))
                .foregroundStyle(Theme.textSecondary)
                .frame(width: 86, alignment: .leading)
            Text(value.isEmpty ? "—" : value)
                .font(Theme.rounded(12.5, .medium))
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
    }

    // MARK: - Actions

    private func parseConfig() {
        errorMessage = nil
        parsed = nil
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = "Вставьте текст конфигурации WireGuard."
            return
        }
        switch CoreBridge.parseWgConfig(trimmed) {
        case .success(let config):
            parsed = config
        case .failure(let error):
            errorMessage = error.message
        }
    }

    private func save(_ config: WgConfig) {
        if manager.saveCustomConfig(config) {
            dismiss()
        } else {
            errorMessage = "Не удалось сохранить конфиг в связке ключей устройства."
        }
    }
}
