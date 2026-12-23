// Uses the running app like a person: shortcut, typed command, Allow and Cancel, the ✕ on a drawing.
// It takes over mouse and keyboard and answers permission questions, so only on GitHub's throwaway Macs.
import Cocoa

guard ProcessInfo.processInfo.environment["GITHUB_ACTIONS"] == "true" else { print("only for GitHub's Macs"); exit(2) }
var bad = false
func expect(_ ok: Bool, _ what: String) { print(ok ? "ok    \(what)" : "WRONG \(what)"); if !ok { bad = true } }

func at(_ e: AXUIElement, _ n: String) -> CFTypeRef? { var v: CFTypeRef?; AXUIElementCopyAttributeValue(e, n as CFString, &v); return v }
func text(_ e: AXUIElement, _ n: String) -> String { at(e, n) as? String ?? "" }
func all(_ e: AXUIElement) -> [AXUIElement] { [e] + (at(e, "AXChildren") as? [AXUIElement] ?? []).flatMap(all) }
func inside(_ app: String) -> [AXUIElement] {
    RunLoop.current.run(until: Date().addingTimeInterval(0.02)) // or the list of running apps never changes
    return NSWorkspace.shared.runningApplications.filter { $0.localizedName == app || $0.bundleURL?.lastPathComponent == app + ".app" }.flatMap { a in
        (at(AXUIElementCreateApplication(a.processIdentifier), "AXWindows") as? [AXUIElement] ?? []).flatMap(all)
    }
}
func frame(_ e: AXUIElement) -> CGRect {
    var p = CGPoint.zero, s = CGSize.zero
    if let v = at(e, "AXPosition") { AXValueGetValue(v as! AXValue, .cgPoint, &p) }
    if let v = at(e, "AXSize") { AXValueGetValue(v as! AXValue, .cgSize, &s) }
    return CGRect(origin: p, size: s)
}
func wait<T>(_ seconds: Double, _ look: () -> T?) -> T? {
    let end = Date().addingTimeInterval(seconds)
    repeat { if let found = look() { return found }; usleep(100_000) } while Date() < end
    return nil
}

func key(_ code: CGKeyCode, _ flags: CGEventFlags = [], _ typed: String = "") {
    let start = CGEvent(source: nil)!.timestamp
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
        e.timestamp = start + (down ? 0 : 30_000_000) // a short tap, however slow this Mac is
        e.flags = flags
        if !typed.isEmpty { let u = Array(typed.utf16); e.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u) }
        e.post(tap: .cghidEventTap)
        usleep(30_000)
    }
}
func mouse(_ type: CGEventType, _ p: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap)
    usleep(60_000)
}
func command(_ words: String) {
    if let bat = windows("Vesper").first(where: { $0.width == 64 && $0.height == 64 }) {
        for type in [CGEventType.leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGPoint(x: bat.midX, y: bat.midY), mouseButton: .left)!.post(tap: .cghidEventTap)
            usleep(40_000)
        }
    }
    let ready = wait(20) { window { $0.width == 460 && (40...80).contains($0.height) } == nil ? nil : true }
    expect(ready == true, "the bar opens for \"\(words)\"")
    usleep(300_000)
    for c in words { key(0, [], String(c)) }
    usleep(300_000)
    key(36)
}
/// Does a click on the bat reach it, or the app behind it?
func batTakesClicks() -> Bool {
    var e: AXUIElement?, pid: pid_t = 0
    guard let bat = windows("Vesper").first(where: { $0.width == 64 && $0.height == 64 }),
          AXUIElementCopyElementAtPosition(AXUIElementCreateSystemWide(), Float(bat.midX), Float(bat.midY), &e) == .success, let e else { return false }
    AXUIElementGetPid(e, &pid)
    return NSRunningApplication(processIdentifier: pid)?.executableURL?.lastPathComponent == "Vesper"
}
var clickable: [Bool] = [] // in the middle of each command
/// Presses the button in Vesper's question; the question's words, or nil if none came.
func answer(_ title: String) -> String? {
    wait(15) {
        let e = inside("Vesper")
        guard let b = e.first(where: { text($0, "AXRole") == "AXButton" && text($0, "AXTitle") == title }) else { return nil }
        let words = e.map { text($0, "AXValue") }.first { $0.contains("Vesper wants") } ?? ""
        usleep(500_000)
        clickable.append(batTakesClicks())
        AXUIElementPerformAction(b, "AXPress" as CFString)
        return words
    }
}
func page(_ words: String) -> Bool { inside("Safari").contains { text($0, "AXValue").contains(words) } }
func cross() -> CGRect? { window { $0.width == 22 && $0.height == 22 } }
/// Vesper's window of this size: the bar is 460 wide, the ✕ is 22 by 22.
func window(_ size: (CGRect) -> Bool) -> CGRect? { windows("Vesper").first(where: size) }
func windows(_ owner: String) -> [CGRect] {
    let windows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
    return windows.filter { $0[kCGWindowOwnerName as String] as? String == owner }
        .compactMap { CGRect(dictionaryRepresentation: $0[kCGWindowBounds as String] as! CFDictionary) }
}

let began = Date()
expect(wait(90) { window { $0.width == 64 && $0.height == 64 } } != nil, "the bat appears")
print(String(format: "      after %.0f s", Date().timeIntervalSince(began)))
// macOS asks about the microphone and so on: refuse until it is quiet
var quiet = Date()
while Date().timeIntervalSince(quiet) < 6, Date().timeIntervalSince(began) < 180 {
    if !windows("UserNotificationCenter").isEmpty { quiet = Date() }
    for owner in ["UserNotificationCenter", "universalAccessAuthWarn", "CoreServicesUIAgent"] {
        let buttons = inside(owner).filter { text($0, "AXRole") == "AXButton" }
        guard !buttons.isEmpty else { continue }
        print("macOS asks:", inside(owner).map { text($0, "AXValue") }.first { !$0.isEmpty } ?? "?")
        (buttons.first { text($0, "AXTitle").hasPrefix("Don") || text($0, "AXTitle").hasPrefix("Deny") } ?? buttons[0]).press()
        quiet = Date()
    }
    usleep(300_000)
}
expect(windows("UserNotificationCenter").isEmpty, "no question of macOS is left")
extension AXUIElement { func press() { AXUIElementPerformAction(self, "AXPress" as CFString) } }
NSWorkspace.shared.runningApplications.first { $0.bundleIdentifier == "com.apple.Safari" }?.activate()
sleep(1)

command("pay")
let first = answer("Allow")
expect(first?.contains("Pay now") == true, "asks before Pay now: \(first ?? "no question")")
expect(wait(6) { page("result PAID") ? true : nil } == true, "Allow goes ahead")

sleep(2)
command("delete")
let second = answer("Cancel")
expect(second?.contains("Delete account") == true, "asks before Delete account: \(second ?? "no question")")
sleep(3)
expect(page("result PAID") && !page("result DELETED"), "Cancel does nothing")

command("show me")
sleep(6)
if let bold = inside("Safari").first(where: { text($0, "AXRole") == "AXButton" && (text($0, "AXTitle") == "Bold" || text($0, "AXDescription") == "Bold") }) {
    let r = frame(bold).insetBy(dx: -8, dy: -8), edge = CGPoint(x: r.midX, y: r.maxY)
    mouse(.mouseMoved, CGPoint(x: r.midX, y: r.midY))
    usleep(600_000)
    expect(cross() == nil, "no ✕ inside the circle")
    mouse(.mouseMoved, edge)
    let x = wait(2, cross)
    expect(x != nil, "✕ appears on the line: \(x.map { "\($0)" } ?? "none"), circle \(r)")
    if let x {
        expect(CGDisplayBounds(CGMainDisplayID()).contains(x), "✕ is whole on the screen")
        for k in 1...10 { // walk over to it
            mouse(.mouseMoved, CGPoint(x: edge.x + (x.midX - edge.x) * CGFloat(k) / 10, y: edge.y + (x.midY - edge.y) * CGFloat(k) / 10))
        }
        usleep(400_000)
        expect(cross() != nil, "✕ stays on the way")
        mouse(.leftMouseDown, CGPoint(x: x.midX, y: x.midY))
        mouse(.leftMouseUp, CGPoint(x: x.midX, y: x.midY))
        expect(wait(2) { cross() == nil ? true : nil } == true, "✕ goes after the click")
        mouse(.mouseMoved, edge)
        usleep(600_000)
        expect(cross() == nil, "the drawing is gone")
    }
} else { expect(false, "found the Bold button") }

// the step after opening a page waits for it, also when it takes 2 s to answer, and presses the button on it
for p in ["fast", "slow"] {
    if p == "slow" { _ = try? Process.run(URL(fileURLWithPath: "/usr/bin/open"), arguments: ["-a", "Finder"]) } // Safari keeps the page before behind it
    sleep(2)
    command(p)
    expect(answer("Allow")?.contains(p) == true, "asks before a local address: \(p)")
    let since = Date(), done = wait(12) { page("pressed \(p)") ? true : nil } == true
    expect(done, String(format: "the \(p) page is used, %.1f s after Allow", Date().timeIntervalSince(since)))
}
// a shortcut Vesper pressed must not leave cmd held down, or the next click is a cmd-click
command("copy")
sleep(2)
expect(!CGEventSource.flagsState(.combinedSessionState).contains(.maskCommand), "cmd is let go after a shortcut")
expect(clickable.count == 4 && !clickable.contains(false), "the bat takes clicks while Vesper works: \(clickable)")
print(bad ? "" : "all as expected")
exit(bad ? 1 : 0)
