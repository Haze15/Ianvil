//
//  JITKeepAlive.swift
//  Ianvil
//
//  Based on BackgroundAudioManager of StikDebug (https://github.com/StikDebug/StikDebug), AGPL-3.0.
//

import AVFoundation

/// Plays silence during a JIT session. iOS would suspend Ianvil behind the launched app, and the app would freeze
/// at its next memory request.
@MainActor
final class JITKeepAlive {
    static let shared = JITKeepAlive()

    private var sessions = 0
    private var engine = AVAudioEngine()
    private var player = AVAudioPlayerNode()
    private var timer: Timer?

    func begin() {
        self.sessions += 1
        guard self.sessions == 1 else { return }
        self.play()

        // The launched app may take the audio session for itself. Take it back as soon as it allows.
        let timer = Timer(timeInterval: 2, repeats: true) { _ in
            MainActor.assumeIsolated {
                if !Self.shared.engine.isRunning || !Self.shared.player.isPlaying { Self.shared.play() }
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    func end() {
        self.sessions -= 1
        guard self.sessions == 0 else { return }
        self.timer?.invalidate()
        self.player.stop()
        self.engine.stop()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func play() {
        self.player.stop()
        self.engine.stop()
        // A reset of the media services makes the old objects useless.
        self.engine = AVAudioEngine()
        self.player = AVAudioPlayerNode()

        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback, options: .mixWithOthers)
            try session.setActive(true)

            self.engine.attach(self.player)
            let format = self.engine.mainMixerNode.outputFormat(forBus: 0)
            self.engine.connect(self.player, to: self.engine.mainMixerNode, format: format)
            guard let silence = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(format.sampleRate)) else { return }
            silence.frameLength = silence.frameCapacity
            self.player.scheduleBuffer(silence, at: nil, options: .loops)
            try self.engine.start()
            self.player.play()
        } catch {
            debugLog("[JITKeepAlive] \(error)")
        }
    }
}
