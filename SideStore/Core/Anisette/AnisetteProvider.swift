//
//  AnisetteProvider.swift
//  SideStore
//
//  Created by Magesh K on 8/9/26.
//  Copyright © 2026 SideStore. All rights reserved.
//

import Foundation
import SideSign

enum AnisetteProvider {
    /// Answers of Apple that mean "this machine identity is not accepted", whatever the account:
    /// -29004 and -29003 (made by a server Apple distrusts), -22410 (device ID of another identity).
    private static let refusedIdentityCodes: Set = [-29004, -29003, -22410]

    static func isIdentityRefused(_ error: Error) -> Bool {
        guard case ServerError.underlyingError(let code, _) = error else { return false }
        return self.refusedIdentityCodes.contains(code)
    }

    /// Forgets the refused identity. The next fetch makes a new one, on the next trusted server.
    static func discardIdentity() async {
        // On-device identities are refused too, and saved header overrides may hold the old device ID.
        UserDefaults.standard.useOnDeviceAnisette = false
        AnisetteConfigManager.shared.resetToDefaults()
        AnisetteConfigManager.shared.anisetteAdiBlob = nil
        AnisetteConfigManager.shared.anisetteIdentifier = nil
        SideSign.AnisetteDataManager.shared.clearCache()

        guard !UserDefaults.standard.disableAnisetteRotation else { return }
        let trusted = AppConstants.Anisette.Servers.trustedServerURLs
        let current = trusted.firstIndex(of: UserDefaults.standard.menuAnisetteURL) ?? -1
        UserDefaults.standard.menuAnisetteURL = trusted[(current + 1) % trusted.count]
    }

    /// Servers whose identities Apple accepted when tested, then the rest of the user's list.
    private static func serverURLs() async -> [String] {
        let trusted = AppConstants.Anisette.Servers.trustedServerURLs
        return trusted + (await AnisetteServersManager.shared.getActiveServerURLs()).filter { !trusted.contains($0) }
    }

    static func fetch(handler: AnisetteServerHandler? = nil) async throws -> ALTAnisetteData {
        if UserDefaults.standard.useOnDeviceAnisette {
            debugLog("[AnisetteProvider] Fetching anisette via On-Device Anisette (ODA)...")
            return try await OnDeviceAnisetteManager.shared.fetchAnisetteData()
        } else {
            debugLog("[AnisetteProvider] Fetching anisette via remote server...")
            return try await fetchRemote(handler: handler)
        }
    }

    private static func fetchRemote(handler: AnisetteServerHandler? = nil) async throws -> ALTAnisetteData {
        let servers = await self.serverURLs().compactMap { URL(string: $0) }
        guard !servers.isEmpty else {
            throw AnisetteError.noServersConfigured
        }

        let lastServer = UserDefaults.standard.menuAnisetteURL
        let startIndex = servers.firstIndex(where: { $0.absoluteString == lastServer }) ?? 0

        let provider = SideSign.AnisetteDataManager.shared
        let existingBlob = AnisetteConfigManager.shared.anisetteAdiBlob.flatMap { Data(base64Encoded: $0) }
        let identifier = await AnisetteConfigManager.shared.resolveDeviceIdentifier()
        let headers = await AnisetteConfigManager.shared.makeRequestHeaders()

        let (anisetteData, newAdiBlob) = try await provider.fetchAnisetteDataWithFailover(
            servers: UserDefaults.standard.disableAnisetteRotation ? [servers[startIndex]] : servers,
            startIndex: startIndex,
            identifier: identifier,
            existingAdiBlob: existingBlob,
            headers: headers,
            onError: { error in
                if let anisetteError = error as? SideSign.AnisetteError,
                   case .outdatedV1Server(let serverURL, _) = anisetteError {
                    if UserDefaults.standard.defaultServerURL == serverURL.absoluteString {
                        return true
                    }
                    if let handler = handler {
                        let shouldContinue = try await handler.warnOutdatedAnisetteServer()
                        if shouldContinue {
                            UserDefaults.standard.defaultServerURL = serverURL.absoluteString
                        }
                        return shouldContinue
                    }
                }
                return false
            },
            onSuccess: { successfulServer in
                UserDefaults.standard.menuAnisetteURL = successfulServer.absoluteString
                debugLog("[AnisetteProvider] Successfully fetched Anisette data from \(successfulServer.absoluteString)")
            }
        )

        if let freshBlob = newAdiBlob {
            AnisetteConfigManager.shared.anisetteAdiBlob = freshBlob.base64EncodedString()
        }

        return anisetteData
    }
}
