// The owner at the Mac for tests/agents.sh: owner question|allow|cancel|avatar|say <words>|type <words>|window <secret> [file written when the field changes]|button <file>|menu|back|yellow [question|vesper]|above|prompts|refuse|menutime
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
func key(_ code: CGKeyCode, _ typed: String = "", _ flags: CGEventFlags = []) {
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)!
        e.flags = flags
        if !typed.isEmpty { let u = Array(typed.utf16); e.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u) }
        e.post(tap: .cghidEventTap)
        usleep(30_000)
    }
}

// Thousandths of a picture of the screen, or of a part of it, that are yellow.
func yellow(_ part: CGRect?) -> Int {
    let file = NSTemporaryDirectory() + "owner.png", p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    p.arguments = ["-x"] + (part.map { ["-R", "\(Int($0.minX)),\(Int($0.minY)),\(Int($0.width)),\(Int($0.height))"] } ?? []) + [file]
    try! p.run(); p.waitUntilExit()
    let shot = NSBitmapImageRep(data: FileManager.default.contents(atPath: file)!)!
    var hit = 0, all = 0
    for y in stride(from: 0, to: shot.pixelsHigh, by: 5) {
        for x in stride(from: 0, to: shot.pixelsWide, by: 5) {
            all += 1
            if let c = shot.colorAt(x: x, y: y), c.redComponent > 0.78, c.greenComponent > 0.63, c.blueComponent < 0.43 { hit += 1 }
        }
    }
    return 1000 * hit / max(all, 1)
}
func questionPlace() -> CGRect? {
    guard let b = button("Allow"), let w = at(b, "AXWindow") else { return nil }
    let window = w as! AXUIElement
    var origin = CGPoint.zero, size = CGSize.zero
    guard let p = at(window, "AXPosition"), let s = at(window, "AXSize"), AXValueGetValue(p as! AXValue, .cgPoint, &origin), AXValueGetValue(s as! AXValue, .cgSize, &size) else { return nil }
    return CGRect(origin: origin, size: size)
}

switch args.first {
case "prompts": // who has a question of the system open, and its words; the same names as Vesper's promptOwners. Only looked at.
    let owners: Set = ["UserNotificationCenter", "SecurityAgent", "CoreServicesUIAgent", "universalAccessAuthWarn", "coreautha", "LocalAuthenticationRemoteService"]
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    let open = Set(windows.compactMap { $0[kCGWindowOwnerName as String] as? String }).intersection(owners)
    let words = NSWorkspace.shared.runningApplications.filter { open.contains($0.bundleURL?.deletingPathExtension().lastPathComponent ?? $0.localizedName ?? "") }
        .flatMap { at(AXUIElementCreateApplication($0.processIdentifier), "AXWindows") as? [AXUIElement] ?? [] }.flatMap(all)
        .flatMap { e in ["AXTitle", "AXValue"].compactMap { at(e, $0) as? String } }.filter { !$0.isEmpty }
    if !open.isEmpty { print(open.sorted().joined(separator: ", ") + ": " + (words.isEmpty ? "its words cannot be read" : words.joined(separator: " | "))) }
case "refuse": // macOS asks about the microphone and so on when Vesper starts: Don't Allow, until nothing has come for 6 seconds
    let began = Date()
    var quiet = began
    while Date().timeIntervalSince(quiet) < 6, Date().timeIntervalSince(began) < 100 {
        for app in NSWorkspace.shared.runningApplications where ["UserNotificationCenter", "universalAccessAuthWarn", "CoreServicesUIAgent"].contains(app.bundleURL?.deletingPathExtension().lastPathComponent ?? app.localizedName ?? "") {
            let parts = (at(AXUIElementCreateApplication(app.processIdentifier), "AXWindows") as? [AXUIElement] ?? []).flatMap(all)
            if !parts.isEmpty { quiet = Date() } // a question whose buttons are not there yet
            guard let no = parts.first(where: { let t = at($0, "AXTitle") as? String ?? ""; return at($0, "AXRole") as? String == "AXButton" && (t.hasPrefix("Don") || t.hasPrefix("Deny")) }) else { continue }
            print("macOS asks:", parts.compactMap { at($0, "AXValue") as? String }.first { !$0.isEmpty } ?? "?")
            AXUIElementPerformAction(no, "AXPress" as CFString)
            quiet = Date()
        }
        RunLoop.current.run(until: Date().addingTimeInterval(0.3)) // or the list of running apps never changes
        usleep(200_000)
    }
case "yellow":
    if args.last == "vesper" { // the most in the middle of any small window of Vesper: the avatar and the pill
        let screen = NSScreen.screens[0].frame.width
        let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
        let own = list.filter { $0[kCGWindowOwnerName as String] as? String == "Vesper" }
            .compactMap { CGRect(dictionaryRepresentation: $0[kCGWindowBounds as String] as! CFDictionary) }
            .filter { $0.width < screen * 0.8 && $0.height >= 30 }
        print(own.count < 2 ? "windows found: \(own.count)" : "\(own.map { yellow($0.insetBy(dx: $0.width / 4, dy: $0.height / 4)) }.max()!)")
    } else if args.count == 1 { print(yellow(nil)) } else if let place = questionPlace() { print(yellow(place.insetBy(dx: 12, dy: 12))) } // at its edge and round corners what lies behind it shows else { print(1000) }
case "above": // whether every small window of Vesper lies above its drawing, which is as large as the screen; the list goes from front to back
    let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
    let own = list.filter { $0[kCGWindowOwnerName as String] as? String == "Vesper" }
        .compactMap { CGRect(dictionaryRepresentation: $0[kCGWindowBounds as String] as! CFDictionary) }.filter { $0.height >= 30 }
    let large = own.map { $0.width >= NSScreen.screens[0].frame.width * 0.8 }
    print(large.filter { !$0 }.count < 2 || !large.contains(true) ? "windows found: \(own)" : large.firstIndex(of: true)! > large.lastIndex(of: false)! ? "above" : "under it: \(own)")
case "copyall": // select all, copy, and the selection let go
    key(0, "", .maskCommand); key(8, "", .maskCommand); key(124)
case "menus": // windows at the level of an open menu
    let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
    print(list.filter { $0[kCGWindowLayer as String] as? Int == Int(CGWindowLevelForKey(.popUpMenuWindow)) }.count)
case "menutime": // how long the File menu of the app in front needs to be in the list of windows, for menuTime in AgentRules.swift
    func shows() -> Bool {
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
        return list.contains { $0[kCGWindowLayer as String] as? Int == Int(CGWindowLevelForKey(.popUpMenuWindow)) }
    }
    func wait(_ open: Bool) -> Int? {
        let from = Date()
        while Date().timeIntervalSince(from) < 3 { if shows() == open { return Int(Date().timeIntervalSince(from) * 1000) }; usleep(2_000) }
        return nil
    }
    let name = NSWorkspace.shared.frontmostApplication?.localizedName ?? "?", app = AXUIElementCreateApplication(NSWorkspace.shared.frontmostApplication!.processIdentifier)
    guard let bar = at(app, "AXMenuBar"), let file = (at(bar as! AXUIElement, "AXChildren") as? [AXUIElement])?.first(where: { at($0, "AXTitle") as? String == "File" }) else { print("no File menu in \(name)"); exit(1) }
    var origin = CGPoint.zero, size = CGSize.zero
    guard let p = at(file, "AXPosition"), let s = at(file, "AXSize"), AXValueGetValue(p as! AXValue, .cgPoint, &origin), AXValueGetValue(s as! AXValue, .cgSize, &size) else { print("the File menu has no place"); exit(1) }
    for way in ["press", "click"] {
        var times: [String] = []
        for _ in 0..<8 {
            // on a thread of its own: it can come back only when the menu closes
            Thread.detachNewThread { if way == "press" { AXUIElementPerformAction(file, "AXPress" as CFString) } else { click(CGPoint(x: origin.x + size.width / 2, y: origin.y + size.height / 2)) } }
            times.append(wait(true).map(String.init) ?? "never")
            usleep(300_000); key(53); _ = wait(false); usleep(300_000)
        }
        print("menu in \(name) after a \(way), ms: \(times.joined(separator: " "))")
    }
case "app": print(NSWorkspace.shared.frontmostApplication?.localizedName ?? "")
case "front": // the title of the window in front
    let app = AXUIElementCreateApplication(NSWorkspace.shared.frontmostApplication!.processIdentifier)
    print(at(app, "AXFocusedWindow").flatMap { at($0 as! AXUIElement, "AXTitle") as? String } ?? "")
case "menu": // the File menu of the app in front
    let app = AXUIElementCreateApplication(NSWorkspace.shared.frontmostApplication!.processIdentifier)
    guard let bar = at(app, "AXMenuBar"), let file = (at(bar as! AXUIElement, "AXChildren") as? [AXUIElement])?.first(where: { at($0, "AXTitle") as? String == "File" }) else { print("no menu"); exit(1) }
    AXUIElementPerformAction(file, "AXPress" as CFString)
case "question": exit(button("Allow") == nil ? 1 : 0)
case "allow", "cancel":
    guard let b = button(args[0] == "allow" ? "Allow" : "Cancel") else { print("no question"); exit(1) }
    AXUIElementPerformAction(b, "AXPress" as CFString)
case "avatar": avatar()
case "say":
    avatar(); sleep(1)
    for c in args[1] { key(0, String(c)) }
    usleep(300_000); key(36)
case "type": for c in args[1] { key(0, String(c)) }
case "back": // to the app's other window: cmd+`
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: 50, keyDown: down)!
        e.flags = .maskCommand
        e.post(tap: .cghidEventTap)
        usleep(30_000)
    }
case "window": // the keyboard in a password field
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let w = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 360, height: 80), styleMask: [.titled], backing: .buffered, defer: false)
    let field = NSSecureTextField(frame: NSRect(x: 20, y: 25, width: 320, height: 24))
    field.stringValue = args[1]
    w.title = "Sign in"; w.contentView!.addSubview(field)
    let bar = NSMenu(), edit = NSMenu(title: "Edit"), top = NSMenuItem()
    edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
    top.submenu = edit; bar.addItem(NSMenuItem()); bar.addItem(top); app.mainMenu = bar
    if args.count > 2 { NotificationCenter.default.addObserver(forName: NSControl.textDidChangeNotification, object: field, queue: nil) { _ in FileManager.default.createFile(atPath: args[2], contents: nil) } }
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
