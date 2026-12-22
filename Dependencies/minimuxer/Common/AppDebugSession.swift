//
//  AppDebugSession.swift
//  Ianvil
//

/// A debugger connected to one freshly launched app, as used to enable JIT.
public protocol AppDebugSession: AnyObject {
    var pid: Int32 { get }
    
    /// Sends one GDB remote protocol packet, such as `vAttach;1f` or `c`, and returns the reply.
    func send(_ command: String) throws -> String
    
    /// Writes one byte in each page of the region. Memory touched by the debugger becomes executable.
    func prepareRegion(address: UInt64, size: UInt64) throws
    
    func bringAppToFront() throws
}
