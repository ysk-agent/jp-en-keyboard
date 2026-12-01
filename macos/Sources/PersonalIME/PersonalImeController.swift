import Cocoa
import InputMethodKit

/// IMK controller: translates key events into core ops and renders the
/// core's events as marked text / inserted text. No conversion logic
/// lives here (shared-components design: the shell is thin).
///
/// v0.0.1 shell scope: built-in converter + heuristic decider, so the
/// shell runs standalone. Mozc and Gemini wiring (bridge command, API
/// key from Keychain) arrives through EngineConfig once settings exist.
@objc(PersonalImeController)
class PersonalImeController: IMKInputController {
    private var engine: ImeEngine?
    private var eventsHandler: EventsHandler?
    private weak var currentClient: (any IMKTextInput)?

    override init!(server: IMKServer!, delegate: Any!, client inputClient: Any!) {
        super.init(server: server, delegate: delegate, client: inputClient)
        let handler = EventsHandler()
        handler.controller = self
        eventsHandler = handler
        engine = ImeEngine(
            config: EngineConfig(
                idleMs: 1000,
                converter: .builtin,
                mozcBridgeCommand: nil,
                dictPath: nil,
                decider: .heuristic,
                geminiApiKey: nil,
                confidenceThreshold: 0.5
            ),
            events: handler
        )
        currentClient = inputClient as? any IMKTextInput
    }

    deinit {
        engine?.shutdown()
    }

    override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        currentClient = sender as? any IMKTextInput
    }

    override func deactivateServer(_ sender: Any!) {
        engine?.handleOp(op: .cancel)
        super.deactivateServer(sender)
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event = event, event.type == .keyDown,
              let client = sender as? any IMKTextInput else {
            return false
        }
        currentClient = client

        // Leave shortcuts (Cmd/Ctrl/Option chords) to the application.
        if !event.modifierFlags.intersection([.command, .control, .option]).isEmpty {
            return false
        }

        switch event.keyCode {
        case 51: // delete
            engine?.handleOp(op: .backspace)
            return true
        case 36, 76, 49: // return, enter, space: flush + commit
            engine?.handleOp(op: .flushRomaji)
            engine?.handleOp(op: .commit)
            return true
        case 53: // escape
            engine?.handleOp(op: .cancel)
            return true
        default:
            break
        }

        guard let chars = event.characters, !chars.isEmpty,
              chars.unicodeScalars.allSatisfy({ $0.isASCII && $0.value >= 0x20 && $0.value != 0x7F })
        else {
            return false
        }
        engine?.handleOp(op: .pushRomaji(text: chars))
        return true
    }

    // MARK: - Core events (arrive on the core worker thread)

    func applyDisplay(_ display: String) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self, let client = self.currentClient else { return }
            let replacement = NSRange(location: NSNotFound, length: NSNotFound)
            if display.isEmpty {
                client.setMarkedText(
                    NSAttributedString(string: ""),
                    selectionRange: NSRange(location: 0, length: 0),
                    replacementRange: replacement
                )
            } else {
                client.setMarkedText(
                    NSAttributedString(string: display),
                    selectionRange: NSRange(location: display.utf16.count, length: 0),
                    replacementRange: replacement
                )
            }
        }
    }

    func applyCommit(_ text: String) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self, let client = self.currentClient else { return }
            client.insertText(
                text as NSString,
                replacementRange: NSRange(location: NSNotFound, length: NSNotFound)
            )
        }
    }
}

/// Bridges UniFFI callback events into the controller.
final class EventsHandler: EngineEvents {
    weak var controller: PersonalImeController?

    func onDisplay(display: String, decided: Bool, confidence: Double?) {
        controller?.applyDisplay(display)
    }

    func onCandidates(candidates: [String], chosen: UInt32) {
        // v0.0.1 Mac shell has no candidate bar yet; the decided
        // display already arrives through onDisplay.
    }

    func onCommit(text: String) {
        controller?.applyCommit(text)
    }

    func onDeciderError(message: String) {
        NSLog("PersonalIME decider error: %@", message)
    }
}
