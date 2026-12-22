//
//  JITScript.swift
//  Ianvil
//
//  Runs the JIT scripts of StikDebug (https://github.com/StikDebug/StikDebug, AGPL-3.0),
//  and picks the script of an app the way StikDebug does.
//

import Foundation
import JavaScriptCore
import MinimuxerCommon

/// On iOS 26 and later, an app cannot make memory executable alone, even with a debugger attached once.
/// It stops on a breakpoint each time it needs memory, and the script does the work from the debugger.
enum JITScript: String, CaseIterable {
    case universal
    case legacy
    case geode = "Geode"
    case maciOS

    private static let defaultsKey = "jitScripts"
    /// Choice "No script", stored in place of a script name.
    private static let noneValue = "none"

    enum Choice: Equatable {
        case automatic
        case none
        case script(JITScript)
    }

    static func choice(for bundleID: String) -> Choice {
        switch (UserDefaults.standard.dictionary(forKey: Self.defaultsKey) as? [String: String])?[bundleID] {
        case nil: return .automatic
        case Self.noneValue: return .none
        case let name?: return JITScript(rawValue: name).map { .script($0) } ?? .automatic
        }
    }

    static func setChoice(_ choice: Choice, for bundleID: String) {
        var choices = UserDefaults.standard.dictionary(forKey: Self.defaultsKey) as? [String: String] ?? [:]
        switch choice {
        case .automatic: choices[bundleID] = nil
        case .none: choices[bundleID] = Self.noneValue
        case .script(let script): choices[bundleID] = script.rawValue
        }
        UserDefaults.standard.set(choices, forKey: Self.defaultsKey)
    }

    /// The script to use for an app on this device, or nil if attaching once is enough.
    static func script(for bundleID: String, appName: String) -> JITScript? {
        guard ProcessInfo.processInfo.needsJITScript else { return nil }
        switch self.choice(for: bundleID) {
        case .script(let script): return script
        case .none: return nil
        case .automatic: return self.automatic(forAppNamed: appName)
        }
    }

    var title: String {
        switch self {
        case .universal: return NSLocalizedString("Universal", comment: "")
        case .legacy: return NSLocalizedString("Legacy", comment: "")
        case .geode: return "Geode"
        case .maciOS: return "maciOS"
        }
    }

    /// Apps with built-in support in StikDebug.
    static func automatic(forAppNamed name: String) -> JITScript? {
        switch name {
        case "Amethyst", "Andarium", "MeloNX", "XeniOS", "MeloCafe", "Manic EMU", "DukeX", "TachyonU", "touchHLE", "HyperHLE",
             "Applesauce", "RPCS3", "AetherPS4", "Husk", "Utsuro", "Henge", "Swipterm":
            return .universal
        case "UTM", "DolphiniOS", "Flycast", "ARMSX2 iOS": return .legacy
        case "Geode": return .geode
        case "maciOS": return .maciOS
        default: return nil
        }
    }

    /// Blocks until the script is done, which can be when the app quits.
    func run(in session: any AppDebugSession) throws {
        guard let url = Bundle.main.url(forResource: self.rawValue, withExtension: "js"), let context = JSContext() else {
            throw CocoaError(.fileReadNoSuchFile)
        }

        var failure: Error?
        // Errors become exceptions of the script, which stops it.
        func attempt(_ action: () throws -> String) -> String {
            do {
                return try action()
            } catch {
                failure = error
                context.exception = JSValue(object: error.localizedDescription, in: context)
                return ""
            }
        }

        let sendCommand: @convention(block) (String) -> String = { command in
            attempt { try session.send(command) }
        }
        let prepareRegion: @convention(block) (UInt64, UInt64) -> String = { address, size in
            attempt { try session.prepareRegion(address: address, size: size); return "OK" }
        }
        let resumeApp: @convention(block) () -> String = {
            attempt { try session.bringAppToFront(); return "OK" }
        }
        let getPID: @convention(block) () -> Int = { Int(session.pid) }
        let hasTXM: @convention(block) () -> Bool = { ProcessInfo.processInfo.needsJITScript }
        let log: @convention(block) (String) -> Void = { verboseLog("[JITScript] \($0)") }

        context.setObject(sendCommand, forKeyedSubscript: "send_command" as NSString)
        context.setObject(prepareRegion, forKeyedSubscript: "prepare_memory_region" as NSString)
        context.setObject(resumeApp, forKeyedSubscript: "resume_app" as NSString)
        context.setObject(getPID, forKeyedSubscript: "get_pid" as NSString)
        context.setObject(hasTXM, forKeyedSubscript: "hasTXM" as NSString)
        context.setObject(log, forKeyedSubscript: "log" as NSString)

        context.evaluateScript(try String(contentsOf: url, encoding: .utf8))
        if let failure { throw failure }
        if let exception = context.exception {
            throw NSError(domain: "JITScript", code: 1, userInfo: [NSLocalizedDescriptionKey: "\(self.rawValue).js: \(exception)"])
        }
    }
}

extension ProcessInfo {
    /// Whether this device blocks JIT memory unless a debugger prepares it: iOS 26 on A15 / M2 and later, all but two iPads on iOS 27.
    var needsJITScript: Bool {
        guard self.operatingSystemVersion.majorVersion >= 26 else { return false }

        var system = utsname()
        uname(&system)
        let model = withUnsafeBytes(of: &system.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        return Self.needsJITScript(model: model, majorVersion: self.operatingSystemVersion.majorVersion)
    }

    static func needsJITScript(model: String, majorVersion: Int) -> Bool {
        if majorVersion >= 27 { return !["iPad8,11", "iPad8,12"].contains(model) }

        let numbers = model.drop { !$0.isNumber }.split(separator: ",").compactMap { Int($0) }
        guard numbers.count == 2 else { return false }
        return (numbers[0], numbers[1]) >= (14, model.hasPrefix("iPad") ? 5 : 2)
    }
}
