# Plane VPN Fly

Бесплатный VPN-клиент для iPhone с ядром и клиентской логикой на **Rust**, бесплатными зарубежными серверами **Cloudflare WARP** (WireGuard, без аккаунта и оплаты) и нативным интерфейсом на **SwiftUI**.

> Тёмное звёздное небо, нарисованное облако в золотых, оранжевых и синих тонах, эмблема глобуса, панель подключения с таймером и быстрыми действиями, кнопка «Подключиться / Отключиться».

[![Rust CI](https://github.com/larililarila/plane-vpn-fly/actions/workflows/ci.yml/badge.svg)](https://github.com/larililarila/plane-vpn-fly/actions/workflows/ci.yml)
[![Build iOS IPA](https://github.com/larililarila/plane-vpn-fly/actions/workflows/ios-ipa.yml/badge.svg)](https://github.com/larililarila/plane-vpn-fly/actions/workflows/ios-ipa.yml)

## Возможности

- **Бесплатный VPN без подписок**: регистрация бесплатного устройства Cloudflare WARP автоматически, без аккаунта, e-mail и оплаты.
- **Rust внутри**: регистрация WARP, парсинг WireGuard-конфигов, протокол WireGuard (чистый Rust, nordisk-boringtun 0.8.0, вендорен в `crates/boringtun`) и C-ABI для iOS.
- **Нативный Packet Tunnel** (`NEPacketTunnelProvider`): Rust-движок шифрует и расшифровывает IP-пакеты, Swift лишь передаёт их между системным `packetFlow` и ядром.
- **Свой WireGuard-конфиг**: импорт `.conf` (секции `[Interface]` / `[Peer]`) с проверкой в Rust-ядре — запасной вариант, если WARP недоступен в вашей сети.
- **Выбор сервера/endpoint**: «Авто», `engage.cloudflareclient.com:2408`, несколько адресов Cloudflare и альтернативные UDP-порты 500/4500.
- **Таймер, статистика, статус**: время защиты, принятые/отправленные байты, RTT handshake.
- **Приватность**: ключи WARP и импортированные конфиги хранятся только в связке ключей iPhone (Keychain); приложение не собирает аналитику и не ведёт логи.
- **Русский интерфейс** и понятные сообщения об ошибках.

## Установка на iPhone

Готовая сборка `.ipa` собирается в облаке GitHub Actions на macOS-раннере и прикладывается к GitHub Release:

1. Откройте [Releases](https://github.com/larililarila/plane-vpn-fly/releases) и скачайте `PlaneVPNFly-unsigned.ipa` (и `.sha256` для проверки).
2. IPA **не подписан** (ключи и сертификаты в репозитории не хранятся). Установить его на iPhone можно только после подписи вашим Apple ID / сертификатом.
3. **Важно про бесплатный Apple ID.** VPN-туннель на iOS работает только через расширение Network Extension с правом `com.apple.developer.networking.networkextension = packet-tunnel-provider`. Бесплатный Apple ID (Personal Team) это право не выдаёт — нужен платный **Apple Developer Program** (или сертификат организации/другого платного аккаунта). При подписи бесплатным Apple ID приложение установится и откроется, но при подключении iOS не даст создать VPN-профиль.
4. **Самый надёжный способ установки (Xcode, нужен Mac и платный аккаунт):** соберите проект из исходников (см. ниже), в Xcode выберите свою команду (Team) в настройках таргетов `PlaneVPNFly` и `PacketTunnel`, при необходимости замените bundle id `com.planevpnfly.app` / `com.planevpnfly.app.tunnel` на свои уникальные и запустите на подключённом iPhone. Xcode сам создаст App ID с правом Network Extension и профили подписи для приложения и расширения.
5. **Если есть только IPA (Sideloadly / AltStore / Apple Configurator):** подпишите IPA платным Apple ID, у которого включено право Network Extension. Для Sideloadly убедитесь, что подписывается и вложенное расширение `PlugIns/PacketTunnel.appex`, а обоим bundle id назначено это право; при ошибке подписи расширения надёжнее способ 4.
6. Автоматически подписать IPA под ваш аккаунт в облаке нельзя без ваших секретов, поэтому Release содержит именно неподписанную сборку.

## Архитектура

```
┌──────────────────────── iPhone ────────────────────────┐
│  Приложение PlaneVPNFly (SwiftUI)                      │
│   • интерфейс, таймер, список серверов, импорт .conf   │
│   • Keychain: регистрация WARP, свой конфиг            │
│   • NETunnelProviderManager                            │
│                │ providerConfiguration["wgConfig"]     │
│                ▼                                       │
│  Расширение PacketTunnel (NEPacketTunnelProvider)      │
│   • packetFlow.readPackets ──► plane_vpn_tunnel_send   │
│   • callback ◄── plane_vpn_tunnel_start                │
│   • plane_vpn_tunnel_status ◄─ handleAppMessage        │
│                │ C ABI (ios/include/plane_vpn_core.h)  │
│                ▼                                       │
│  Rust-ядро plane-vpn-core (статическая библиотека)     │
│   • warp.rs    — HTTPS-регистрация Cloudflare WARP     │
│   • config.rs  — разбор wg-quick .conf, ключи X25519   │
│   • tunnel.rs  — WireGuard-туннель на nordisk-boringtun│
│   • ffi.rs     — C-ABI для Swift                        │
└───────────────────────────┬────────────────────────────┘
                            │ UDP 2408 (WireGuard)
                            ▼
              Cloudflare WARP (бесплатный, за рубежом)
```

- **Rust-ядро** (`crates/plane-vpn-core`): компилируется в `staticlib` под `aarch64-apple-ios` и `aarch64-apple-ios-sim`. TLS для регистрации WARP — `ureq` + `native-tls` (на iOS это системный Security.framework, без OpenSSL и cmake).
- **CLI** (`crates/plane-vpn-cli`, бинарник `plane-vpn`): те же функции для проверки на компьютере и сквозного теста в CI.
- **iOS-проект** (`ios/`): генерируется из `ios/project.yml` через XcodeGen; два таргета — приложение `PlaneVPNFly` и расширение `PacketTunnel`.

### Структура репозитория

```
Cargo.toml                     workspace: boringtun, plane-vpn-core, plane-vpn-cli
crates/
  boringtun/                   вендоренный nordisk-boringtun 0.8.0 (BSD-3-Clause)
  plane-vpn-core/              Rust-ядро: warp, config, tunnel, ffi
  plane-vpn-cli/               CLI plane-vpn (register/profile/parse/tunnel-test)
ios/
  project.yml                  спецификация XcodeGen
  include/plane_vpn_core.h     C-ABI ядра
  scripts/build-rust-ios.sh    сборка Rust-библиотек под iOS
  Shared/                      общие Swift-модели, CoreBridge, KeychainStore
  PlaneVPNFly/                 приложение SwiftUI + Assets.xcassets
  PacketTunnel/                PacketTunnelProvider + Info.plist + entitlements
tools/make-app-icon.ps1        генератор иконки 1024×1024 (без внешних сервисов)
.github/workflows/
  ci.yml                       тесты Rust + живой тест WARP через CLI
  ios-ipa.yml                  сборка неподписанного IPA в macOS-раннере + Release
```

## Rust-ядро и CLI

```bash
# юнит-тесты (включая двойной handshake с настоящим BoringTun-пиром)
cargo test --workspace

# зарегистрировать бесплатное устройство WARP и сохранить конфигурацию
cargo run --release -p plane-vpn-cli -- register --out warp.json

# получить обычный wg-quick профиль (содержит приватный ключ!)
cargo run --release -p plane-vpn-cli -- profile --in warp.json --out wg.conf

# разобрать свой WireGuard-конфиг в JSON
cargo run --release -p plane-vpn-cli -- parse --file my.conf

# сквозной тест: поднять туннель через Rust-ядро и получить DNS-ответ через WARP
cargo run --release -p plane-vpn-cli -- tunnel-test --in warp.json --timeout 25
```

`tunnel-test` — это реальная проверка data plane: Rust-движок устанавливает WireGuard-handshake с Cloudflare, отправляет DNS-запрос в зашифрованном виде и ждёт расшифрованный ответ. Именно она выполняется в CI-джобе `live-warp` на `ubuntu-latest` (там `api.cloudflareclient.com` и UDP 2408 доступны).

## Сборка приложения из исходников

Нужен Mac с Xcode 16+ и Rust ([rustup](https://rustup.rs)):

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
bash ios/scripts/build-rust-ios.sh          # соберёт libplane_vpn_core.a в ios/RustLibs/
brew install xcodegen
cd ios && xcodegen generate && open PlaneVPNFly.xcodeproj
```

В Xcode выберите свою команду (Team), при необходимости замените bundle id `com.planevpnfly.app` / `com.planevpnfly.app.tunnel` и запустите на устройстве. Для запуска VPN на реальном iPhone профиль разработки должен включать право Network Extension (платный Apple Developer Program).

Неподписанный IPA без Mac собирается в GitHub Actions: запустите workflow **Build iOS IPA** вручную или отправьте тег вида `v0.1.0` — IPA появится в артефактах и в Release.

```bash
gh workflow run ios-ipa.yml
# или
git tag v0.1.0 && git push origin v0.1.0
```

## Ограничения (честно)

- **Нет выбора страны выхода.** Бесплатный Cloudflare WARP не даёт выбирать страну: Cloudflare сам назначает ближайший/доступный узел. Список серверов в приложении меняет только endpoint (адрес и порт), что помогает обойти блокировку конкретного адреса или порта, но не выбирает страну.
- **WARP может блокироваться провайдером.** API (`api.cloudflareclient.com`) и UDP-порт 2408 доступны не во всех сетях (например, у некоторых российских провайдеров они заблокированы). Тогда приложение покажет понятную ошибку; варианты — другой endpoint из списка или импорт собственного WireGuard-конфига с доступным вам сервером. Ядро поддерживает только обычный WireGuard; AmneziaWG с обфускацией не поддерживается.
- **Требуется платный Apple Developer Program** для работы VPN-туннеля на iPhone (см. выше). Бесплатный Apple ID подойдёт только для установки и просмотра интерфейса.
- **Нет автозапуска при загрузке и Always-On**, нет раздельного туннелирования (весь трафик идёт в туннель; IPv4 и IPv6).
- **Тестовый сквозной тест в CI** зависит от доступности WARP из сети GitHub Actions; если GitHub изменит сетевую политику, джоба `live-warp` может упасть независимо от кода.
- **Иконка приложения** сгенерирована локальным скриптом `tools/make-app-icon.ps1` (System.Drawing) без внешних сервисов.

## Приватность и безопасность

- Приватный ключ WireGuard генерируется на устройстве (X25519, `getrandom`) и не покидает его.
- Регистрация WARP и импортированные конфиги хранятся в Keychain с доступом `AfterFirstUnlockThisDeviceOnly`.
- Приложение не содержит аналитики, трекеров и не отправляет телеметрию. Наружу идут только запросы к API WARP (при регистрации) и зашифрованный WireGuard-трафик к выбранному endpoint.
- В репозиторий не коммитятся `warp.json`, `wg.conf`, ключи и подписи; в CI живые ключи создаются во временной папке раннера и удаляются.

## Лицензии

- Код Plane VPN Fly — [MIT](LICENSE).
- `crates/boringtun` — вендоренная библиотека `nordisk-boringtun` 0.8.0 (форк Cloudflare BoringTun), лицензия [BSD-3-Clause](crates/boringtun/LICENSE.md).

## Дисклеймер

Проект учебный/экспериментальный: «как есть», без гарантий. Cloudflare WARP — сторонний сервис со своими правилами использования; авторы проекта не связаны с Cloudflare, Inc. Используйте на свой риск и соблюдайте законодательство вашей страны.
