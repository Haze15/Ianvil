//
//  EnableJITOperation.swift
//  SideStore
//
//  Created by Magesh K on 23/8/26.
//  Copyright © 2026 SideStore. All rights reserved.
//

@preconcurrency import UIKit
import Combine
import UniformTypeIdentifiers
import CoreData
import MinimuxerCommon

enum SideJITServerErrorType: Error {
    case invalidURL
    case errorConnecting
    case deviceNotFound
    case other(String)
}

final class EnableJITOperation: BaseStandaloneOperation<StandaloneOperationContext, Bool>, @unchecked Sendable
{
    let installedApp: InstalledApp

    init(installedApp: InstalledApp, context: StandaloneOperationContext) throws {
        self.installedApp = installedApp
        try super.init(context: context)
    }

    override func execute(parentProgress: Progress?) async throws -> Bool {
        let startTime = CFAbsoluteTimeGetCurrent()
        debugLog("[EnableJITOperation] execute() started")
        defer {
            let elapsed = CFAbsoluteTimeGetCurrent() - startTime
            debugLog("[EnableJITOperation] execute() took: \(String(format: "%.3fs", elapsed))")
        }
        try await super.executePreconditionCheck(parentProgress: parentProgress)
        self.setProgress(10)

        try await self.enableJIT(for: self.installedApp)
        self.setProgress(100)
        return true
    }

    private func enableJIT(for installedApp: InstalledApp) async throws
    {
        let userdefaults = UserDefaults.standard
        // Read the app on the context that owns it: it usually comes from the view context.
        let appContext = installedApp.managedObjectContext ?? self.context.dbBackgroundContext

        let (targetBundleId, appName, bundleID) = await appContext.perform {
            (installedApp.resignedBundleIdentifier, installedApp.name, installedApp.bundleIdentifier)
        }

        if #available(iOS 17, *), userdefaults.isSideJITServerEnabled {
            let sideJITURLString = await SideJITManager.shared.resolveServerURL()
            guard let serverURL = URL(string: sideJITURLString) else {
                throw OperationError.unableToConnectSideJIT
            }
            self.setProgress(30)
            do {
                try await enableJITSideJITServer(serverURL: serverURL, bundleIdentifier: targetBundleId, appName: appName)
                self.setProgress(90)
                self.debugLog("JIT Enabled Successfully :3 (code made by Stossy11!)")
            } catch {
                if let serverError = error as? SideJITServerErrorType {
                    switch serverError {
                    case .invalidURL, .errorConnecting:
                        throw OperationError.unableToConnectSideJIT
                    case .deviceNotFound:
                        throw OperationError.unableToRespondSideJITDevice
                    case .other(let message):
                        if let startRange = message.range(of: "<p>"),
                           let endRange = message.range(of: "</p>", range: startRange.upperBound..<message.endIndex) {
                            let pContent = message[startRange.upperBound..<endRange.lowerBound]
                            self.debugLog(message + " + " + String(pContent))
                            throw OperationError.SideJITIssue(error: String(pContent))
                        } else {
                            self.debugLog(message)
                            throw OperationError.SideJITIssue(error: message)
                        }
                    }
                } else {
                    throw error
                }
            }
        } else {
            self.setProgress(30)

            var lastError: Error?
            let maxRetries = 3
            for retry in 0..<maxRetries {
                let percent = 30 + Int64(Double(retry) / Double(maxRetries) * 60.0)
                self.setProgress(percent)
                do {
                    await CellularRefreshManager.shared.turnOffDataIfNeeded()
                    try await self.runJITSession(targetBundleId: targetBundleId, bundleID: bundleID, appName: appName)
                    return
                } catch {
                    await CellularRefreshManager.shared.turnOnDataIfNeeded()
                    lastError = error
                }
            }
            if let error = lastError { throw error }
        }
    }
    
    /// Returns when the debugger has left the app. With a script, that can be when the app quits.
    private func runJITSession(targetBundleId: String, bundleID: String, appName: String) async throws
    {
        let script = JITScript.script(for: bundleID, appName: appName)
        self.debugLog("[EnableJITOperation] Starting \(appName) with script: \(script?.rawValue ?? "none")")
        
        await JITKeepAlive.shared.begin()
        defer { Task { @MainActor in JITKeepAlive.shared.end() } }
        
        let attached = Once {
            Task {
                await CellularRefreshManager.shared.turnOnDataIfNeeded()
                await notifyJITSuccess(appName: appName)
            }
        }
        
        try await safeRunDebugSession(targetBundleId) { session in
            guard let script else {
                _ = try session.send("vAttach;" + String(session.pid, radix: 16))
                _ = try session.send("D")
                return
            }
            
            let observer = AttachObserver(session) { attached.run() }
            do {
                try script.run(in: observer)
            } catch where observer.didAttach {
                // JIT was on. Most often the user has just quit the app, so this is not a failure to report or retry.
                self.debugLog("[EnableJITOperation] Session of \(appName) ended: \(error)")
            }
        }
        attached.run()
    }
}

/// Runs its block on the first call only.
private final class Once: @unchecked Sendable
{
    private let lock = NSLock()
    private var block: (() -> Void)?
    
    init(_ block: @escaping () -> Void) { self.block = block }
    
    func run()
    {
        let block = self.lock.withLock { defer { self.block = nil }; return self.block }
        block?()
    }
}

/// Tells when a script has attached to its app, which is when JIT works.
private final class AttachObserver: AppDebugSession
{
    private let session: any AppDebugSession
    private let onAttach: () -> Void
    private(set) var didAttach = false
    
    init(_ session: any AppDebugSession, onAttach: @escaping () -> Void)
    {
        self.session = session
        self.onAttach = onAttach
    }
    
    var pid: Int32 { self.session.pid }
    
    func send(_ command: String) throws -> String
    {
        let reply = try self.session.send(command)
        if command.hasPrefix("vAttach;"), !self.didAttach
        {
            self.didAttach = true
            self.onAttach()
        }
        return reply
    }
    
    func prepareRegion(address: UInt64, size: UInt64) throws { try self.session.prepareRegion(address: address, size: size) }
    func bringAppToFront() throws { try self.session.bringAppToFront() }
}

func notifyJITSuccess(appName: String) async {
    #if !os(tvOS)
    let settings = await UNUserNotificationCenter.current().notificationSettings()
    if settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional {
        let content = UNMutableNotificationContent()
        content.title = NSLocalizedString("JIT Successfully Enabled", comment: "")
        content.subtitle = String(format: NSLocalizedString("JIT Enabled For %@", comment: ""), appName)
        content.sound = .default

        let request = UNNotificationRequest(identifier: "EnabledJIT", content: content, trigger: nil)
        try? await UNUserNotificationCenter.current().add(request)
        return
    }
    #endif

    // Toast ONLY when notifications are disabled or not authorized
    await MainActor.run {
        if let window = UIApplication.shared.connectedScenes
            .compactMap({ ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) }).first {
            let toastView = ToastView(text: NSLocalizedString("JIT Successfully Enabled", comment: ""), detailText: appName)
            toastView.show(in: window)
        }
    }
}

@available(iOS 17, *)
func enableJITSideJITServer(serverURL: URL, bundleIdentifier: String, appName: String) async throws {
    let udid: String
    do {
        await CellularRefreshManager.shared.turnOffDataIfNeeded()
        udid = try await safeFetchUDID()
        await CellularRefreshManager.shared.turnOnDataIfNeeded()
    } catch {
        await CellularRefreshManager.shared.turnOnDataIfNeeded()
        throw error
    }

    let serverURLWithUDID = serverURL.appendingPathComponent(udid)
    let fullURL = serverURLWithUDID.appendingPathComponent(bundleIdentifier)

    debugLog("[EnableJITOperation] Requesting JIT from SideJITServer at: \(fullURL)")
    let data: Data
    do {
        (data, _) = try await URLSession.shared.data(from: fullURL)
    } catch is URLError {
        throw SideJITServerErrorType.errorConnecting
    }

    guard let dataString = String(data: data, encoding: .utf8) else {
        debugLog("[EnableJITOperation] SideJITServer returned non-UTF8 response data (size: \(data.count) bytes)")
        throw SideJITServerErrorType.other("Invalid response data")
    }

    debugLog("[EnableJITOperation] SideJITServer response: '\(dataString)'")

    let cleanString = dataString.trimmingCharacters(in: CharacterSet(charactersIn: "\"'\n\r\t "))

    if cleanString.contains("Enabled JIT for") {
        await notifyJITSuccess(appName: appName)
    } else {
        let errorType: SideJITServerErrorType = cleanString.contains("Could not find device")
            ? .deviceNotFound
            : .other(cleanString)
        throw errorType
    }
}
