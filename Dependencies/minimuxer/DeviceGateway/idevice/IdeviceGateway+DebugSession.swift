//
//  IdeviceGateway+DebugSession.swift
//  Ianvil
//
//  Debug sessions for JIT. The launch, attach and memory steps follow
//  StikDebug (https://github.com/StikDebug/StikDebug), AGPL-3.0.
//

import Foundation
import IDevice
import DeviceGatewayAPI
import MinimuxerCommon

extension IdeviceGateway {
    public func runDebugSession(appId: String, body: @escaping @Sendable (any AppDebugSession) throws -> Void) async throws {
        try verifyInitialized()
        guard pairingFileType == .rppairing else {
            return try await self.debugApp(appId: appId)
        }

        try await withFFIDispatch {
            // A tunnel of its own: a session may last as long as the app runs, and the shared tunnel must stay free.
            let tunnel = try DebugTunnel(gateway: self)
            let session = try DebugSession(appId: appId, tunnel: tunnel, gateway: self)
            let heartbeat = try? DebugHeartbeat(tunnel: DebugTunnel(gateway: self))
            defer {
                heartbeat?.stop()
                session.detachIfNeeded()
            }
            try body(session)
        }
    }

    fileprivate func check(_ error: UnsafeMutablePointer<IdeviceFfiError>?, _ action: String) throws {
        guard let error else { return }
        let message = getErrorMessage(from: error)
        idevice_error_free(error)
        debugLog("[IdeviceGateway] \(action) failed: \(message)")
        throw IdeviceGatewayError(.serviceError, reason: "\(action) failed: \(message)")
    }
}

private final class DebugTunnel {
    private(set) var adapter: OpaquePointer?
    private(set) var handshake: OpaquePointer?

    init(gateway: IdeviceGateway) throws {
        guard let pairingFile = gateway.pairingFile else { throw IdeviceGatewayError(.notInitialized) }
        guard let ip = gateway.deviceEndpointIp else { throw IdeviceGatewayError(.deviceEndpointIpNotAvailable) }

        var error: UnsafeMutablePointer<IdeviceFfiError>?
        try gateway.withSockaddr(ip: ip, port: gateway.getPort(for: .rppairing)) { address, length in
            error = tunnel_create_rppairing_with_options(address, length, MinimuxerConstants.appName, pairingFile, false, nil, nil, &self.adapter, &self.handshake)
        }
        try gateway.check(error, "Debug tunnel")
    }

    deinit {
        if let handshake { rsd_handshake_free(handshake) }
        if let adapter { adapter_free(adapter) }
    }
}

private final class DebugSession: AppDebugSession {
    let pid: Int32

    private let appId: String
    private let gateway: IdeviceGateway
    private let tunnel: DebugTunnel // Kept alive for the two clients below.
    private let server: OpaquePointer
    private let proxy: OpaquePointer
    private var isAttached = false

    init(appId: String, tunnel: DebugTunnel, gateway: IdeviceGateway) throws {
        var server: OpaquePointer?
        try gateway.check(remote_server_connect_rsd(tunnel.adapter, tunnel.handshake, &server), "Developer service connection")
        guard let server else { throw IdeviceGatewayError(.serviceError, reason: "No developer service") }

        var proxy: OpaquePointer?
        do {
            try gateway.check(debug_proxy_connect_rsd(tunnel.adapter, tunnel.handshake, &proxy), "Debugger connection")
            guard let proxy else { throw IdeviceGatewayError(.serviceError, reason: "No debugger") }

            // Paused, so the debugger is attached before the app asks for JIT.
            self.pid = try Self.launch(appId, paused: true, server: server, gateway: gateway)
            self.proxy = proxy
        } catch {
            if let proxy { debug_proxy_free(proxy) }
            remote_server_free(server)
            throw error
        }
        self.server = server
        self.appId = appId
        self.tunnel = tunnel
        self.gateway = gateway

        // Without acknowledgements, page writes can be sent in batches.
        for _ in 0..<2 {
            if let error = debug_proxy_send_ack(proxy) { idevice_error_free(error) }
        }
        _ = try self.send("QStartNoAckMode")
        debug_proxy_set_ack_mode(proxy, 0)
    }

    deinit {
        debug_proxy_free(proxy)
        remote_server_free(server)
    }

    func send(_ command: String) throws -> String {
        guard let handle = debugserver_command_new(command, nil, 0) else {
            throw IdeviceGatewayError(.serviceError, reason: "Invalid debugger command: \(command)")
        }
        defer { debugserver_command_free(handle) }

        var response: UnsafeMutablePointer<CChar>?
        defer { if let response { idevice_string_free(response) } }
        try gateway.check(debug_proxy_send_command(proxy, handle, &response), "Debugger command")
        let reply = response.map { String(cString: $0) } ?? ""

        if command.hasPrefix("vAttach;") {
            // T or S and a signal number: the app is stopped under the debugger.
            guard reply == "OK" || reply.hasPrefix("T") || reply.hasPrefix("S") else {
                throw IdeviceGatewayError(.serviceError, reason: "The debugger could not attach to the app (\(reply)).")
            }
            self.isAttached = true
        } else if command == "D", reply == "OK" {
            self.isAttached = false
        } else if command == "c" || command.hasPrefix("vCont"), reply.hasPrefix("W") || reply.hasPrefix("X") {
            self.isAttached = false
            throw IdeviceGatewayError(.serviceError, reason: "The app has quit.")
        }
        return reply
    }

    func prepareRegion(address: UInt64, size: UInt64) throws {
        let pageSize: UInt64 = 16_384
        let batchSize: UInt64 = 128
        let pages = size == 0 ? 0 : (size - 1) / pageSize + 1

        for first in stride(from: 0, to: pages, by: Int(batchSize)) {
            let batch = first..<min(first + batchSize, pages)
            let packets = batch.map { Self.packet("M\(String(address + $0 * pageSize, radix: 16)),1:69") }.joined()
            let bytes = Array(packets.utf8)
            try gateway.check(debug_proxy_send_raw(proxy, bytes, UInt(bytes.count)), "Memory write")

            for _ in batch {
                var response: UnsafeMutablePointer<CChar>?
                let error = debug_proxy_read_response(proxy, &response)
                if let response { idevice_string_free(response) }
                try gateway.check(error, "Memory write")
            }
        }
    }

    func bringAppToFront() throws {
        _ = try Self.launch(appId, paused: false, server: server, gateway: gateway)
    }

    /// The app would stay frozen if the debugger left without a word.
    func detachIfNeeded() {
        guard isAttached else { return }
        var interrupt: UInt8 = 0x03
        if let error = debug_proxy_send_raw(proxy, &interrupt, 1) { idevice_error_free(error) }
        usleep(500)
        _ = try? self.send("D")
    }

    /// `$` content `#` checksum, the framing of the GDB remote protocol.
    private static func packet(_ content: String) -> String {
        let checksum = content.utf8.reduce(UInt8(0), &+)
        return "$\(content)#" + String(format: "%02x", checksum)
    }

    private static func launch(_ appId: String, paused: Bool, server: OpaquePointer, gateway: IdeviceGateway) throws -> Int32 {
        var control: OpaquePointer?
        try gateway.check(process_control_new(server, &control), "Process control")
        defer { if let control { process_control_free(control) } }

        var pid: UInt64 = 0
        try gateway.check(process_control_launch_app(control, appId, nil, 0, nil, 0, paused, false, &pid), "App launch")
        guard let result = Int32(exactly: pid), result > 0 else {
            throw IdeviceGatewayError(.serviceError, reason: "The app did not start.")
        }
        return result
    }
}

/// Answers the device's heartbeat during a session, or it would close the connection.
private final class DebugHeartbeat: @unchecked Sendable {
    private let lock = NSLock()
    private var isStopped = false

    init(tunnel: DebugTunnel) throws {
        var client: OpaquePointer?
        if let error = heartbeat_connect_rsd(tunnel.adapter, tunnel.handshake, &client) {
            idevice_error_free(error)
        }
        guard let client else { throw IdeviceGatewayError(.serviceError, reason: "Heartbeat failed") }

        DispatchQueue.global(qos: .utility).async { [self] in
            var interval: UInt64 = 2
            while !self.lock.withLock({ self.isStopped }) {
                var suggested: UInt64 = 0
                if let error = heartbeat_get_marco(client, interval, &suggested) {
                    idevice_error_free(error)
                    // The error is a timeout, or a closed connection that returns at once.
                    usleep(200_000)
                    interval = 2
                    continue
                }
                interval = min(max(suggested, 1), 3)
                if let error = heartbeat_send_polo(client) { idevice_error_free(error) }
            }
            heartbeat_client_free(client)
            withExtendedLifetime(tunnel) {}
        }
    }

    func stop() {
        self.lock.withLock { self.isStopped = true }
    }
}
