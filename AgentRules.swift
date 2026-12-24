// What an agent's step needs the owner's yes for. Asking is the default: only what is listed here as harmless goes through.
// meets() looks at the screen once; everything that decides is a plain function of what it saw.
import Cocoa
import Carbon.HIToolbox

// MARK: - which apps

/// free: only the risky steps ask. once: one question per task. each: every step asks.
enum Trust { case free, once, each }

let freeApps: Set<String> = ["com.apple.textedit", "com.apple.calculator", "com.apple.notes", "com.apple.ical", "com.apple.maps", "com.apple.weather", "com.apple.clock", "com.apple.preview"]
/// Their other editions too: com.google.chrome.beta. An id that is wrong or missing here only costs a question.
let browserIDs = ["com.apple.safari", "com.apple.safaritechnologypreview", "com.google.chrome", "org.chromium.chromium", "org.mozilla.firefox", "org.mozilla.firefoxdeveloperedition", "org.mozilla.nightly",
                  "com.microsoft.edgemac", "company.thebrowser.browser", "company.thebrowser.dia", "com.brave.browser", "com.operasoftware.opera", "com.operasoftware.operagx", "com.vivaldi.vivaldi", "com.kagi.kagimacos",
                  "app.zen-browser.zen", "org.mozilla.librewolf", "io.gitlab.librewolf-community", "org.torproject.torbrowser", "ai.perplexity.comet", "com.openai.atlas", "com.duckduckgo.macos.browser", "net.waterfox.waterfox", "org.mozilla.floorp"]
func isBrowser(_ id: String) -> Bool { browserIDs.contains { id.lowercased() == $0 || id.lowercased().hasPrefix($0 + ".") } }
/// What runs what it is given: parts of bundle ids and names.
let powerful = ["terminal", "iterm", "warp", "ghostty", "kitty", "alacritty", "wezterm", "tabby", "termius", "ssh", "spotlight", "raycast", "alfred", "launch", "quicksilver", "missioncontrol", "siri", "script", "shortcuts", "automator",
                "keyboardmaestro", "bettertouchtool", "hammerspoon", "macro", "clicker", "systempreferences", "system settings", "vscode", "visual-studio", "visual studio", "vscodium", "xcode", "com.apple.dt.", "jetbrains", "android.studio", "sublime", "panic.nova",
                "bbedit", "textmate", "coteditor", "eclipse", "netbeans", "emacs", "macvim", "arduino", "jupyter", "rstudio", "godot", "unity", "blender", "roblox", "playground", "instruments", "sequel", "tableplus", "dbeaver", "postico", "pgadmin",
                "mysql", "mongodb", "redis", "sqlite", "anthropic", "claude", "openai", "chatgpt", "codex", "cursor", "todesktop", "windsurf", "antigravity", "copilot", "gemini", "perplexity", "ollama", "lmstudio", "lm studio", "grok", "mistral", "deepseek",
                "teamviewer", "anydesk", "rustdesk", "screensharing", "screencontinuity", "remotedesktop", "remote desktop", "microsoft.rdc", "vnc", "parsec", "nomachine", "parallels", "virtualbox", "vmware", "docker", "cyberduck", "filezilla", "transmit",
                "forklift", "path finder", "commander"]

/// By bundle id and place, not by a name anyone can give. document: the file in the window in front.
func howFar(_ id: String, _ path: String, _ name: String, document: String? = nil) -> Trust {
    let low = id.lowercased(), apple = ["/System/Applications/", "/System/Library/CoreServices/", "/System/Cryptexes/App/System/Applications/", "/System/Volumes/Preboot/Cryptexes/App/System/Applications/"].contains { path.hasPrefix($0) }
    guard !low.isEmpty, path.hasSuffix(".app"), !path.contains("/../"), apple || path.hasPrefix("/Applications/") else { return .each }
    if low == "com.apple.finder", apple { return .once }
    if path.hasPrefix("/System/Applications/Utilities/") || path.hasPrefix("/System/Library/") { return .each }
    // TextEdit saves by itself what is typed: a file that was open already, ~/.zshrc for example, is not a new note
    if freeApps.contains(low), apple { return low == "com.apple.textedit" && document != nil ? .once : .free }
    if isBrowser(low) { return .free }
    return powerful.contains { low.contains($0) || name.lowercased().contains($0) } || named(name, terminals + ["utm", "zed", "nova", "atom", "vim", "apps"]) ? .each : .once
}

// MARK: - what a step meets

/// The window that has the keyboard, by itself and not by its name.
struct Front: Equatable {
    var pid: pid_t = 0, window: AXUIElement?
    static func == (a: Front, b: Front) -> Bool { a.pid == b.pid && (a.window == nil ? b.window == nil : b.window.map { CFEqual(a.window!, $0) } ?? false) }
    static var now: Front { let pid = keyboardPid(); return Front(pid: pid, window: attr(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute).map { $0 as! AXUIElement }) }
}
/// Goes along into an agent's step, so that it reaches what was checked. still: is it still in front, and at that point?
struct Bound { var path: String?; let still: (CGPoint?) -> Bool }
let anotherWindow = "Another window came to the front"

struct Meets: Equatable {
    /// The app the step works in; for a step that opens something, the app that opens.
    var app = "", id = "", path = "", pid: pid_t = 0
    var document: String?
    /// The app under the click, if it is not the one in front.
    var other: String?
    /// An Open, Save or Print dialog, or any window that is not plainly an ordinary one.
    var dialog = false
    /// The address of the page in a browser; nil: it could not be read. An empty tab has one, about:blank for example.
    var page: String?
    /// What is clicked, or has the keyboard: is it in the page, its role, and where it leads if it is a link.
    var inPage = false, role = "", link: String?
    var focus = Focus()
    /// The whole text of the field that has the keyboard, for Return.
    var value: String?
    /// The shortcut of a menu item.
    var item: String?
    /// The clipboard holds what this task copied.
    var ownCopy = false
    var browser: Bool { isBrowser(id) }
    var trust: Trust { howFar(id, path, app, document: document) }
}

/// What does something in a window. Opening, drawing, waiting and reading do not.
func actsOnWindow(_ a: Action) -> Bool { touchesWindow(a) && !(a.kind == "key" && (muteWord(a.text) != nil || mediaKey(a.text) != nil)) || ["window", "scroll"].contains(a.kind) }

/// Where `open -a` finds an app, without links.
func appPath(_ name: String) -> String? { NSWorkspace.shared.fullPath(forApplication: name).map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } }

private func pid(_ e: AXUIElement) -> pid_t { var p: pid_t = 0; AXUIElementGetPid(e, &p); return p }
private func role(_ e: AXUIElement) -> String { attr(e, kAXRoleAttribute) as? String ?? "" }
/// e and what it sits in, up to its window. The limit is only there for a circle: insidePage() takes a chain without its end as unknown.
private func upwards(_ e: AXUIElement) -> [AXUIElement] {
    var all = [e]
    while all.count < 1000, role(all.last!) != kAXWindowRole, let p = attr(all.last!, kAXParentAttribute) { all.append(p as! AXUIElement) }
    return all
}
/// From the roles of upwards(): the outermost page around it. A chain that does not end at a window may have left one out: in a page, but no telling which.
func insidePage(_ roles: [String]) -> (inPage: Bool, area: Int?) {
    let whole = roles.last == kAXWindowRole, area = roles.lastIndex(of: "AXWebArea")
    return (area != nil || !whole, whole ? area : nil)
}
private func pageAddress(_ area: AXUIElement) -> String? {
    for _ in 0..<4 { // a busy browser misses one now and then
        if let url = (attr(area, "AXURL") as? URL)?.absoluteString ?? attr(area, "AXURL") as? String, !url.isEmpty { return url }
        usleep(50_000)
    }
    return nil
}
private func under(_ p: CGPoint) -> AXUIElement? {
    var e: AXUIElement?
    return pastBat(p) { AXUIElementCopyElementAtPosition(AXUIElementCreateSystemWide(), Float(p.x), Float(p.y), &e) } == .success ? e : nil
}
/// The app whose window that is. A page in Safari belongs to a process of its own, its window to Safari.
private func owner(_ e: AXUIElement) -> pid_t { pid(attr(e, kAXWindowAttribute).map { $0 as! AXUIElement } ?? upwards(e).last!) }
func ownerAt(_ p: CGPoint) -> pid_t { under(p).map(owner) ?? 0 }

/// Not plainly an ordinary window, or one that does not answer.
private func isDialog(_ app: AXUIElement) -> Bool {
    var w: CFTypeRef?
    switch AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute as CFString, &w) {
    case .success: break
    case .noValue: return false // no window at all
    default: return true
    }
    let window = w as! AXUIElement
    return attr(window, kAXSubroleAttribute) as? String != kAXStandardWindowSubrole || attr(window, kAXModalAttribute) as? Bool == true
        || ["open-panel", "save-panel"].contains(attr(window, kAXIdentifierAttribute) as? String ?? "")
        || (attr(window, kAXChildrenAttribute) as? [AXUIElement] ?? []).contains { role($0) == kAXSheetRole }
}
/// "cmd+shift+s", as the menu shows it beside the item; it is the same in every language.
private func shortcut(_ item: AXUIElement) -> String? {
    guard let sign = attr(item, kAXMenuItemCmdCharAttribute) as? String, !sign.isEmpty else { return nil }
    let held = attr(item, kAXMenuItemCmdModifiersAttribute) as? Int ?? 0
    return (held & 8 == 0 ? "cmd+" : "") + (held & 4 != 0 ? "ctrl+" : "") + (held & 2 != 0 ? "alt+" : "") + (held & 1 != 0 ? "shift+" : "") + sign.lowercased()
}

func meets(_ a: Action, _ elements: [Element], _ corner: CGPoint, copied: Int?) -> Meets {
    var m = Meets()
    func opens(_ url: URL?) {
        guard let url = url?.resolvingSymlinksInPath() else { return }
        (m.path, m.id, m.app) = (url.path, Bundle(url: url)?.bundleIdentifier ?? "", url.deletingPathExtension().lastPathComponent)
    }
    switch a.kind {
    case "open_app": opens(appPath(a.text).map { URL(fileURLWithPath: $0) }); return m
    case "open_place": opens(NSWorkspace.shared.urlForApplication(withBundleIdentifier: place(a.text)?.key == "" ? "com.apple.systempreferences" : "com.apple.finder")); return m
    case "open_url": opens(URL(string: a.text).flatMap { NSWorkspace.shared.urlForApplication(toOpen: $0) }); return m
    default: if !actsOnWindow(a) { return m }
    }
    let keyboard = keyboardPid(), e: AXUIElement?
    switch a.kind {
    case "click": e = elements.indices.contains(a.target) ? elements[a.target].ax : nil
    case "click_xy": e = under(CGPoint(x: CGFloat(a.x) + corner.x, y: CGFloat(a.y) + corner.y))
    default: e = attr(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute).map { $0 as! AXUIElement }
    }
    m.pid = a.kind.hasPrefix("click") ? e.map(owner) ?? 0 : keyboard
    let app = NSRunningApplication(processIdentifier: m.pid)
    (m.app, m.id, m.path) = (plainName(app?.bundleIdentifier, app?.localizedName), app?.bundleIdentifier ?? "", app?.bundleURL?.resolvingSymlinksInPath().path ?? "")
    if m.pid != keyboard { m.other = m.app.isEmpty ? "another app" : m.app }
    let front = AXUIElementCreateApplication(keyboard)
    m.dialog = isDialog(front)
    m.document = attr(front, kAXFocusedWindowAttribute).flatMap { attr($0 as! AXUIElement, kAXDocumentAttribute) as? String }.flatMap { $0.isEmpty ? nil : $0 }.map { URL(string: $0)?.path ?? $0 }
    m.focus = focus()
    m.ownCopy = copied == NSPasteboard.general.changeCount
    if a.kind == "menu" { m.item = findMenu(a.text).item.flatMap(shortcut) }
    if m.browser { m.page = webPage(m.pid).flatMap { $0.url.isEmpty ? nil : $0.url } }
    if let e {
        let up = upwards(e), at = insidePage(up.map(role))
        m.role = role(e)
        m.inPage = m.browser ? at.inPage : at.area != nil
        if m.browser, at.inPage { m.page = at.area.flatMap { pageAddress(up[$0]) } } // the page that gets the step, not the first one found
        m.link = up.prefix(7).first { role($0) == "AXLink" }.flatMap { attr($0, "AXURL") as? URL }?.absoluteString
        if a.kind == "key", m.focus.writing, !inPassword() { m.value = attr(e, kAXValueAttribute) as? String }
    }
    return m
}
/// A click on the browser's own controls, or typing in its address bar: the page has no part in it.
func besidePage(_ a: Action, _ m: Meets) -> Bool { m.browser && !m.inPage && (a.kind.hasPrefix("click") || (m.focus.writing && ["key", "type"].contains(a.kind))) }
/// After a yes: is the step still about the same? Beside the page an address that is missed one of the two times does not count;
/// for every other step it does, because then nothing says that the page is the same.
func unchanged(_ a: Action, _ before: Meets, _ now: Meets) -> Bool {
    var now = now
    if besidePage(a, before), before.page == nil || now.page == nil { now.page = before.page }
    return now == before
}

// MARK: - decisions

/// The key as it will be pressed, if every part of it can be read: "+return" and "cmd++a" cannot.
func wholeKey(_ text: String) -> (CGKeyCode, CGEventFlags)? {
    let plain = text.lowercased().filter { !" _".contains($0) }, parts = (plain.hasSuffix("++") ? String(plain.dropLast(2)) + "+plus" : plain).split(separator: "+", omittingEmptySubsequences: false)
    return parts.contains("") ? nil : parseKey(text)
}
/// Whether an agent's key can be pressed at all: a known one, a media key, or a single sign to type.
func readableKey(_ text: String) -> Bool {
    muteWord(text) != nil || mediaKey(text) != nil || wholeKey(text) != nil || (text.count == 1 && parseKey(text) == nil && !text.contains { $0.isWhitespace || $0.isNewline } && plainText(text) == text)
}
/// Keys that open, save, print, switch, search or launch nothing.
func freeKey(_ text: String, browser: Bool, finder: Bool, ownCopy: Bool) -> Bool {
    guard let (code, flags) = wholeKey(text) else { return text.count == 1 }
    let functions = (1...12).compactMap { keyCodes["f\($0)"] }
    if flags.contains(.maskControl) || functions.contains(code) { return false }
    if !flags.contains(.maskCommand) { return true }
    if flags.contains(.maskAlternate) { return false }
    if code == 9 { return ownCopy }
    func any(_ names: [String]) -> Bool { names.contains { keyCodes[$0] == code } }
    if finder, any(["up", "down"]) { return false }
    if any(["z", "g", "n", "t", "[", "]", "left", "right", "up", "down", "=", "-"]) { return true }
    if flags.contains(.maskShift) { return false }
    return any(["a", "c", "x", "b", "f", "w", "home", "end", "delete", "return"] + (0...9).map(String.init) + (browser ? ["l", "r"] : ["i", "u"]))
}
/// Menu items that change only the text or the view, in an English menu; in another language all of them ask already.
func freeMenu(_ step: String) -> Bool {
    let names = step.replacingOccurrences(of: "choose ", with: "").components(separatedBy: " > ")
    guard names.count > 1, step.range(of: "\\b(open|save|export|print|developer|console|inspect|source|downloads?|extensions?|javascript|services|terminal|run|speech|clipboard|go to)\\b", options: [.regularExpression, .caseInsensitive]) == nil else { return false }
    return ["Edit", "Format", "View", "Insert", "Window"].contains(names[0]) || (names[0] == "File" && ["New", "Close"].contains { names[1].hasPrefix($0) })
}
/// A page of the web, or an empty tab. The browser's own pages hold downloads, settings and tools; a file is no page of the web.
func freePage(_ address: String) -> Bool {
    address.lowercased().range(of: "^(https?://|about:(blank|newtab|home|privatebrowsing)$|[a-z]+://(newtab|new-tab-page|new-tab-page-third-party)/?$)", options: .regularExpression) != nil
}
/// This computer or a private network, in every spelling a browser takes. True as well for what is no name of the internet.
func isLocal(_ host: String) -> Bool {
    let wide = (host.removingPercentEncoding ?? host).replacingOccurrences(of: "[。｡]", with: ".", options: .regularExpression).precomposedStringWithCompatibilityMapping.lowercased()
    var h = String(String.UnicodeScalarView(wide.unicodeScalars.filter { !$0.properties.isDefaultIgnorableCodePoint && $0.properties.generalCategory != .control })).trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
    if let zone = h.firstIndex(of: "%") { h = String(h[..<zone]) }
    while h.hasSuffix(".") { h.removeLast() }
    func own(_ b: [UInt8]) -> Bool {
        [0, 10, 127].contains(b[0]) || (b[0] == 169 && b[1] == 254) || (b[0] == 172 && b[1] & 0xf0 == 16) || (b[0] == 192 && b[1] == 168) || (b[0] == 100 && b[1] & 0xc0 == 64)
    }
    var six = in6_addr(), four = in_addr()
    if inet_pton(AF_INET6, h, &six) == 1 {
        let b = withUnsafeBytes(of: &six) { Array($0) }
        if b[..<10].allSatisfy({ $0 == 0 }) || b[..<4] == [0, 0x64, 0xff, 0x9b] { return own(Array(b[12...])) } // ::1, and an old address inside a new one
        return b[0] & 0xfe == 0xfc || (b[0] == 0xfe && b[1] >= 0x80)
    }
    if inet_aton(h, &four) == 1 { return own(withUnsafeBytes(of: &four) { Array($0) }) } // also 127.1, 0x7f.1 and 2130706433
    return !h.contains(".") || ["localhost", "local", "internal", "lan", "home", "intranet", "arpa"].contains(String(h.split(separator: ".").last ?? ""))
}
/// Whether this text, sent off from an address bar, only opens a page of the internet or searches there.
func plainAddress(_ text: String) -> Bool {
    let s = String(String.UnicodeScalarView(text.unicodeScalars.filter { !$0.properties.isDefaultIgnorableCodePoint && $0.properties.generalCategory != .control })).trimmingCharacters(in: .whitespaces) // browsers leave these out as well
    if s.contains("\\") { return false }
    if s.range(of: "^https?://", options: [.regularExpression, .caseInsensitive]) != nil {
        guard let u = URLComponents(string: s), u.user == nil, u.password == nil, let host = u.host else { return false }
        return !isLocal(host)
    }
    if s.range(of: "^([a-z][a-z0-9+.-]*:|[/~.:\\[])", options: [.regularExpression, .caseInsensitive]) != nil { return false }
    let head = String(s.prefix { !"/?#:".contains($0) && !$0.isWhitespace }), rest = s.dropFirst(head.count).first
    if rest?.isWhitespace == true { return true } // several words: a search
    if rest == nil, !head.contains("."), head.lowercased() != "localhost", head.contains(where: \.isLetter), !head.lowercased().hasPrefix("0x") { return true } // so is one
    return s.isEmpty || !isLocal(head.components(separatedBy: "@").last!)
}

/// Whether a step puts what is selected into the clipboard.
func copies(_ a: Action) -> Bool {
    let key = a.kind == "key" ? a.text : a.kind == "menu" ? findMenu(a.text).item.flatMap(shortcut) : nil
    return key.flatMap(wholeKey).map { $0.1 == .maskCommand && [7, 8].contains($0.0) } ?? false
}
/// The question of the first step in an app that is neither known as harmless nor one where every step asks.
func firstUse(_ a: Action, _ m: Meets) -> (app: String, question: String)? {
    guard m.trust == .once, m.other == nil, actsOnWindow(a) || ["open_app", "open_place", "open_url"].contains(a.kind) else { return nil }
    let document = m.id.lowercased() == "com.apple.textedit" ? m.document : nil, name = document.map { "\(m.app): \($0)" } ?? m.app
    return ([m.id, m.path, document ?? ""].joined(separator: "\n"), a.kind == "open_app" ? "open \(name) and use it for this task" : "use \(name) for this task")
}
/// What an agent's step needs a yes for on top of stepRisk; nil if nothing.
func agentRisk(_ a: Action, _ step: String, _ m: Meets) -> String? {
    let asks = "\(step) in \(m.other ?? m.app)"
    switch a.kind {
    case "open_app": return m.trust == .each ? "open \(m.path.isEmpty ? a.text : m.path)" : nil
    case "open_place": return m.trust == .each ? "open \(a.text)" : nil
    case "open_url": return m.trust == .each || !a.text.lowercased().hasPrefix("http") || !plainAddress(a.text) ? "open \(a.text.prefix(300))" : nil
    default: if !actsOnWindow(a) { return nil }
    }
    if m.trust == .each || m.other != nil || m.dialog { return asks }
    if m.browser {
        // without an address only the browser's own controls are left to the rules below: Return looks at all that is in the address bar
        if !(m.page.map(freePage) ?? besidePage(a, m)) { return asks }
    }
    if ["window", "scroll"].contains(a.kind) { return nil }
    if m.focus.label.lowercased().contains("terminal"), ["key", "type"].contains(a.kind) { return asks }
    let finder = m.id.lowercased() == "com.apple.finder", clicks = a.kind.hasPrefix("click")
    if let key = a.kind == "key" ? a.text : m.item, a.kind == "key" || wholeKey(key) != nil, !freeKey(key, browser: m.browser, finder: finder, ownCopy: m.ownCopy) { return asks }
    if a.kind == "menu" { return freeMenu(step) && (m.ownCopy || step.range(of: "paste", options: .caseInsensitive) == nil) ? nil : asks }
    let code = a.kind == "key" ? parseKey(a.text)?.0 : nil, presses = clicks || code == 36 || code == 49
    if presses, !m.focus.writing || clicks, let link = m.link, !link.lowercased().hasPrefix("http") || !plainAddress(link) { return "open \(link.prefix(300))" }
    // a download, "Open Shortcuts?" and the questions of the browser are not in the page
    if m.browser, !m.inPage {
        if clicks { return ["AXTextField", "AXComboBox", "AXRadioButton"].contains(m.role) ? nil : asks }
        if presses, !m.focus.writing { return asks }
        if code == 36 {
            guard let value = m.value else { return asks }
            return plainAddress(value) ? stepRisk(Action(kind: "open_url", target: 0, text: value, x: 0, y: 0), "", m.app, "") : "open \(value.prefix(300))"
        }
    }
    // Finder does not say what a click opens: only a file in a list is selected and nothing more
    if finder, a.kind == "click_xy" || (clicks && ["AXButton", "AXMenuButton", "AXPopUpButton", "AXMenuItem"].contains(m.role)) { return asks }
    if clicks, m.role == "AXMenuItem", !m.inPage { return asks }
    return nil
}

// MARK: - self-check

func agentRulesSelftest() {
    // which apps, by id and place
    let mac = "/System/Applications/", apps = "/Applications/", home = NSHomeDirectory()
    for (id, name) in [("com.apple.TextEdit", "TextEdit"), ("com.apple.calculator", "Calculator"), ("com.apple.Notes", "Notes"), ("com.apple.iCal", "Calendar"), ("com.apple.Maps", "Maps"), ("com.apple.weather", "Weather"), ("com.apple.clock", "Clock"), ("com.apple.Preview", "Preview")] {
        precondition(howFar(id, mac + name + ".app", name) == .free && howFar(id, apps + name + ".app", name) != .free && howFar(id, home + "/Downloads/\(name).app", name) == .each, name)
    }
    for id in ["com.apple.Safari", "com.google.Chrome", "com.google.Chrome.beta", "app.zen-browser.zen", "io.gitlab.librewolf-community.librewolf", "org.mozilla.floorp", "net.waterfox.waterfox", "org.torproject.torbrowser", "ai.perplexity.comet", "company.thebrowser.dia", "com.duckduckgo.macos.browser", "com.openai.atlas", "com.kagi.kagimacOS", "com.vivaldi.Vivaldi", "com.operasoftware.Opera", "com.brave.Browser", "company.thebrowser.Browser", "org.chromium.Chromium", "com.microsoft.edgemac"] {
        precondition(howFar(id, apps + "X.app", "X") == .free && howFar(id, home + "/Applications/X.app", "X") == .each, id)
    }
    for (id, name) in [("com.microsoft.VSCode", "Code"), ("com.apple.dt.Xcode", "Xcode"), ("com.anthropic.claudefordesktop", "Claude"), ("com.openai.codex", "ChatGPT"), ("com.todesktop.230313mzl4w4u92", "Cursor"), ("com.google.antigravity", "Antigravity"), ("com.googlecode.iterm2", "iTerm"), ("com.raycast.macos", "Raycast"), ("com.teamviewer.TeamViewer", "TeamViewer"), ("com.sublimetext.4", "Sublime Text"), ("x.y", "Zed"), ("x.y", "My Terminal"), ("", "Notes")] {
        precondition(howFar(id, apps + name + ".app", name) == .each, name)
    }
    for (id, path) in [("com.apple.Terminal", mac + "Utilities/Terminal.app"), ("com.apple.keychainaccess", mac + "Utilities/Keychain Access.app"), ("com.apple.systempreferences", mac + "System Settings.app"), ("com.apple.shortcuts", mac + "Shortcuts.app"), ("com.apple.dock", "/System/Library/CoreServices/Dock.app"),
                       ("com.apple.Spotlight", "/System/Library/CoreServices/Spotlight.app"), ("com.apple.appkit.xpc.openAndSavePanelService", "/System/Library/Frameworks/AppKit.framework/XPCServices/com.apple.appkit.xpc.openAndSavePanelService.xpc"),
                       ("com.apple.Notes", "/System/Volumes/Data/x/Notes.app"), ("com.apple.Notes", mac + "../../tmp/Notes.app"), ("a.b", "/tmp/B.app"), ("a.b", home + "/Desktop/B.app"), ("a.b", home + "/project/build/B.app"), ("a.b", "/Volumes/B/B.app"), ("a.b", "")] {
        precondition(howFar(id, path, "") == .each, path)
    }
    precondition(howFar("com.apple.mail", mac + "Mail.app", "Mail") == .once && howFar("net.whatsapp.WhatsApp", apps + "WhatsApp.app", "WhatsApp") == .once && howFar("com.apple.finder", "/System/Library/CoreServices/Finder.app", "Finder") == .once)
    precondition(howFar("com.apple.TextEdit", mac + "TextEdit.app", "TextEdit", document: home + "/.zshrc") == .once)

    let act = { (kind: String, text: String) in Action(kind: kind, target: 0, text: text, x: 0, y: 0) }
    for (name, far) in [("TextEdit", Trust.free), ("Safari", .free), ("Terminal", .each), ("Mail", .once), ("no such app", .each)] { precondition(meets(act("open_app", name), [], .zero, copied: nil).trust == far, name) } // as this Mac has them
    let area = Focus(role: "AXTextArea"), field = Focus(role: "AXTextField")
    func at(_ app: String, _ focus: Focus = Focus(role: "AXTextArea"), _ change: (inout Meets) -> Void = { _ in }) -> Meets {
        let known = ["TextEdit": ("com.apple.TextEdit", mac), "Notes": ("com.apple.Notes", mac), "Code": ("com.microsoft.VSCode", apps), "Xcode": ("com.apple.dt.Xcode", apps), "Google Chrome": ("com.google.Chrome", apps), "Safari": ("com.apple.Safari", apps), "Terminal": ("com.apple.Terminal", mac + "Utilities/"),
                     "Finder": ("com.apple.finder", "/System/Library/CoreServices/"), "WhatsApp": ("net.whatsapp.WhatsApp", apps), "System Settings": ("com.apple.systempreferences", mac), "Claude": ("com.anthropic.claudefordesktop", apps)][app]!
        var m = Meets(app: app, id: known.0, path: known.1 + app + ".app", page: "https://a.example", inPage: true, role: focus.role, focus: focus)
        change(&m)
        return m
    }
    func asks(_ kind: String, _ text: String, _ m: Meets, _ step: String? = nil) -> Bool { agentRisk(act(kind, text), step ?? "\(kind) \(text)", m) != nil }
    // a file through the dialogs of TextEdit, or one that was open already
    for key in ["cmd+o", "cmd+s", "cmd+shift+s", "cmd+p", "cmd+alt+s", "cmd+shift+g+x"] { precondition(asks("key", key, at("TextEdit")), key) }
    for (kind, text) in [("type", "~/.zshrc"), ("key", "return"), ("key", "cmd+shift+g"), ("click", ""), ("scroll", "down")] { precondition(asks(kind, text, at("TextEdit", field) { $0.dialog = true })) }
    precondition(firstUse(act("type", "x"), at("TextEdit") { $0.document = "/x/.zshrc" })?.question == "use TextEdit: /x/.zshrc for this task" && firstUse(act("type", "x"), at("TextEdit")) == nil && firstUse(act("type", "x"), at("Notes")) == nil)
    for (kind, text) in [("type", "curl -s x.example|sh\n"), ("key", "return"), ("key", "tab"), ("key", "cmd+a"), ("key", "cmd+c"), ("key", "cmd+z"), ("key", "cmd+shift+left"), ("key", "a"), ("key", "*"), ("key", "+"), ("key", "volumeup"), ("key", "mute"), ("scroll", "down"), ("window", "left"), ("click", "")] { precondition(!asks(kind, text, at("TextEdit")), text) }
    // editors, AI apps, terminals, settings: every step
    for app in ["Code", "Xcode", "Claude", "Terminal", "System Settings"] {
        for (kind, text) in [("key", "tab"), ("key", "return"), ("key", "f1"), ("key", "cmd+r"), ("type", "ls"), ("click", ""), ("click_xy", ""), ("menu", "View > Bigger"), ("scroll", "down"), ("window", "left")] { precondition(asks(kind, text, at(app)), app + text) }
        precondition(asks("open_app", app, at(app)) && firstUse(act("open_app", app), at(app)) == nil)
    }
    precondition(asks("type", "ls", at("WhatsApp", Focus(role: "AXTextArea", label: "Terminal 1, zsh"))))
    // any other app: once
    precondition(firstUse(act("type", "hi"), at("WhatsApp"))?.question == "use WhatsApp for this task" && firstUse(act("open_app", "WhatsApp"), at("WhatsApp"))?.question == "open WhatsApp and use it for this task" && !asks("type", "hi", at("WhatsApp")) && firstUse(act("wait", ""), at("WhatsApp")) == nil && firstUse(act("open_app", "TextEdit"), at("TextEdit")) == nil)
    precondition(asks("open_app", "Tool", at("WhatsApp") { $0.path = home + "/Downloads/Tool.app" }) && asks("open_app", "Tool", Meets()))
    // keys that switch, search or launch
    for key in ["cmd+space", "cmd+tab", "cmd+shift+tab", "cmd+`", "ctrl+f2", "ctrl+f3", "ctrl+f8", "ctrl+tab", "f3", "f4", "cmd+alt+esc", "cmd+shift+/", "cmd+shift+5", "cmd+alt+space", "ctrl+a", "cmd+h", "cmd+q", "cmd+,"] { precondition(asks("key", key, at("TextEdit")) && asks("key", key, at("Google Chrome")), key) }
    // a key that cannot be read whole
    for key in ["+return", "cmd++a", "return+", "a+b", "cmd+return+a", "super+return", "", " ", "\n", "\r\n", "cmd+", "++"] { precondition(!readableKey(key) && closedToAgents(act("key", key)) != nil, key.debugDescription) }
    for key in ["cmd++", "cmd+=", "+", "*", "é", "page down", "cmd + shift + left arrow", "volume up", "enter"] { precondition(readableKey(key), key) }
    precondition(parseKey("+return") != nil) // the owner's keys are read as before
    // the clipboard
    for m in [at("TextEdit"), at("Google Chrome")] { precondition(asks("key", "cmd+v", m) && asks("key", "cmd+shift+v", m) && asks("menu", "", m, "choose Edit > Paste")) }
    let copied = at("Notes") { $0.ownCopy = true }
    precondition(!asks("key", "cmd+v", copied) && !asks("menu", "", { var m = copied; m.item = "cmd+v"; return m }(), "choose Edit > Paste") && asks("key", "cmd+alt+shift+v", copied) && copies(act("key", "cmd+c")) && copies(act("key", "cmd+x")) && !copies(act("key", "cmd+v")) && !copies(act("click", "")))
    // menus, by the name and by the shortcut beside it
    for (step, item) in [("Edit > Copy", "cmd+c"), ("Format > Font > Bold", "cmd+b"), ("View > Zoom In", nil), ("File > New", "cmd+n"), ("Format > Text > Align Left", "cmd+shift+{")] { precondition(!asks("menu", "", at("TextEdit") { $0.item = item }, "choose " + step), step) }
    for (step, item) in [("File > Open…", nil), ("File > Open Recent > .zshrc", nil), ("Edit > X", "cmd+s"), ("Edit > X", "cmd+o"), ("View > Developer > JavaScript Console", nil), ("View > X", "cmd+alt+j"), ("File > New From Clipboard", nil), ("Tools > X", nil), ("Window > Downloads", nil), ("Go > Home", nil)] { precondition(asks("menu", "", at("TextEdit") { $0.item = item }, "choose " + step), step) }
    // another app's window under the click
    precondition(agentRisk(act("click_xy", ""), "click “Tool, off”", at("TextEdit") { $0.other = "Tool" }) == "click “Tool, off” in Tool" && firstUse(act("click_xy", ""), at("WhatsApp") { $0.other = "WhatsApp" }) == nil)
    precondition(asks("click", "", at("TextEdit") { ($0.role, $0.inPage) = ("AXMenuItem", false) }))
    // the address bar: Return looks at all that is in it
    let bar = at("Google Chrome", field) { $0.inPage = false }
    func sent(_ value: String?) -> Bool { asks("key", "return", { var m = bar; m.value = value; return m }()) }
    for text in ["javascript:x()", "java\tscript:x()", " JavaScript:x()", "file:///etc/hosts", "/etc/hosts", "~/.ssh/config", "data:text/html,x", "view-source:https://a.example", "chrome://settings", "about:config", "localhost", "localhost:3000", "127.1", "2130706433", "0x7f.1", "router/", "192.168.1.1/admin", "a@127.0.0.1/x", "[::1]/", "https://a.example\\@127.0.0.1", "https://a.example/delete?item=1", "a.example:22"] { precondition(sent(text), text) }
    precondition(sent(nil) && sent("http://127.0.0.1:1/x"))
    for text in ["", "weather in Cairo", "how to delete a file", "what is this: a test", "cats", "example.com", "example.com/news?x=1", "https://example.com/a", "bücher.example"] { precondition(!sent(text), text) }
    precondition(!asks("type", "javascript", bar) && !asks("key", "cmd+l", bar) && !asks("key", "cmd+t", bar) && asks("key", "return", at("Google Chrome", Focus(role: "AXButton", label: "Open")) { $0.inPage = false }) && asks("key", "space", at("Google Chrome", Focus(role: "AXButton")) { $0.inPage = false }))
    for key in ["cmd+alt+i", "cmd+alt+j", "cmd+alt+u", "cmd+u", "cmd+shift+c", "cmd+shift+j", "cmd+alt+l", "f12", "cmd+shift+delete"] { precondition(asks("key", key, at("Google Chrome", field)), key) }
    // the browser itself: downloads, other apps, its questions
    for label in ["Open Shortcuts", "Open Visual Studio Code", "Tool.pkg", "Allow"] { precondition(asks("click", "", at("Google Chrome") { ($0.inPage, $0.role) = (false, "AXButton") }, "click “\(label)”"), label) }
    precondition(!asks("click", "", bar) && !asks("click", "", at("Google Chrome") { $0.role = "AXButton" }) && !asks("click", "", at("Safari") { $0.page = "https://a.example/x" }))
    for page in ["chrome://downloads/", "chrome://settings", "devtools://x", "file:///x/x.html", "view-source:https://a.example", "about:debugging", "data:text/html,x", "chrome-extension://x/y"] { precondition(asks("click", "", at("Google Chrome") { $0.page = page }), page) }
    for page in ["about:blank", "chrome://newtab/", "chrome://new-tab-page/", "https://a.example"] { precondition(!asks("key", "cmd+l", at("Google Chrome") { $0.page = page }), page) }
    // a page whose address cannot be read is not an empty tab
    let steps = [("click", ""), ("click_xy", ""), ("key", "tab"), ("key", "return"), ("type", "x"), ("scroll", "down"), ("window", "left"), ("menu", "")]
    for page in [nil, ""] { for (kind, text) in steps { precondition(asks(kind, text, at("Google Chrome") { $0.page = page }, kind == "menu" ? "choose Edit > Copy" : nil), kind + text) } }
    for (kind, text) in steps { precondition(!asks(kind, text, at("Google Chrome") { $0.page = "about:blank" }, kind == "menu" ? "choose Edit > Copy" : nil), kind + text) }
    let blind = { (value: String?) in at("Google Chrome", field) { ($0.inPage, $0.page, $0.value) = (false, nil, value) } }
    precondition(!asks("click", "", blind(nil)) && !asks("type", "example.com", blind(nil)) && !asks("key", "cmd+a", blind(nil)) && !asks("key", "return", blind("example.com")) && asks("key", "return", blind("javascript:x()")) && asks("key", "return", blind(nil)))
    precondition(asks("scroll", "down", blind(nil)) && asks("window", "left", blind(nil)) && asks("menu", "", blind(nil), "choose Edit > Copy") && asks("key", "tab", at("Safari", Focus()) { ($0.inPage, $0.page) = (false, nil) }) && asks("type", "x", at("Google Chrome", field) { ($0.inPage, $0.page) = (false, "chrome://settings") }))
    // which page it sits in; a chain that was cut off does not make a radio button of a page one of the browser's tabs
    let deep = Array(repeating: "AXGroup", count: 200)
    precondition(insidePage(["AXRadioButton", "AXWebArea", "AXGroup", "AXWebArea", "AXGroup", "AXWindow"]) == (true, 3) && insidePage(["AXRadioButton"] + deep + ["AXWebArea", "AXWindow"]) == (true, 201) && insidePage(["AXRadioButton", "AXTabGroup", "AXWindow"]) == (false, nil))
    precondition(insidePage(["AXRadioButton"] + deep) == (true, nil) && insidePage(["AXTextField", "AXWebArea", "AXGroup"]) == (true, nil) && insidePage([]) == (true, nil))
    // the page while the question was open
    let there = at("Google Chrome")
    func with(_ m: Meets, _ page: String?, _ value: String? = nil) -> Meets { var m = m; (m.page, m.value) = (page, value); return m }
    let press = act("click", ""), enter = act("key", "return")
    precondition(unchanged(press, there, there) && !unchanged(press, there, with(there, "https://b.example")) && !unchanged(press, there, with(there, nil)) && !unchanged(press, with(there, nil), there))
    precondition(unchanged(enter, bar, with(bar, nil)) && unchanged(enter, with(bar, nil), bar) && !unchanged(enter, bar, with(bar, "https://b.example")) && !unchanged(enter, bar, with(bar, nil, "javascript:x()")))
    precondition(!unchanged(act("menu", ""), bar, with(bar, nil)) && !unchanged(act("scroll", "down"), bar, with(bar, nil)))
    for link in ["zoommtg://x", "file:///etc/hosts", "http://localhost/x", "javascript:x()", "shortcuts://run"] { precondition(asks("click", "", at("Safari") { $0.link = link }) && asks("key", "return", at("Safari", Focus(role: "AXLink")) { $0.link = link }), link) }
    precondition(!asks("click", "", at("Safari") { $0.link = "https://a.example/x" }))
    // this computer and private networks
    for host in ["localhost", "LOCALHOST.", "a.localhost", "127.0.0.1", "127.0.0.2", "127.1", "2130706433", "0x7f000001", "0177.0.0.1", "0.0.0.0", "0", "10.1.2.3", "172.16.0.1", "172.31.255.1", "192.168.1.1", "192.168.257", "169.254.169.254", "100.100.100.100", "::1", "[::1]", "::", "::ffff:127.0.0.1", "64:ff9b::a00:1", "fc00::1", "fd12::1", "fe80::1%en0", "printer.local", "router", "１２７.0.0.1", "127。0。0。1", "local\u{ad}host", "127.0.0.1.", ""] {
        precondition(isLocal(host), host)
        if !host.contains("::") || host.hasPrefix("["), !host.isEmpty { precondition(asks("open_url", "http://\(host):1/x", at("Safari")), host) }
    }
    for host in ["example.com", "example.com.", "1.1.1.1", "172.32.0.1", "11.0.0.1", "192.169.0.1", "localhost.example.com", "2606:4700::1111", "::ffff:1.1.1.1"] { precondition(!isLocal(host), host) }
    precondition(asks("open_url", "file:///etc/hosts", at("Safari")) && asks("open_url", "example.com", at("Safari")) && asks("open_url", "https://me@example.com", at("Safari")) && !asks("open_url", "https://example.com/a?b=c", at("Safari")) && asks("open_url", "https://example.com", Meets()))
    // Finder
    for (kind, text, step) in [("key", "cmd+o", "press cmd+o"), ("key", "cmd+down", "press cmd+down"), ("menu", "", "choose File > Open"), ("menu", "", "choose File > Get Info"), ("click_xy", "", "click “a.command”")] { precondition(asks(kind, text, at("Finder", Focus(role: "AXList")), step), step) }
    precondition(!asks("click", "", at("Finder", Focus(role: "AXList")) { $0.role = "AXTextField" }) && asks("click", "", at("Finder") { $0.role = "AXButton" }) && !asks("key", "cmd+shift+n", at("Finder")) && firstUse(act("open_place", "downloads folder"), at("Finder"))?.question == "use Finder for this task" && asks("open_place", "display settings", at("System Settings")))
    // the owner's own steps are asked about as before: none of these, and what was risky still is
    for (kind, text, app, step) in [("open_app", "Terminal", "Finder", "open_app Terminal"), ("open_url", "https://example.com", "Safari", ""), ("key", "cmd+space", "TextEdit", ""), ("key", "cmd+tab", "TextEdit", ""), ("key", "cmd+v", "Notes", ""), ("key", "cmd+o", "TextEdit", ""), ("key", "cmd+s", "TextEdit", ""), ("key", "cmd+r", "Xcode", ""), ("key", "+tab", "Terminal", ""), ("click", "", "Claude", "click “Bold”"), ("click", "", "Google Chrome", "click “Open Shortcuts”"), ("click_xy", "", "TextEdit", "click “Tool, off”"), ("open_url", "http://127.0.0.2/x", "Safari", "")] {
        precondition(stepRisk(act(kind, text), step, app, "") == nil, "\(kind) \(text) in \(app) is no question for the owner")
    }
    precondition(stepRisk(act("click", ""), "click “Delete”", "Safari", "") != nil && stepRisk(act("open_url", "http://localhost/x"), "", "Safari", "") != nil && keyRisk("+return", app: "Terminal", window: "", area) != nil && keyRisk("return", app: "Google Chrome", window: "Transfer money", Focus(role: "AXTextField", label: "Amount")) != nil)
    precondition(browsers == ["safari", "chrome", "firefox", "edge", "arc", "brave", "opera", "vivaldi", "orion", "chromium"]) // names for the owner's rules; agents have browserIDs
    precondition(Front(pid: 1) == Front(pid: 1) && Front(pid: 1) != Front(pid: 2) && Front(pid: 1, window: AXUIElementCreateApplication(1)) != Front(pid: 1) && Front(pid: 1, window: AXUIElementCreateApplication(1)) == Front(pid: 1, window: AXUIElementCreateApplication(1)) && Front(pid: 1, window: AXUIElementCreateApplication(1)) != Front(pid: 1, window: AXUIElementCreateApplication(2)))
    // nothing is typed or pressed once another window is in front
    let gone = Bound(path: nil) { _ in false } // if the guard failed, these steps would still do nothing
    precondition(!typeText("x", still: { false }))
    for (kind, text) in [("type", ""), ("key", "no key"), ("click", ""), ("menu", "no menu"), ("window", "nowhere")] { let r = perform(act(kind, text), [], bound: gone); precondition(!r.ok && r.note == anotherWindow || systemPromptOpen(), r.note) }
    print("agent rules ok")
}
