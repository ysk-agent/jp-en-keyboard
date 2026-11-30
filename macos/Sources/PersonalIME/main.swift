import Cocoa
import InputMethodKit

// Entry point for the Personal IME Mac shell. The shell is deliberately
// thin: it owns the IMKServer and the NSApplication run loop, and every
// key event is forwarded to the shared Rust core through UniFFI
// (see PersonalImeController.swift). Conversion logic lives in Rust.

let connectionName = "dev.moriya.ime_Connection"
let bundleIdentifier = "dev.moriya.ime"

guard let server = IMKServer(name: connectionName, bundleIdentifier: bundleIdentifier) else {
    NSLog("PersonalIME: failed to create IMKServer")
    exit(1)
}
_ = server

NSApplication.shared.setActivationPolicy(.accessory)
NSApplication.shared.run()
