import CLoomBridge
import Foundation
import LoomCore
import LoomUI

public protocol LoomAudioHost: AnyObject {
    var trust: LoomTrust { get }
    var sounds: LoomAudioAssetSource? { get }
    var loomIsVisible: Bool { get }
}

public enum LoomAudio {
    public static var soundLoader: ((_ name: String, _ completion: @escaping (Data?) -> Void) -> Void)?
    private static var watched: Set<UInt64> = []

    public static func install() {
        LoomStandardLibrary.scopedPluginQueries["audio.source"] = { args, view in
            guard let view = view as? LoomAudioHost, let session = args.first?.asInt.map(UInt64.init) else { return .null }
            watch(session, view)
            let source = view.sounds, isAllowed = source?.audioAllowed ?? true
            if isAllowed, args.count == 4, let name = args[1].asString, let ticket = args[2].asInt {
                give(name, to: UInt64(ticket), atOnce: args[3].isTruthy, from: view)
            }
            wakeCard()
            return .list([.bool(isAllowed), source.map { .string($0.audioAssetScope) } ?? .null])
        }
        wakeCard()
    }

    private static func wakeCard() {
        #if !LOOM_PORTABLE
        SoundCard.shared?.wake()
        #endif
    }

    private static func watch(_ session: UInt64, _ view: LoomAudioHost) {
        guard watched.insert(session).inserted else { return }
        _ = LoomStandardLibrary.clock(intervalMs: 250, aligned: false) { [weak view] in
            let isKept = loom_page_audio(session, view?.sounds?.audioAllowed ?? true, view?.loomIsVisible ?? false)
            guard isKept, view != nil else {
                watched.remove(session)
                return false
            }
            wakeCard()
            return true
        }
    }

    private static func give(_ name: String, to ticket: UInt64, atOnce: Bool, from view: LoomAudioHost) {
        let send = { (data: Data?) in
            let bytes = [UInt8](data ?? Data())
            _ = loom_mixer_clip(ticket, bytes, bytes.count)
        }
        if let source = view.sounds {
            guard atOnce else { return source.loadAudioPayload(named: name, send) }
            if let data = source.audioPayloadData(named: name) { send(data) }
        } else if !atOnce {
            guard view.trust == .app, let soundLoader else { return send(nil) }
            soundLoader(name, send)
        }
    }
}
