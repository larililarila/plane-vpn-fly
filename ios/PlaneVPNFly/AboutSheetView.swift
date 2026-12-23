import SwiftUI

struct AboutSheetView: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ZStack {
                StarryBackgroundView()
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 16) {
                        VStack(spacing: 10) {
                            GlobeEmblemView(size: 84)
                            Text("Plane VPN Fly")
                                .font(Theme.title(26))
                                .foregroundStyle(Theme.warmGradient)
                            Text("Версия \(appVersion) · ядро \(CoreBridge.version())")
                                .font(Theme.rounded(12, .medium))
                                .foregroundStyle(Theme.textSecondary)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.top, 4)

                        infoCard(title: "Как это работает", icon: "gearshape.2.fill") {
                            Text("Бесплатный сервер — Cloudflare WARP. При первом подключении приложение создаёт на устройстве ключи WireGuard и регистрирует бесплатное устройство WARP без аккаунта и оплаты. Туннель и шифрование реализованы на Rust (BoringTun) прямо в приложении, а ключи хранятся только в связке ключей iPhone. Можно также импортировать собственный конфиг WireGuard.")
                        }

                        infoCard(title: "Честно об ограничениях", icon: "exclamationmark.shield.fill") {
                            VStack(alignment: .leading, spacing: 8) {
                                bullet("Cloudflare WARP бесплатен, но не позволяет выбрать страну выхода: узел назначает Cloudflare.")
                                bullet("В некоторых сетях WARP блокируется провайдером (по адресу или UDP). Тогда попробуйте другой сервер в списке или свой WireGuard-конфиг.")
                                bullet("Готовый .ipa не подписан. Для установки подпишите его своим Apple ID (Sideloadly, AltStore, Xcode).")
                                bullet("Для работы VPN-туннеля (Network Extension) нужен профиль разработчика с этим правом. Бесплатный Apple ID его не даёт — требуется платный Apple Developer Program.")
                                bullet("Приложение не собирает аналитику, не ведёт логи и не отправляет данные третьим лицам.")
                            }
                        }

                        infoCard(title: "Исходный код", icon: "chevron.left.forwardslash.chevron.right") {
                            VStack(alignment: .leading, spacing: 6) {
                                Link(destination: URL(string: "https://github.com/larililarila/plane-vpn-fly")!) {
                                    Label("github.com/larililarila/plane-vpn-fly", systemImage: "link")
                                        .font(Theme.rounded(13.5, .semibold))
                                        .foregroundStyle(Theme.blue)
                                }
                                Text("Rust-ядро, CLI и iOS-приложение с открытым исходным кодом.")
                                    .font(Theme.rounded(12, .medium))
                                    .foregroundStyle(Theme.textSecondary)
                            }
                        }
                    }
                    .padding(20)
                }
            }
            .navigationTitle("О приложении")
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
        }
        .preferredColorScheme(.dark)
    }

    private var appVersion: String {
        (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.1.0"
    }

    private func infoCard<Content: View>(
        title: String,
        icon: String,
        @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: icon)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Theme.gold)
                Text(title)
                    .font(Theme.rounded(15.5, .bold))
                    .foregroundStyle(Theme.textPrimary)
            }
            content()
                .font(Theme.rounded(13, .medium))
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .fill(Theme.card.opacity(0.82))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(Theme.cardStroke, lineWidth: 1)
        )
    }

    private func bullet(_ text: String) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Text("•")
                .font(Theme.rounded(13, .bold))
                .foregroundStyle(Theme.gold)
            Text(text)
                .font(Theme.rounded(13, .medium))
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}
