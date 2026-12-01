// tis_check.swift — CI verification helper (not part of the IME app).
//
// Lists Text Input Sources, reports whether the PersonalIME input
// source (bundle id dev.moriya.ime) is registered, and tries to enable
// it. Prints machine-greppable lines:
//   TIS_FOUND=0|1
//   TIS_ENABLE_STATUS=<OSStatus>   (only when found)
// Exit code is always 0: registration behaviour on a CI runner is
// observed and reported, not gated on (a fresh runner profile may need
// a login cycle before TIS picks up a new input method).

import Carbon
import Foundation

let targetBundleID = "dev.moriya.ime"

guard let list = TISCreateInputSourceList(nil, true)?.takeRetainedValue() as? [TISInputSource] else {
    print("TIS_FOUND=0")
    print("TIS_LIST_ERROR=1")
    exit(0)
}

// The kTISProperty* constants are not all exported to Swift under
// their C names, so use the documented string values directly.
let keyBundleID = "TISPropertyInputSourceBundleID" as CFString
let keyLocalizedName = "TISPropertyLocalizedName" as CFString
let keySourceID = "TISPropertyInputSourceID" as CFString

var found: TISInputSource?
for src in list {
    func prop(_ key: CFString) -> String? {
        guard let raw = TISGetInputSourceProperty(src, key) else { return nil }
        return Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue() as String
    }
    if prop(keyBundleID) == targetBundleID {
        found = src
        print("TIS_NAME=\(prop(keyLocalizedName) ?? "?")")
        print("TIS_ID=\(prop(keySourceID) ?? "?")")
        break
    }
}

if let src = found {
    print("TIS_FOUND=1")
    let status = TISEnableInputSource(src)
    print("TIS_ENABLE_STATUS=\(status)")
    let selectable = TISSelectInputSource(src)
    print("TIS_SELECT_STATUS=\(selectable)")
} else {
    print("TIS_FOUND=0")
    print("TIS_TOTAL=\(list.count)")
}
