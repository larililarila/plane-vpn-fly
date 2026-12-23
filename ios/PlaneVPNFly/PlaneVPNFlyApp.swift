import SwiftUI

@main
struct PlaneVPNFlyApp: App {
    @StateObject private var manager = TunnelManager()

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(manager)
                .tint(Theme.gold)
        }
    }
}
