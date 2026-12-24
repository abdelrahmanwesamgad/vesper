// The owner at the Mac for tests/agents.sh: owner question|allow|cancel|avatar|say <words>|window <secret>|button <file>
// It takes over mouse and keyboard and answers Vesper's question, so only on GitHub's throwaway Macs.
import Cocoa

guard ProcessInfo.processInfo.environment["GITHUB_ACTIONS"] == "true" else { print("only for GitHub's Macs"); exit(2) }
let args = Array(CommandLine.arguments.dropFirst())

func at(_ e: AXUIElement, _ n: String) -> CFTypeRef? { var v: CFTypeRef?; AXUIElementCopyAttributeValue(e, n as CFString, &v); return v }
func all(_ e: AXUIElement) -> [AXUIElement] { [e] + (at(e, "AXChildren") as? [AXUIElement] ?? []).flatMap(all) }
func button(_ title: String) -> AXUIElement? {
    NSWorkspace.shared.runningApplications.filter { $0.localizedName == "Vesper" }
        .flatMap { at(AXUIElementCreateApplication($0.processIdentifier), "AXWindows") as? [AXUIElement] ?? [] }.flatMap(all)
        .first { at($0, "AXRole") as? String == "AXButton" && at($0, "AXTitle") as? String == title }
}
func click(_ p: CGPoint) {
    for type in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap)
        usleep(60_000)
    }
}
func avatar() {
    let windows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
    let bats = windows.filter { $0[kCGWindowOwnerName as String] as? String == "Vesper" }
        .compactMap { CGRect(dictionaryRepresentation: $0[kCGWindowBounds as String] as! CFDictionary) }
    guard let bat = bats.first(where: { $0.width == 64 && $0.height == 64 }) else { print("no avatar"); exit(1) }
    click(CGPoint(x: bat.midX, y: bat.midY))
}
func key(_ code: CGKeyCode, _ typed: String = "") {
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
        if !typed.isEmpty { let u = Array(typed.utf16); e.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u) }
        e.post(tap: .cghidEventTap)
        usleep(30_000)
    }
}

switch args.first {
case "question": exit(button("Allow") == nil ? 1 : 0)
case "allow", "cancel":
    guard let b = button(args[0] == "allow" ? "Allow" : "Cancel") else { print("no question"); exit(1) }
    AXUIElementPerformAction(b, "AXPress" as CFString)
case "avatar": avatar()
case "say":
    avatar(); sleep(1)
    for c in args[1] { key(0, String(c)) }
    usleep(300_000); key(36)
case "window": // the keyboard in a password field
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let w = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 360, height: 80), styleMask: [.titled], backing: .buffered, defer: false)
    let field = NSSecureTextField(frame: NSRect(x: 20, y: 25, width: 320, height: 24))
    field.stringValue = args[1]
    w.title = "Sign in"; w.contentView!.addSubview(field)
    w.makeKeyAndOrderFront(nil); w.makeFirstResponder(field)
    app.activate(ignoringOtherApps: true)
    app.run()
case "button": // a button of another app over the screen, its middle at 190,255 from the top left; a click writes the file
    final class Press: NSObject { @objc func press() { FileManager.default.createFile(atPath: CommandLine.arguments[2], contents: nil) } }
    let app = NSApplication.shared, press = Press()
    app.setActivationPolicy(.regular)
    let top = NSScreen.screens[0].frame.height
    let w = NSWindow(contentRect: NSRect(x: 40, y: top - 330, width: 300, height: 150), styleMask: [.borderless], backing: .buffered, defer: false)
    let b = NSButton(title: "Run", target: press, action: #selector(Press.press))
    b.frame = NSRect(x: 0, y: 0, width: 300, height: 150)
    w.contentView!.addSubview(b); w.level = .floating; w.orderFrontRegardless()
    app.run()
default: print("owner question|allow|cancel|avatar|say <words>|window <secret>"); exit(2)
}
