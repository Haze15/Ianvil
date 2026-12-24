//
//  LocalDevVPN.swift
//  Ianvil
//

import UIKit
import Minimuxer

/// Apple refuses VPN extensions to apps signed with a free account. The tunnel stays in its own App Store app, and Ianvil drives it.
@MainActor
enum LocalDevVPN {
    static let connectURL = URL(string: "localdevvpn://enable?scheme=ianvil")!
    static let appStoreURL = URL(string: "https://apps.apple.com/app/localdevvpn/id6755608044")!

    static var isInstalled: Bool { UIApplication.shared.canOpenURL(connectURL) }

    /// Several apps can need the tunnel at once: they share one trip to LocalDevVPN.
    private static var attempt: Task<Void, Never>?

    /// Turns the tunnel on, or shows LocalDevVPN in the App Store. Does nothing in the background.
    static func connect() async {
        if let attempt { return await attempt.value }
        guard UIApplication.shared.applicationState == .active else { return }
        guard self.isInstalled else {
            await UIApplication.shared.open(self.appStoreURL)
            return
        }

        let attempt = Task { @MainActor in
            guard await UIApplication.shared.open(self.connectURL) else { return }
            // LocalDevVPN comes back to Ianvil after a second. The first time, iOS asks to allow the VPN.
            for _ in 0..<60 {
                try? await Task.sleep(nanoseconds: 500_000_000)
                if UIApplication.shared.applicationState == .active, Minimuxer.shared.network.isUTunAvailable { return }
            }
        }
        self.attempt = attempt
        await attempt.value
        self.attempt = nil
    }
}
