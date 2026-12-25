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
                  "com.microsoft.edgemac", "company.thebrowser.browser", "com.brave.browser", "com.operasoftware.opera", "com.operasoftware.operagx", "com.vivaldi.vivaldi", "com.kagi.kagimacos",
                  "app.zen-browser.zen", "org.mozilla.librewolf", "io.gitlab.librewolf-community", "org.torproject.torbrowser", "com.duckduckgo.macos.browser", "net.waterfox.waterfox", "org.mozilla.floorp"]
/// An AI in them acts on what is typed: every step asks.
let aiBrowserIDs = ["com.openai.atlas", "ai.perplexity.comet", "company.thebrowser.dia"]
func isBrowser(_ id: String) -> Bool { (browserIDs + aiBrowserIDs).contains { id.lowercased() == $0 || id.lowercased().hasPrefix($0 + ".") } }
/// What runs what it is given: parts of bundle ids and names.
let powerful = ["terminal", "iterm", "warp", "ghostty", "kitty", "alacritty", "wezterm", "tabby", "termius", "ssh", "spotlight", "raycast", "alfred", "launch", "quicksilver", "missioncontrol", "siri", "script", "shortcuts", "automator",
                "keyboardmaestro", "bettertouchtool", "hammerspoon", "macro", "clicker", "systempreferences", "system settings", "vscode", "visual-studio", "visual studio", "vscodium", "xcode", "com.apple.dt.", "jetbrains", "android.studio", "sublime", "panic.nova",
                "bbedit", "textmate", "coteditor", "eclipse", "netbeans", "emacs", "macvim", "arduino", "jupyter", "rstudio", "godot", "unity", "blender", "roblox", "playground", "instruments", "sequel", "tableplus", "dbeaver", "postico", "pgadmin",
                "mysql", "mongodb", "redis", "sqlite", "anthropic", "claude", "openai", "chatgpt", "codex", "cursor", "todesktop", "windsurf", "antigravity", "copilot", "gemini", "perplexity", "ollama", "lmstudio", "lm studio", "grok", "mistral", "deepseek",
                "teamviewer", "anydesk", "rustdesk", "screensharing", "screencontinuity", "remotedesktop", "remote desktop", "microsoft.rdc", "vnc", "parsec", "nomachine", "parallels", "virtualbox", "vmware", "docker", "cyberduck", "filezilla", "transmit",
                "forklift", "path finder", "commander", "wallet", "exodus", "binance", "coinbase", "metamask", "ledger", "trezor", "electrum", "monero", "bitcoin", "ethereum", "unstoppable", "etcher", "imager", "ventoy", "diskmaker",
                "mamp", "xampp", "orbstack", "podman", "rancher", "kiro", "trae", "voideditor", "positron", "mathematica", "wolfram", "matlab", "devin", "postman", "gitkraken", "waveterm", "contour", "cool-retro-term", "black box", "blackbox", "karabiner", "streamdeck", "stream deck", "com.apple.appstore"]
/// Stands for the path of a file in the window that could not be read.
let unreadable = "?"

/// By bundle id and place, not by a name anyone can give. document: the file in the window in front.
func howFar(_ id: String, _ path: String, _ name: String, document: String? = nil) -> Trust {
    let low = id.lowercased(), apple = ["/System/Applications/", "/System/Library/CoreServices/", "/System/Cryptexes/App/System/Applications/", "/System/Volumes/Preboot/Cryptexes/App/System/Applications/"].contains { path.hasPrefix($0) }
    guard !low.isEmpty, path.hasSuffix(".app"), !path.contains("/../"), apple || path.hasPrefix("/Applications/") else { return .each }
    if low == "com.apple.finder", apple { return .once }
    if path.hasPrefix("/System/Applications/Utilities/") || path.hasPrefix("/System/Library/") { return .each }
    // TextEdit saves by itself what is typed: a file that was open already, ~/.zshrc for example, is not a new note
    if freeApps.contains(low), apple { return low == "com.apple.textedit" && document == unreadable ? .each : low == "com.apple.textedit" && document != nil ? .once : .free }
    if isBrowser(low) { return aiBrowserIDs.contains(low) || aiBrowserIDs.contains { low.hasPrefix($0 + ".") } ? .each : .free }
    return powerful.contains { low.contains($0) || name.lowercased().contains($0) } || named(name, terminals + ["utm", "zed", "void", "nova", "atom", "vim", "apps", "wave", "st", "rio"]) ? .each : .once
}

// MARK: - what a step meets

/// The window that has the keyboard, by itself and not by its name.
struct Front: Equatable {
    var pid: pid_t = 0, window: AXUIElement?
    static func == (a: Front, b: Front) -> Bool { a.pid == b.pid && (a.window == nil ? b.window == nil : b.window.map { CFEqual(a.window!, $0) } ?? false) }
    static var now: Front { let pid = keyboardPid(); return Front(pid: pid, window: attr(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute).map { $0 as! AXUIElement }) }
}
/// Goes along into an agent's step, so that it reaches what was checked. still: is it all as it was, also what is at that point, and has nobody pressed Stop?
/// menu: the item that was judged, by its real path and its shortcut. wrote: gets every letter that is really typed.
struct Bound { var path: String?; var menu: (step: String, key: String?)?; var wrote: (Character) -> Void = { _ in }; let still: (CGPoint?) -> Bool }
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
    /// The addresses of the frames in the page around the part that gets the step, the outer ones first.
    var frames: [String] = []
    /// What is clicked, or has the keyboard: is it in the page, its role, and where it leads if it is a link.
    var inPage = false, role = "", link: String?
    var focus = Focus()
    /// The whole text of the address bar, for Return.
    var value: String?
    /// The keyboard is in a field that says it is for a search.
    var search = false
    /// A menu is open over the window.
    var menuOpen = false
    /// The step would take away something that this task did not write into this field, or the field does not say.
    var foreign = false
    /// The tab or window that cmd+w closes was opened by this task.
    var mine = false
    /// The host of the page, with those of the frames, and that of the address this step leads to, is out on the internet.
    var pageOut = false, goalOut = false
    /// The shortcut of a menu item, and whether the menu bar it is in is proven to be English.
    var item: String?, english = false
    /// The clipboard holds what this task copied.
    var ownCopy = false
    var browser: Bool { isBrowser(id) }
    var trust: Trust { howFar(id, path, app, document: document) }
    var textEdit: Bool { id.lowercased() == "com.apple.textedit" }
    /// The app and the site, as Vesper read them, for the question.
    var place: String { (other ?? app).prefix(40) + (site.isEmpty ? "" : " · " + site) }
    /// The host of the page, and beside it those of the frames, each once.
    var hosts: [String] {
        var all: [String] = []
        for a in (page.map { [$0] } ?? []) + frames {
            let host = a.lowercased().hasPrefix(nobody) ? "a part of the page without an address" : URL(string: a)?.host?.lowercased() ?? String(a.prefix(60))
            if !all.contains(host) { all.append(host) }
        }
        return all
    }
    /// The question holds 200 characters of the place: with many frames each gets less, so that the last one is still there.
    var site: String { hosts.map { endOf($0, min(70, max(10, 150 / hosts.count - 3))) }.joined(separator: " · ") }
    func out(_ known: Hosts) -> Bool { page.map { ([$0] + frames).allSatisfy(known.out) } ?? false }
}

/// The end of a host says whose it is: a long one loses its start.
func endOf(_ host: String, _ most: Int = 70) -> String { host.count > most ? "…" + host.suffix(most - 1) : host }
/// An address for a question. Whom a long one belongs to can stand far behind: https://a.example…@b.example
func shownAddress(_ address: String) -> String { (address.count > 300 ? (URLComponents(string: address)?.host).map { endOf($0) + ": " } ?? "" : "") + address.prefix(300) }

/// What does something in a window. Opening, drawing, waiting and reading do not.
func actsOnWindow(_ a: Action) -> Bool { touchesWindow(a) && !(a.kind == "key" && (muteWord(a.text) != nil || mediaKey(a.text) != nil)) || ["window", "scroll"].contains(a.kind) }

/// Where `open -a` finds an app, without links.
func appPath(_ name: String) -> String? { NSWorkspace.shared.fullPath(forApplication: name).map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path } }

private func pid(_ e: AXUIElement) -> pid_t { var p: pid_t = 0; AXUIElementGetPid(e, &p); return p }
private func role(_ e: AXUIElement) -> String { attr(e, kAXRoleAttribute) as? String ?? "" }
/// e and what it sits in, up to the app: a page can have windows of its own in it, its dialogs. The limit is only there for a circle.
private func upwards(_ e: AXUIElement) -> [AXUIElement] {
    var all = [e]
    while all.count < 1000, role(all.last!) != kAXApplicationRole, let p = attr(all.last!, kAXParentAttribute) { all.append(p as! AXUIElement) }
    return all
}
/// The roles from e up to its app, for the log.
func trail(_ e: AXUIElement?) -> String { e.map { upwards($0).map { role($0).isEmpty ? "?" : role($0) }.suffix(40).joined(separator: " < ") } ?? "nothing" }
/// From the roles of upwards(): the outermost page around it. A chain that does not end at a window of the app may have left one out: in a page, but no telling which.
func insidePage(_ roles: [String]) -> (inPage: Bool, area: Int?) {
    let whole = roles.suffix(2) == [kAXWindowRole, kAXApplicationRole], area = roles.lastIndex(of: "AXWebArea")
    return (area != nil || !whole, whole ? area : nil)
}
/// What a page writes into an address itself is of no site.
let nobody = "data:"
/// Whose an address is: what a page keeps in the browser is of the site named behind "blob:".
func siteAddress(_ address: String) -> String {
    guard let blob = address.range(of: "^blob:", options: [.regularExpression, .caseInsensitive]) else { return address }
    let rest = String(address[blob.upperBound...])
    return rest.lowercased().hasPrefix("http") ? rest : nobody
}
/// From the addresses of the pages around a part, the inner ones first: those of the frames in the page, the outer ones first. An empty frame is written by what is around it.
func frameAddresses(_ pages: [String?]) -> [String] {
    pages.dropLast().reversed().map { $0.map(siteAddress) ?? unreadable }.filter { $0.range(of: "^about:(blank|srcdoc)", options: [.regularExpression, .caseInsensitive]) == nil }
}
/// The part of an open menu under a click can be the words or the picture of its item.
func inMenu(_ roles: [String]) -> Bool { roles.prefix(5).contains { ["AXMenuItem", "AXMenu"].contains($0) } }
/// The link a press lands on, from the roles of upwards(). A button inside a link is a button.
func linkPlace(_ roles: [String]) -> Int? {
    roles.prefix(7).firstIndex { ["AXLink", "AXButton", "AXMenuButton", "AXPopUpButton", "AXCheckBox", "AXRadioButton"].contains($0) }.flatMap { roles[$0] == "AXLink" ? $0 : nil }
}
/// A browser presses what lies in the middle of a link. Three levels deep; more than 60 parts count as one.
private func holdsButton(_ link: AXUIElement) -> Bool {
    var level = [link], seen = 0
    for _ in 0..<3 {
        level = level.flatMap { attr($0, kAXChildrenAttribute) as? [AXUIElement] ?? [] }
        seen += level.count
        if seen > 60 || level.contains(where: { ["AXButton", "AXMenuButton", "AXPopUpButton", "AXCheckBox"].contains(role($0)) }) { return true }
    }
    return false
}
/// A text can have links in it that are no parts of its own: where the one at that point leads.
private func linkInText(_ e: AXUIElement, _ p: CGPoint) -> String? {
    var p = p, range: CFTypeRef?, text: CFTypeRef?
    guard let at = AXValueCreate(.cgPoint, &p), AXUIElementCopyParameterizedAttributeValue(e, kAXRangeForPositionParameterizedAttribute as CFString, at, &range) == .success, let range,
          AXUIElementCopyParameterizedAttributeValue(e, kAXAttributedStringForRangeParameterizedAttribute as CFString, range, &text) == .success,
          let s = text as? NSAttributedString, s.length > 0, let link = s.attribute(.init("AXLink"), at: 0, effectiveRange: nil) else { return nil }
    return CFGetTypeID(link as CFTypeRef) == AXUIElementGetTypeID() ? (attr(link as! AXUIElement, "AXURL") as? URL)?.absoluteString ?? unreadable : unreadable
}
/// Vivaldi draws its own window as a page; it does not count.
let vivaldi = "chrome-extension://mpognobbkildjkofajifpdfhcoklimli/"
private func pageAddress(_ area: AXUIElement) -> String? {
    for _ in 0..<4 { // a busy browser misses one now and then
        if let url = (attr(area, "AXURL") as? URL)?.absoluteString ?? attr(area, "AXURL") as? String, !url.isEmpty { return url }
        usleep(50_000)
    }
    return nil
}
/// Safari can be a moment late with the parts of its page.
func awaitPage(_ stop: () -> Bool = { false }) {
    let until = Date().addingTimeInterval(browserInFront() ? 1 : 0)
    while Date() < until, webArea().flatMap({ attr($0, kAXChildrenAttribute) as? [AXUIElement] })?.isEmpty != false, !stop() { usleep(50_000) }
}
func browserInFront() -> Bool { isBrowser(NSRunningApplication(processIdentifier: keyboardPid())?.bundleIdentifier ?? "") }
/// Whether the browser says what has the keyboard, and the address of the page it is in.
func keyboardKnown() -> Bool {
    guard let e = keyboardField() else { return false }
    let up = upwards(e), at = insidePage(up.map(role))
    return !at.inPage || at.area.flatMap { pageAddress(up[$0]) } != nil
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
/// Menus of any app lie on a level of their own.
private func isMenuOpen() -> Bool {
    showsMenu(CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]])
}
/// Without a list, or with an empty one, nothing tells: then it counts as open and Vesper asks.
func showsMenu(_ windows: [[String: Any]]?) -> Bool {
    guard let windows, !windows.isEmpty else { return true }
    return windows.contains { $0[kCGWindowLayer as String] as? Int == Int(CGWindowLevelForKey(.popUpMenuWindow)) }
}
/// Seconds until a menu is in the list of windows after the step that opens it. shortcut: a guess, change it to what `owner menutime` measures on GitHub.
let menuTime = 0.5
/// Whether a menu is open. Before `until` a no is only believed when it is said again after that.
func menuShows(until: Date, _ look: () -> Bool) -> Bool {
    while true {
        let last = Date() >= until
        if look() { return true }
        if last { return false }
        usleep(20_000)
    }
}
/// A step that may open a menu: a click that is not into a text, and keys that press what has the keyboard or go to the menus.
func mayOpenMenu(_ a: Action, _ m: Meets) -> Bool {
    if a.kind.hasPrefix("click") { return !["AXTextField", "AXTextArea"].contains(m.role) }
    guard a.kind == "key", let (code, flags) = wholeKey(a.text) else { return false }
    if !flags.contains(.maskCommand), ["left", "right", "up", "down"].contains(where: { keyCodes[$0] == code }) { return true } // in a menu they open the next one
    return flags.contains(.maskControl) || (1...12).contains { keyCodes["f\($0)"] == code } || (!m.focus.writing && !flags.contains(.maskCommand))
}
/// nil: no file. The address of one that cannot be read is no answer.
private func openFile(_ app: AXUIElement) -> String? {
    guard let window = attr(app, kAXFocusedWindowAttribute) else { return nil }
    var v: CFTypeRef?
    switch AXUIElementCopyAttributeValue(window as! AXUIElement, kAXDocumentAttribute as CFString, &v) {
    case .success: let text = v as? String ?? ""; return text.isEmpty ? unreadable : URL(string: text)?.path ?? text
    case .noValue, .attributeUnsupported: return nil
    default: return unreadable
    }
}

// MARK: - what is the task's own

func contains(_ list: [AXUIElement], _ e: AXUIElement?) -> Bool { e.map { e in list.contains { CFEqual($0, e) } } ?? false }

/// Where the pieces a task typed stand in a text. One that is there more often than it was typed may be the owner's: it is lost.
func ownPlaces(_ pieces: [String], _ text: NSString) -> (own: IndexSet, lost: [String]) {
    var own = IndexSet(), lost: [String] = []
    for (piece, times) in Dictionary(pieces.map { ($0, 1) }, uniquingKeysWith: +).sorted(by: { ($0.key.utf16.count, $0.key) > ($1.key.utf16.count, $1.key) }) {
        var found: [Range<Int>] = [], from = 0
        while found.count <= times {
            let r = text.range(of: piece, options: .literal, range: NSRange(location: from, length: text.length - from))
            if r.length == 0 { break }
            if !own.contains(integersIn: r.location..<NSMaxRange(r)) { found.append(r.location..<NSMaxRange(r)) }
            from = r.location + 1
        }
        if found.isEmpty || found.count > times { lost += Array(repeating: piece, count: times) } else { found.forEach { own.insert(integersIn: $0) } }
    }
    return (own, lost)
}
/// Also what stands for a picture or another object.
private func blank(_ c: unichar) -> Bool { c == 0xfffc || UnicodeScalar(c).map(CharacterSet.whitespacesAndNewlines.contains) ?? false }
/// Whether all of it was typed by the task, and is more than blank; spaces around that do not count, a picture does.
func isOwn(_ r: NSRange, _ text: NSString, _ pieces: [String]) -> Bool {
    let own = ownPlaces(pieces, text).own, all = r.location..<NSMaxRange(r)
    return all.contains { own.contains($0) && !blank(text.character(at: $0)) } && all.allSatisfy { let c = text.character(at: $0); return c != 0xfffc && (own.contains($0) || blank(c)) }
}
/// The pieces after something was taken out of the text, and something typed there.
func pieces(_ before: [String], _ text: NSString, without gone: NSRange, typed: String) -> [String] {
    let (own, lost) = ownPlaces(before, text)
    var all = lost, now: [unichar] = []
    for i in 0...text.length {
        if i == gone.location { now += Array(typed.utf16) }
        if i < text.length, NSLocationInRange(i, gone) { continue }
        if i < text.length, own.contains(i) { now.append(text.character(at: i)) } else if !now.isEmpty { all.append(String(utf16CodeUnits: now, count: now.count)); now = [] }
    }
    return all
}
/// Cut, undo, redo and the delete keys.
func takesAway(_ key: (CGKeyCode, CGEventFlags)) -> Bool { [51, 117].contains(key.0) || (key.1.contains(.maskCommand) && [6, 7].contains(key.0)) }
/// Keys that select, and those that leave a selection as it is.
func selects(_ key: (CGKeyCode, CGEventFlags)) -> Bool { key == (0, .maskCommand) || (key.1.contains(.maskShift) && [123, 124, 125, 126, 115, 119, 116, 121].contains(key.0)) }
private func keepsSelection(_ key: (CGKeyCode, CGEventFlags)) -> Bool { key.1 == .maskCommand && [8, 11, 34, 32].contains(key.0) } // copy, bold, italic, underlined
/// What such a key can change, rather too much than too little; nil: no telling.
func reach(_ key: (CGKeyCode, CGEventFlags), _ text: NSString, _ selected: NSRange) -> NSRange? {
    let (code, flags) = key
    if code == 6 { return NSRange(location: 0, length: text.length) }
    if code == 7 || selected.length > 0 { return selected }
    let back = code == 51, at = selected.location, end = back ? 0 : text.length
    if at == end { return selected }
    func next(_ i: Int) -> unichar { text.character(at: back ? i - 1 : i) }
    var i = at
    func go(_ on: (unichar) -> Bool) { while i != end, on(next(i)) { i += back ? -1 : 1 } }
    switch flags.subtracting(.maskShift) {
    case []: return text.rangeOfComposedCharacterSequence(at: back ? at - 1 : at)
    case .maskAlternate: go { UnicodeScalar($0).map { !CharacterSet.alphanumerics.contains($0) } ?? false }; go { !blank($0) }
    case .maskCommand: go { $0 != 10 }
    default: return nil
    }
    return NSRange(location: min(i, at), length: abs(i - at))
}
/// The text of a field and what is selected in it. A line break typed with shift is another sign in some apps.
private func reading(_ e: AXUIElement) -> (text: NSString, selected: NSRange)? {
    guard let text = attr(e, kAXValueAttribute) as? String, let range = attr(e, kAXSelectedTextRangeAttribute) else { return nil }
    var r = CFRange()
    let plain = text.replacingOccurrences(of: "\u{2028}", with: "\n") as NSString
    guard CFGetTypeID(range) == AXValueGetTypeID(), AXValueGetValue(range as! AXValue, .cfRange, &r), r.location >= 0, r.length >= 0, r.location <= plain.length, r.length <= plain.length - r.location else { return nil }
    return (plain, NSRange(location: r.location, length: r.length))
}
/// Whether the step would take away something in this field that the task did not write.
private func takesForeign(_ e: AXUIElement, _ key: (CGKeyCode, CGEventFlags)?, _ task: Agents.Task) -> Bool {
    let away = key.map(takesAway) ?? false, mine = task.typed(in: e)
    func allowed() -> Bool {
        guard let (text, selected) = reading(e) else {
            if away || task.selecting || !selectedText().isEmpty { return false }
            if let range = attr(e, kAXSelectedTextRangeAttribute) { var r = CFRange(); return AXValueGetValue(range as! AXValue, .cfRange, &r) && r.length == 0 }
            var length: CFTypeRef? // a selected picture has no text
            guard let range = attr(e, "AXSelectedTextMarkerRange"), AXUIElementCopyParameterizedAttributeValue(e, "AXLengthForTextMarkerRange" as CFString, range, &length) == .success else { return false }
            return length as? Int == 0
        }
        if task.selecting, selected.length == 0, text.length > 0 { return false } // the app does not say what its keys selected
        if !away, selected.length == 0 { return true }
        // the title of what the task has just made, all of it: "New Event"
        if let before = task.made, !contains(before, e), let w = attr(e, kAXWindowAttribute), !contains(before, (w as! AXUIElement)), selected.length == text.length, !(0..<text.length).allSatisfy({ blank(text.character(at: $0)) }) { return true }
        return (away ? key.flatMap { reach($0, text, selected) } : selected).map { isOwn($0, text, mine) } ?? false
    }
    let until = Date().addingTimeInterval(mine.isEmpty && !task.selecting ? 0 : 0.3) // what was typed last may not be there yet
    while !allowed() { if Date() >= until { return true }; usleep(30_000) }
    return false
}

/// What such a question to an app gave; nil: no answer, which is not the same as none.
private func list(_ r: AXError, _ v: CFTypeRef?) -> [AXUIElement]? { r == .success ? v as? [AXUIElement] ?? [] : [.noValue, .attributeUnsupported].contains(r) ? [] : nil }
/// The windows of the app in front, and the tabs of its front one; nil: the app did not answer, or there are too many parts to tell.
private struct Places {
    var window: AXUIElement?, windows: [AXUIElement]?, tabs: [AXUIElement]? = [], tab: AXUIElement?
    init(_ app: AXUIElement = AXUIElementCreateApplication(keyboardPid())) {
        func ask(_ e: AXUIElement, _ name: String) -> (value: CFTypeRef?, list: [AXUIElement]?) {
            var v: CFTypeRef?
            let r = AXUIElementCopyAttributeValue(e, name as CFString, &v)
            return (v, list(r, v))
        }
        let front = ask(app, kAXFocusedWindowAttribute)
        window = front.value.map { $0 as! AXUIElement }
        windows = ask(app, kAXWindowsAttribute).list
        if front.list == nil { tabs = nil }
        var queue = window.map { [$0] } ?? [], next = 0
        let limit = Date().addingTimeInterval(0.3)
        while next < queue.count {
            if next > 600 || Date() > limit { (tabs, tab) = (nil, nil); return }
            let e = queue[next]
            next += 1
            if role(e) == "AXWebArea" { continue }
            let kind = ask(e, kAXSubroleAttribute)
            if kind.value as? String == "AXTabButton" {
                tabs!.append(e)
                if attr(e, kAXValueAttribute) as? Int == 1 { tab = e }
            } else {
                guard kind.list != nil, let parts = ask(e, kAXChildrenAttribute).list else { (tabs, tab) = (nil, nil); return }
                queue += parts
            }
        }
    }
    /// All the windows but the front one: "New Event" comes up in that.
    var others: [AXUIElement]? { windows.map { all in all.filter { w in window.map { !CFEqual($0, w) } ?? true } } }
    func opened(by task: Agents.Task) -> Bool { contains(task.opened, tab) || (tabs.map { $0.count < 2 } ?? false && contains(task.opened, window)) }
}
private func opensNew(_ key: (CGKeyCode, CGEventFlags)?) -> Bool { key.map { [45, 17].contains($0.0) && $0.1 == .maskCommand } ?? false }

extension Agents.Task {
    func typed(in e: AXUIElement) -> [String] { own.first { CFEqual($0.field, e) }?.pieces ?? [] }
    /// Does a step in a window, and keeps what of it is the task's own: what it typed where, what it opened.
    func doing(_ a: Action, _ m: Meets, _ field: AXUIElement?, _ work: (_ wrote: @escaping (Character) -> Void) -> (ok: Bool, note: String)) -> (ok: Bool, note: String) {
        if a.kind.hasPrefix("open_") { made = nil } // the text in front is the owner's from here on
        guard actsOnWindow(a) else { return work { _ in } }
        let key = menuKey(a, m).flatMap(wholeKey), changes = m.focus.writing && ["type", "key", "menu"].contains(a.kind)
        let before = changes ? field.flatMap(reading) : nil, places = opensNew(key) ? Places() : nil
        var wrote = ""
        let r = work { wrote.append($0) }
        if mayOpenMenu(a, m) { menuUntil = Date().addingTimeInterval(menuTime) }
        justTyped = a.kind == "type" && !wrote.isEmpty ? wrote : nil
        // what was there before is not new: that field, and every other window. Nothing known of them: no telling
        made = r.ok && key?.0 == 45 && opensNew(key) ? field.flatMap { f in places?.others.map { [f] + $0 } } : nil
        if !["scroll", "window"].contains(a.kind) { selecting = key.map { selects($0) || (selecting && keepsSelection($0)) } ?? false }
        if changes, let field, !wrote.isEmpty || key.map(takesAway) == true {
            var now = typed(in: field)
            if key?.0 == 6 { now = [] } // undone or redone: no telling what is left of it
            else if let (text, selected) = before { now = pieces(now, text, without: key.flatMap { takesAway($0) ? reach($0, text, selected) : nil } ?? selected, typed: wrote) }
            else if !wrote.isEmpty { now.append(wrote) }
            own.removeAll { CFEqual($0.field, field) }
            own.append((field, now))
        }
        if let places, r.ok {
            let until = Date().addingTimeInterval(0.5)
            var last: AXUIElement?
            while Date() < until { // twice the same, and not one that was there before
                usleep(50_000)
                let now = Places()
                var new = now.window.flatMap { w in places.windows.map { contains($0, w) } ?? true ? nil : w }
                if new == nil, let old = places.tabs, let tab = now.tab, !contains(old, tab) {
                    // Safari shows no tabs while there is only one: then the second of the two is the new one
                    if !old.isEmpty || (now.tabs?.count == 2 && CFEqual(now.tabs![1], tab)) { new = tab }
                }
                if let new, last.map({ CFEqual($0, new) }) == true { opened.append(new); break }
                last = new
            }
        }
        return r
    }
}

/// "cmd+shift+s", as the menu shows it beside the item; it is the same in every language.
func shortcut(_ item: AXUIElement) -> String? {
    guard let sign = attr(item, kAXMenuItemCmdCharAttribute) as? String, !sign.isEmpty else { return nil }
    let held = attr(item, kAXMenuItemCmdModifiersAttribute) as? Int ?? 0
    return (held & 8 == 0 ? "cmd+" : "") + (held & 4 != 0 ? "ctrl+" : "") + (held & 2 != 0 ? "alt+" : "") + (held & 1 != 0 ? "shift+" : "") + sign.lowercased()
}

/// Whether the address bar has what was just typed: a browser may complete it, and takes a moment to show it.
func holds(_ value: String, _ typed: String?) -> Bool { typed.map { value.range(of: $0.trimmingCharacters(in: .whitespaces), options: .caseInsensitive) != nil || $0.allSatisfy(\.isWhitespace) } ?? true }
private func settled(_ bar: AXUIElement, _ typed: String?) -> String? {
    var before: String?
    let until = Date().addingTimeInterval(0.8)
    while Date() < until {
        let now = attr(bar, kAXValueAttribute) as? String
        if let now, now == before, holds(now, typed) { return now }
        before = now
        usleep(40_000)
    }
    return nil
}

func meets(_ a: Action, _ elements: [Element], _ corner: CGPoint, _ task: Agents.Task) -> Meets {
    var m = Meets()
    func opens(_ url: URL?) {
        guard let url = url?.resolvingSymlinksInPath() else { return }
        (m.path, m.id, m.app) = (url.path, Bundle(url: url)?.bundleIdentifier ?? "", url.deletingPathExtension().lastPathComponent)
    }
    switch a.kind {
    case "open_app": opens(appPath(a.text).map { URL(fileURLWithPath: $0) }); return m
    case "open_place": opens(NSWorkspace.shared.urlForApplication(withBundleIdentifier: place(a.text)?.key == "" ? "com.apple.systempreferences" : "com.apple.finder")); return m
    case "open_url":
        opens(URL(string: a.text).flatMap { NSWorkspace.shared.urlForApplication(toOpen: $0) })
        (m.page, m.goalOut) = (a.text, task.hosts.out(a.text))
        return m
    default: if !actsOnWindow(a) { return m }
    }
    // first, so that the keyboard's place is read after it: a menu takes it
    m.menuOpen = menuShows(until: a.kind == "type" || a.kind.hasPrefix("click") || (a.kind == "key" && !moves(a.text)) ? task.menuUntil : .distantPast, isMenuOpen)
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
    if m.textEdit { m.document = openFile(front) }
    m.focus = focus()
    m.ownCopy = task.copied == NSPasteboard.general.changeCount
    if a.kind == "menu" { (m.item, m.english) = (findMenu(a.text, agent: true).item.flatMap(shortcut), isEnglish(menuTitles())) }
    if m.browser { m.page = webPage(m.pid).flatMap { $0.url.isEmpty || $0.url.hasPrefix(vivaldi) ? nil : siteAddress($0.url) } }
    if let e {
        let up = upwards(e)
        var roles = up.map(role)
        if m.id.lowercased().hasPrefix("com.vivaldi."), let own = roles.lastIndex(of: "AXWebArea"), pageAddress(up[own])?.hasPrefix(vivaldi) == true { roles[own] = "AXGroup" }
        let at = insidePage(roles)
        m.role = roles[0]
        m.inPage = m.browser ? at.inPage : at.area != nil
        if m.browser, at.inPage { // the page that gets the step, not the first one found
            m.page = at.area.flatMap { pageAddress(up[$0]).map(siteAddress) }
            if at.area != nil { m.frames = frameAddresses(roles.indices.filter { roles[$0] == "AXWebArea" }.map { pageAddress(up[$0]) }) }
        }
        if let n = linkPlace(roles), n > 0 || !holdsButton(e) { m.link = (attr(up[n], "AXURL") as? URL)?.absoluteString ?? unreadable }
        if m.role == "AXTextArea", !m.browser, a.kind.hasPrefix("click"), m.link == nil {
            m.link = (a.kind == "click" ? frame(e).map { CGPoint(x: $0.midX, y: $0.midY) } : CGPoint(x: CGFloat(a.x) + corner.x, y: CGFloat(a.y) + corner.y)).flatMap { linkInText(e, $0) }
        }
        if !m.inPage, inMenu(roles) { m.role = "AXMenuItem" }
        m.search = attr(e, kAXSubroleAttribute) as? String == kAXSearchFieldSubrole
        let key = menuKey(a, m).flatMap(wholeKey)
        if m.browser, !m.inPage, a.kind == "key", key?.0 == 36, m.focus.writing, !inPassword() { m.value = settled(e, task.justTyped) }
        if m.focus.writing, a.kind == "type" || a.kind == "menu" || (a.kind == "key" && !moves(a.text, tab: false)) { m.foreign = takesForeign(e, key, task) }
    }
    if let key = menuKey(a, m).flatMap(wholeKey), key.0 == 13, key.1 == .maskCommand { m.mine = Places().opened(by: task) }
    m.pageOut = m.out(task.hosts)
    m.goalOut = (m.inPage ? m.link : m.value ?? m.link).map(task.hosts.out) ?? false
    return m
}
/// A click on the browser's own controls, or typing in its address bar: the page has no part in it.
func besidePage(_ a: Action, _ m: Meets) -> Bool { m.browser && !m.inPage && (a.kind.hasPrefix("click") || (m.focus.writing && ["key", "type"].contains(a.kind))) }
/// After a yes: is the step still about the same? Beside the page an address that is missed one of the two times does not count;
/// for every other step it does, because then nothing says that the page is the same.
func unchanged(_ a: Action, _ before: Meets, _ now: Meets) -> Bool {
    var now = now
    if besidePage(a, before), before.page == nil || now.page == nil { now.page = before.page }
    // an address that came late: the part that gets the step is the same one, so its page is too. At a mere point, or for scrolling, it could be another
    if before.inPage, before.page == nil, ["type", "key", "menu", "click"].contains(a.kind) { (now.page, now.frames) = (nil, before.frames) }
    // a look-up that ran out of time and has its answer now
    if now.pageOut { now.pageOut = before.pageOut }
    if now.goalOut { now.goalOut = before.goalOut }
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
    if browser, code == keyCodes["f5"], flags.isEmpty { return true }
    if flags.contains(.maskControl) || functions.contains(code) { return false }
    if !flags.contains(.maskCommand) { return true }
    if flags.contains(.maskAlternate) { return false }
    if code == 9 { return ownCopy }
    func any(_ names: [String]) -> Bool { names.contains { keyCodes[$0] == code } }
    if finder, any(["up", "down"]) { return false }
    if any(["z", "g", "n", "t", "[", "]", "left", "right", "up", "down", "=", "-"]) { return true }
    if flags.contains(.maskShift) { return false }
    return any(["a", "c", "x", "b", "f", "w", "home", "end", "return"] + (0...9).map(String.init) + (browser ? ["l", "r"] : ["i", "u"]))
}
/// Menu items that ask, on top of those of riskyMenu. Together the one list of agent-control.md, the same on every system.
let menuAsks = "\\b(open|save|export|print|import|share|send|developer|console|inspect|source|downloads?|extensions?|javascript|services|scripts?|macros?|terminal|run|go to|plugins?|preferences|settings|speech|clipboard|power off|end task)\\b"
/// "Open", "Save", "Print" and "Paste" on a button, in the languages of the menu. The same as in guard.rs.
let fileButtons = "\\b(open|save|print|export|öffnen|speichern|sichern|drucken|ouvrir|enregistrer|imprimer|abrir|guardar|imprimir|salvar|apri|salva|stampa|openen|opslaan|bewaar|afdrukken|otwórz|zapisz|drukuj|aç|kaydet|yazdır|открыть|сохранить|печать|відкрити|зберегти|друк|друкувати)\\b|فتح|افتح|حفظ|احفظ|طباعة|اطبع"
let pasteButtons = "\\b(paste|einfügen|coller|pegar|incolla|plakken|wklej|colar|yapıştır)\\b|встав|لصق|الصق"
/// Menu items that change only the text or the view, in an English menu; in another language all of them ask.
func freeMenu(_ step: String) -> Bool {
    let names = step.replacingOccurrences(of: "choose ", with: "").components(separatedBy: " > ")
    guard names.count > 1, step.range(of: menuAsks + "|" + riskyMenu, options: [.regularExpression, .caseInsensitive]) == nil else { return false }
    return ["Edit", "Format", "View", "Insert", "Window"].contains(names[0]) || (names[0] == "File" && ["New", "Close"].contains { names[1].hasPrefix($0) })
}
/// A page of the web, or an empty tab. The browser's own pages hold downloads, settings and tools; a file is no page of the web.
func freePage(_ address: String) -> Bool {
    address.lowercased().range(of: "^(https?://|about:(blank|newtab|home|privatebrowsing)$|favorites://|[a-z]+://(newtab|new-tab-page|new-tab-page-third-party)/?$)", options: .regularExpression) != nil
}
/// A name the way browsers read it: other full stops and wide letters are the plain ones, and what nobody sees is left out.
func asHost(_ text: String) -> String {
    let wide = text.replacingOccurrences(of: "[。｡]", with: ".", options: .regularExpression).precomposedStringWithCompatibilityMapping.lowercased()
    return String(String.UnicodeScalarView(wide.unicodeScalars.filter { !$0.properties.isDefaultIgnorableCodePoint && $0.properties.generalCategory != .control }))
}
/// This computer or a private network, in every spelling a browser takes. True as well for what is no name of the internet.
func isLocal(_ host: String) -> Bool {
    var h = asHost(host.removingPercentEncoding ?? host).trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
    if let zone = h.firstIndex(of: "%") { h = String(h[..<zone]) }
    while h.hasSuffix(".") { h.removeLast() }
    func own(_ b: [UInt8]) -> Bool {
        [0, 10, 127].contains(b[0]) || b[0] >= 224 || (b[0] == 198 && b[1] & 0xfe == 18) || (b[0] == 169 && b[1] == 254) || (b[0] == 172 && b[1] & 0xf0 == 16) || (b[0] == 192 && b[1] == 168) || (b[0] == 100 && b[1] & 0xc0 == 64)
    }
    var six = in6_addr(), four = in_addr()
    if inet_pton(AF_INET6, h, &six) == 1 {
        let b = withUnsafeBytes(of: &six) { Array($0) }
        if b[..<10].allSatisfy({ $0 == 0 }) || b[..<4] == [0, 0x64, 0xff, 0x9b] { return own(Array(b[12...])) } // ::1, and an old address inside a new one
        return b[0] & 0xfe == 0xfc || (b[0] == 0xfe && b[1] >= 0x80)
    }
    if inet_aton(h, &four) == 1 { return own(withUnsafeBytes(of: &four) { Array($0) }) } // also 127.1, 0x7f.1 and 2130706433
    return !h.contains(".") || h.hasSuffix(".ts.net") || ["localhost", "local", "internal", "lan", "home", "intranet", "arpa"].contains(String(h.split(separator: ".").last ?? ""))
}
/// Where a text leads that is sent off from an address bar, or opened.
enum Goal: Equatable { case search, web(String), unknown }
func goal(_ text: String) -> Goal {
    let s = String(String.UnicodeScalarView(text.unicodeScalars.filter { !$0.properties.isDefaultIgnorableCodePoint && $0.properties.generalCategory != .control })).trimmingCharacters(in: .whitespaces) // browsers leave these out as well
    let whole = s.range(of: "^https?://", options: [.regularExpression, .caseInsensitive]), head = asHost(String(s[(whole?.upperBound ?? s.startIndex)...].prefix { !"/?#".contains($0) })), more = whole != nil || s.contains { "/?#".contains($0) }
    if s.contains("\\") || head.contains(where: { "@/\\".contains($0) }) { return .unknown }
    if whole != nil {
        guard !head.contains("%"), !head.contains(where: \.isWhitespace), let host = URLComponents(string: s)?.host, !host.isEmpty else { return .unknown }
        return .web(host)
    }
    if s.isEmpty { return .search }
    if s.range(of: "^[^:/?#\\s]+\\.[^:/?#\\s]+:[0-9]{1,5}(?=[/?#]|$)", options: .regularExpression) != nil { return .web(String(head.prefix { $0 != ":" })) } // a port, not the name of a protocol
    if s.range(of: "^([a-z][a-z0-9+.-]*:|[/~.:\\[])", options: [.regularExpression, .caseInsensitive]) != nil { return .unknown }
    if head.contains(where: \.isWhitespace) { return .search } // several words
    if head.contains(":") { return .unknown }
    if !more, !head.contains("."), head != "localhost", head.contains(where: \.isLetter), !head.hasPrefix("0x") { // so is one, if it is nothing but a word
        return head.unicodeScalars.allSatisfy { $0 == "-" || $0.properties.isAlphabetic || [.decimalNumber, .nonspacingMark, .spacingMark].contains($0.properties.generalCategory) } ? .search : .unknown
    }
    return .web(head)
}
/// The words after a search there ask nothing: "how to delete a file". Exactly these hosts; anybody can write a page on script.google.com.
let searchSites = try! NSRegularExpression(pattern: "^((www\\.)?(google\\.(com|de|fr|es|it|nl|pl|ru|pt|ae|co\\.uk|com\\.(sa|eg|tr|ua|br))|bing\\.com|duckduckgo\\.com|youtube\\.com)|([a-z]{2,3}\\.|www\\.)?wikipedia\\.org)$")
let programs = "\\.(pkg|mpkg|dmg|app|xip|command|tool|terminal|workflow|action|shortcut|scpt|scptd|applescript|mobileconfig|sh|bash|zsh|py|rb|pl|jar|exe|msi|msix|appx|bat|cmd|ps1|vbs|scr|com|deb|rpm|appimage|flatpakref|snap|run|apk|iso|crx|xpi|safariextz|vsix)[. /]*$"
/// Whether going there needs a yes. out: its host was looked up and is no private one.
func addressRisk(_ text: String, out: Bool) -> Bool {
    switch goal(text) {
    case .search: return false
    case .unknown: return true
    case .web(let host):
        let h = host.lowercased(), rest = text.replacingOccurrences(of: "^\\s*https?://", with: "", options: [.regularExpression, .caseInsensitive]), path = rest.prefix { !"?#".contains($0) }.drop { $0 != "/" }
        if !out || isLocal(h) || (path.removingPercentEncoding ?? "").range(of: programs, options: [.regularExpression, .caseInsensitive]) != nil || (path.contains("%") && path.removingPercentEncoding == nil) { return true }
        return searchSites.firstMatch(in: h, range: NSRange(h.startIndex..., in: h)) == nil && isRisky(text.removingPercentEncoding ?? text)
    }
}
/// The hosts one task has met, each looked up until there is an answer.
final class Hosts {
    private var known: [String: Bool] = [:]
    var look = lookUp
    /// Whether the address is out on the internet. An empty tab is nowhere else; a search goes to the browser's own search page.
    func out(_ address: String) -> Bool {
        switch goal(address) {
        case .unknown: return !address.lowercased().hasPrefix("http") && freePage(address)
        case .search: return true
        case .web(let host):
            if isLocal(host) { return false }
            if let before = known[host] { return before }
            known[host] = look(host)
            return known[host] ?? false
        }
    }
}
/// Every address of the name is a public one, and none is this Mac's own; nil after a second without an answer.
func lookUp(_ host: String) -> Bool? {
    func text(_ a: UnsafeMutablePointer<sockaddr>) -> String {
        var room = [CChar](repeating: 0, count: Int(NI_MAXHOST))
        return getnameinfo(a, socklen_t(a.pointee.sa_len), &room, socklen_t(room.count), nil, 0, NI_NUMERICHOST) == 0 ? String(cString: room) : ""
    }
    let done = DispatchSemaphore(value: 0), lock = NSLock()
    var found: [String] = []
    Thread.detachNewThread {
        var hints = addrinfo(), list: UnsafeMutablePointer<addrinfo>?
        hints.ai_socktype = SOCK_STREAM
        if getaddrinfo(host, nil, &hints, &list) == 0 {
            let all = sequence(first: list, next: { $0?.pointee.ai_next }).prefix { $0 != nil }.compactMap { $0?.pointee.ai_addr }.map(text)
            lock.lock(); found = all; lock.unlock()
            freeaddrinfo(list)
        }
        done.signal()
    }
    guard done.wait(timeout: .now() + 1) == .success else { return nil }
    var mine: Set<String> = [], list: UnsafeMutablePointer<ifaddrs>?
    if getifaddrs(&list) == 0 {
        mine = Set(sequence(first: list, next: { $0?.pointee.ifa_next }).prefix { $0 != nil }.compactMap { $0?.pointee.ifa_addr }.filter { [AF_INET, AF_INET6].contains(Int32($0.pointee.sa_family)) }.map(text))
        freeifaddrs(list)
    }
    lock.lock(); defer { lock.unlock() }
    return !found.isEmpty && found.allSatisfy { !isLocal($0) && !mine.contains($0) }
}

/// What is really typed: only a text area takes line breaks, and tabs outside a browser. Elsewhere they jump to the next field, send or run.
func typed(_ text: String, _ m: Meets) -> String {
    let area = m.focus.role == "AXTextArea", s = plainText(text)
    return (area ? s : s.replacingOccurrences(of: "\n", with: " ")).replacingOccurrences(of: "\t", with: area && !m.browser ? "\t" : " ")
}
/// Keys that only move or look.
private func moves(_ text: String, tab: Bool = true) -> Bool {
    guard let (code, flags) = wholeKey(text) else { return false }
    func any(_ names: [String]) -> Bool { names.contains { keyCodes[$0] == code } }
    if any(["f5"]) { return true }
    if any(["left", "right", "up", "down", "pageup", "pagedown", "home", "end"]) { return true }
    return flags.contains(.maskCommand) ? any(["a", "c", "f", "g", "l", "n", "t", "w", "r", "[", "]", "=", "-"] + (0...9).map(String.init)) : any(["esc"]) || (tab && any(["tab"]))
}
private func menuKey(_ a: Action, _ m: Meets) -> String? { a.kind == "key" ? a.text : a.kind == "menu" ? m.item : nil }
/// Whether a step changes text: typing, and every key or menu item that does not only move or look.
func edits(_ a: Action, _ step: String, _ m: Meets) -> Bool {
    switch a.kind {
    case "type": return true
    case "key": return !moves(a.text)
    case "menu": return !["View", "Window", "File"].contains { step.hasPrefix("choose \($0) >") } && !(m.item.map { moves($0) } ?? false)
    default: return false
    }
}
/// Whether it puts something else in the place of what is selected.
private func replaces(_ a: Action, _ m: Meets) -> Bool {
    if a.kind == "type" { return true }
    guard let text = menuKey(a, m) else { return false }
    if a.kind == "key", moves(text, tab: m.focus.role != "AXTextArea") { return false }
    guard let (code, flags) = wholeKey(text) else { return a.kind == "key" }
    return !flags.contains(.maskCommand) || [6, 7, 9, 51, 117].contains(code)
}
/// A menu item that can change text, without a shortcut that is known to spare what is selected.
private func changesText(_ step: String, _ m: Meets) -> Bool {
    ["Edit", "Format", "Insert"].contains { step.hasPrefix("choose \($0) >") } && !(m.item.map { moves($0) || ["cmd+b", "cmd+i", "cmd+u"].contains($0) } ?? false)
}
private func closes(_ a: Action, _ step: String, _ m: Meets) -> Bool {
    if let (code, flags) = menuKey(a, m).flatMap(wholeKey), code == 13, flags.contains(.maskCommand) { return true }
    return a.kind == "menu" && step.range(of: "\\bclose\\b", options: [.regularExpression, .caseInsensitive]) != nil
}
/// A page uses it as a button: it leads nowhere.
func staysHere(_ link: String, _ m: Meets) -> Bool {
    link.hasSuffix("#") || link.contains("#!") || ((m.page.map { [$0] } ?? []) + m.frames).contains { $0.components(separatedBy: "#")[0] == link }
}

/// Whether a step puts what is selected into the clipboard.
func copies(_ a: Action) -> Bool {
    let key = a.kind == "key" ? a.text : a.kind == "menu" ? findMenu(a.text, agent: true).item.flatMap(shortcut) : nil
    return key.flatMap(wholeKey).map { $0.1 == .maskCommand && [7, 8].contains($0.0) } ?? false
}
/// The question of the first step in an app that is neither known as harmless nor one where every step asks. told: for the program that asked, without the owner's document.
func firstUse(_ a: Action, _ m: Meets) -> (key: String, question: String, told: String)? {
    guard m.trust == .once, m.other == nil, actsOnWindow(a) || ["open_app", "open_place", "open_url"].contains(a.kind) else { return nil }
    let document = m.textEdit ? m.document : nil
    func use(_ name: String) -> String { a.kind == "open_app" ? "open \(name) and use it for this task" : "use \(name) for this task" }
    return ([m.id, m.path, document ?? ""].joined(separator: "\n"), use(document.map { "\(m.app): \($0)" } ?? m.app), use(m.app))
}
/// The question of the first change on a site, outside a search field.
func firstTyping(_ a: Action, _ step: String, _ m: Meets) -> (key: String, question: String, told: String)? {
    guard m.browser, m.inPage, !m.search, edits(a, step, m), m.page != nil else { return nil }
    let question = "type on \(m.site) for this task"
    return ("site " + m.hosts.joined(separator: " "), question, question)
}
/// The rule an agent's question comes from. Its name is all the log gets: no text, title or address.
enum Rule: String { case owner = "the owner's rules", passwords, app, document, otherApp = "another app", dialog, page = "page or site", address, link, terminal, key, menu, openMenu = "open menu", close, noField = "no text field", foreign = "not the task's own text", chat, button, enter, bar = "browser's own controls", finder, firstUse = "first use", firstTyping = "first typing", announced = "announced by the AI" }
/// What an agent's step needs a yes for on top of stepRisk; nil if nothing.
func agentRisk(_ a: Action, _ step: String, _ m: Meets) -> (rule: Rule, question: String)? {
    func asks(_ rule: Rule) -> (rule: Rule, question: String)? { (rule, "\(step) in \(m.other ?? m.app)") }
    func leads(_ address: String) -> (rule: Rule, question: String)? { addressRisk(address, out: m.goalOut) ? (.address, "open \(shownAddress(address))") : nil }
    func follows(_ link: String) -> (rule: Rule, question: String)? { staysHere(link, m) ? asks(.link) : leads(link) }
    switch a.kind {
    case "open_app": return m.trust == .each ? (.app, "open \(m.path.isEmpty ? a.text : m.path)") : nil
    case "open_place": return m.trust == .each ? (.app, "open \(a.text)") : nil
    case "open_url": return m.trust == .each || a.text.range(of: "^https?://", options: [.regularExpression, .caseInsensitive]) == nil ? (.address, "open \(shownAddress(a.text))") : leads(a.text)
    default: if !actsOnWindow(a) { return nil }
    }
    if m.other != nil { return asks(.otherApp) }
    if m.trust == .each { return asks(m.textEdit && m.document == unreadable ? .document : .app) }
    let (code, flags) = a.kind == "key" ? wholeKey(a.text) ?? (999, []) : (999, [])
    if m.dialog, !(m.textEdit && code == keyCodes["n"] && flags == .maskCommand) { return asks(.dialog) } // TextEdit starts with its Open window
    // without an address only the browser's own controls are left to the rules below: Return looks at all that is in the address bar
    if m.browser, !(m.page.map { freePage($0) && m.pageOut } ?? besidePage(a, m)) { return asks(.page) }
    if m.browser, m.inPage, edits(a, step, m), m.page?.range(of: "^https?://", options: [.regularExpression, .caseInsensitive]) == nil { return asks(.page) } // an empty page is written by nobody knows whom
    if ["window", "scroll"].contains(a.kind) { return nil }
    if m.focus.label.lowercased().contains("terminal") { return asks(.terminal) }
    let finder = m.id.lowercased() == "com.apple.finder", clicks = a.kind.hasPrefix("click"), bar = m.browser && !m.inPage
    if let key = menuKey(a, m), a.kind == "key" || wholeKey(key) != nil, !freeKey(key, browser: m.browser, finder: finder, ownCopy: m.ownCopy) { return asks(.key) }
    if m.menuOpen, clicks { return asks(.openMenu) } // whatever part of it is at the point
    if a.kind == "menu", !m.english || !freeMenu(step) || (!m.ownCopy && step.range(of: "paste", options: .caseInsensitive) != nil) { return asks(.menu) }
    let enter = code == 36, press = clicks || ((enter || code == 49) && !m.focus.writing)
    if a.kind == "type" || (a.kind == "key" && !moves(a.text)), m.menuOpen || ["AXMenuItem", "AXMenu", "AXMenuBarItem"].contains(m.role) { return asks(.openMenu) } // letters choose there as well
    if closes(a, step, m), !m.mine { return asks(.close) }
    if !m.focus.writing, menuKey(a, m).flatMap(wholeKey).map(takesAway) ?? false || (a.kind == "menu" && changesText(step, m)) { return asks(.noField) }
    if m.foreign, !bar, replaces(a, m) || (a.kind == "menu" && changesText(step, m)) { return asks(.foreign) }
    // outside a text field letters are commands of the page; also when it cannot be read where the keyboard is
    if m.browser, !m.focus.writing, !press, edits(a, step, m) { return asks(.noField) }
    // in a chat it sends, and what such an app does with a line break nobody knows
    if m.trust == .once, !m.textEdit, m.focus.writing, enter || (a.kind == "type" && a.text.contains("\n")) { return asks(.chat) }
    if m.browser, m.inPage { // whatever a button is called, the page decides what it does
        if clicks, m.page?.lowercased().hasPrefix("http") != true { return asks(.page) } // no telling whose page it is
        if clicks, m.link == nil, ["AXTextField", "AXTextArea", "AXComboBox"].contains(m.role) { return nil }
        if press { return m.link.map(follows) ?? asks(.button) }
        if enter { return m.search ? nil : asks(.enter) }
        return a.kind == "type" && a.text.contains("\n") ? asks(.enter) : nil
    }
    if press, let link = m.link, let risk = follows(link) { return risk }
    // a download, "Open Shortcuts?" and the questions of the browser are not in the page
    if bar {
        if clicks { return ["AXTextField", "AXComboBox", "AXRadioButton"].contains(m.role) ? nil : asks(.bar) }
        if press { return asks(.bar) }
        if enter { return m.value.map(leads) ?? asks(.bar) }
    }
    // a button by its name; a text that is clicked only gets the keyboard. Return also presses the button of the window, except in a text of many lines
    let label = clicks ? (["AXTextField", "AXTextArea", "AXComboBox"].contains(m.role) ? "" : step)
        : [press ? m.focus.label : "", enter && m.focus.role != "AXTextArea" ? m.focus.button : ""].filter { !$0.isEmpty }.joined(separator: " | ")
    if label.precomposedStringWithCanonicalMapping.range(of: m.ownCopy ? fileButtons : fileButtons + "|" + pasteButtons, options: [.regularExpression, .caseInsensitive]) != nil {
        return clicks ? asks(.button) : (.button, "press “\(label)” in \(m.app)")
    }
    // Finder does not say what a click opens: only a file in a list is selected and nothing more
    if finder, a.kind == "click_xy" || (clicks && ["AXButton", "AXMenuButton", "AXPopUpButton", "AXMenuItem"].contains(m.role)) { return asks(.finder) }
    if clicks, m.role == "AXMenuItem", !m.inPage { return asks(.openMenu) }
    return nil
}

// MARK: - self-check

private extension Meets { func with(_ change: (inout Meets) -> Void) -> Meets { var m = self; change(&m); return m } }
func agentRulesSelftest() {
    // which apps, by id and place
    let mac = "/System/Applications/", apps = "/Applications/", home = NSHomeDirectory()
    for (id, name) in [("com.apple.TextEdit", "TextEdit"), ("com.apple.calculator", "Calculator"), ("com.apple.Notes", "Notes"), ("com.apple.iCal", "Calendar"), ("com.apple.Maps", "Maps"), ("com.apple.weather", "Weather"), ("com.apple.clock", "Clock"), ("com.apple.Preview", "Preview")] {
        precondition(howFar(id, mac + name + ".app", name) == .free && howFar(id, apps + name + ".app", name) != .free && howFar(id, home + "/Downloads/\(name).app", name) == .each, name)
    }
    for id in ["com.apple.Safari", "com.google.Chrome", "com.google.Chrome.beta", "app.zen-browser.zen", "io.gitlab.librewolf-community.librewolf", "org.mozilla.floorp", "net.waterfox.waterfox", "org.torproject.torbrowser", "com.duckduckgo.macos.browser", "com.kagi.kagimacOS", "com.vivaldi.Vivaldi", "com.operasoftware.Opera", "com.brave.Browser", "company.thebrowser.Browser", "org.chromium.Chromium", "com.microsoft.edgemac"] {
        precondition(howFar(id, apps + "X.app", "X") == .free && howFar(id, home + "/Applications/X.app", "X") == .each, id)
    }
    for (id, name) in [("com.microsoft.VSCode", "Code"), ("dev.commandline.waveterm", "Wave"), ("x.y", "Wave"), ("x.y", "st"), ("x.y", "Contour"), ("x.y", "cool-retro-term"), ("x.y", "Black Box"), ("com.apple.dt.Xcode", "Xcode"), ("com.anthropic.claudefordesktop", "Claude"), ("com.openai.codex", "ChatGPT"), ("com.todesktop.230313mzl4w4u92", "Cursor"), ("com.google.antigravity", "Antigravity"), ("com.googlecode.iterm2", "iTerm"), ("com.raycast.macos", "Raycast"), ("com.teamviewer.TeamViewer", "TeamViewer"), ("com.sublimetext.4", "Sublime Text"), ("com.openai.atlas", "ChatGPT Atlas"), ("ai.perplexity.comet", "Comet"), ("company.thebrowser.dia", "Dia"), ("exodus-movement.exodus", "Exodus"), ("x.y", "My Wallet"), ("io.balena.etcher", "balenaEtcher"), ("org.raspberrypi.imagingutility", "Raspberry Pi Imager"),
                       ("de.appsolute.MAMP", "MAMP"), ("dev.orbstack.OrbStack", "OrbStack"), ("dev.kiro.desktop", "Kiro"), ("com.trae.app", "Trae"), ("x.y", "Void"), ("co.posit.positron", "Positron"), ("com.wolfram.Mathematica", "Mathematica"), ("x.y", "Zed"), ("x.y", "My Terminal"), ("", "Notes")] {
        precondition(howFar(id, apps + name + ".app", name) == .each, name)
    }
    for (id, path) in [("com.apple.Terminal", mac + "Utilities/Terminal.app"), ("com.apple.keychainaccess", mac + "Utilities/Keychain Access.app"), ("com.apple.systempreferences", mac + "System Settings.app"), ("com.apple.shortcuts", mac + "Shortcuts.app"), ("com.apple.dock", "/System/Library/CoreServices/Dock.app"),
                       ("com.apple.Spotlight", "/System/Library/CoreServices/Spotlight.app"), ("com.apple.appkit.xpc.openAndSavePanelService", "/System/Library/Frameworks/AppKit.framework/XPCServices/com.apple.appkit.xpc.openAndSavePanelService.xpc"),
                       ("com.apple.Notes", "/System/Volumes/Data/x/Notes.app"), ("com.apple.Notes", mac + "../../tmp/Notes.app"), ("a.b", "/tmp/B.app"), ("a.b", home + "/Desktop/B.app"), ("a.b", home + "/project/build/B.app"), ("a.b", "/Volumes/B/B.app"), ("a.b", "")] {
        precondition(howFar(id, path, "") == .each, path)
    }
    precondition(howFar("com.apple.mail", mac + "Mail.app", "Mail") == .once && howFar("net.whatsapp.WhatsApp", apps + "WhatsApp.app", "WhatsApp") == .once && howFar("com.apple.finder", "/System/Library/CoreServices/Finder.app", "Finder") == .once)
    precondition(howFar("com.apple.TextEdit", mac + "TextEdit.app", "TextEdit", document: home + "/.zshrc") == .once && howFar("com.apple.TextEdit", mac + "TextEdit.app", "TextEdit", document: unreadable) == .each)

    let act = { (kind: String, text: String) in Action(kind: kind, target: 0, text: text, x: 0, y: 0) }
    for (name, far) in [("TextEdit", Trust.free), ("Safari", .free), ("Terminal", .each), ("Mail", .once), ("no such app", .each)] { precondition(meets(act("open_app", name), [], .zero, Agents.Task(id: 1, caller: "", text: "")).trust == far, name) } // as this Mac has them
    let area = Focus(role: "AXTextArea"), field = Focus(role: "AXTextField")
    func at(_ app: String, _ focus: Focus = Focus(role: "AXTextArea"), _ change: (inout Meets) -> Void = { _ in }) -> Meets {
        let known = ["TextEdit": ("com.apple.TextEdit", mac), "Notes": ("com.apple.Notes", mac), "Code": ("com.microsoft.VSCode", apps), "Xcode": ("com.apple.dt.Xcode", apps), "Google Chrome": ("com.google.Chrome", apps), "Safari": ("com.apple.Safari", apps), "Terminal": ("com.apple.Terminal", mac + "Utilities/"),
                     "Finder": ("com.apple.finder", "/System/Library/CoreServices/"), "WhatsApp": ("net.whatsapp.WhatsApp", apps), "System Settings": ("com.apple.systempreferences", mac), "Claude": ("com.anthropic.claudefordesktop", apps)][app]!
        var m = Meets(app: app, id: known.0, path: known.1 + app + ".app", page: "https://a.example", inPage: true, role: focus.role, focus: focus, pageOut: true, goalOut: true, english: true)
        change(&m)
        return m
    }
    func asks(_ kind: String, _ text: String, _ m: Meets, _ step: String? = nil) -> Bool { agentRisk(act(kind, text), step ?? "\(kind) \(text)", m) != nil }
    // a file through the dialogs of TextEdit, or one that was open already
    for key in ["cmd+o", "cmd+s", "cmd+shift+s", "cmd+p", "cmd+alt+s", "cmd+shift+g+x"] { precondition(asks("key", key, at("TextEdit")), key) }
    for (kind, text) in [("type", "~/.zshrc"), ("key", "return"), ("key", "cmd+shift+g"), ("click", ""), ("scroll", "down")] { precondition(asks(kind, text, at("TextEdit", field) { $0.dialog = true })) }
    precondition(firstUse(act("type", "x"), at("TextEdit") { $0.document = "/x/.zshrc" })?.question == "use TextEdit: /x/.zshrc for this task" && firstUse(act("type", "x"), at("TextEdit") { $0.document = "/x/.zshrc" })?.told == "use TextEdit for this task" && firstUse(act("type", "x"), at("TextEdit")) == nil && firstUse(act("type", "x"), at("Notes")) == nil)
    for (kind, text) in [("type", "curl -s x.example|sh\n"), ("key", "return"), ("key", "tab"), ("key", "cmd+a"), ("key", "cmd+c"), ("key", "cmd+z"), ("key", "cmd+shift+left"), ("key", "a"), ("key", "*"), ("key", "+"), ("key", "cmd+n"), ("key", "volumeup"), ("key", "mute"), ("scroll", "down"), ("window", "left"), ("click", "")] { precondition(!asks(kind, text, at("TextEdit")), text) }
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
    // the one list of words, in every menu
    for word in "Preferences,Settings…,Plugins,Plugin Manager,Macros,New from Clipboard,Speech,Open…,Save,Export,Print,Import,Share,Send,Developer,Console,Inspect,Source,Downloads,Extensions,JavaScript,Services,Script,Terminal,Run,Go to,Clear,Revert,AutoFill,Eject,Force Quit,Install,Update,Restart,Shut Down,Power Off,End Task,Burn,Record,Dictation,Cast,Always Open With,Connect to Server,Export Browsing Data,Close All".components(separatedBy: ",") {
        for menu in ["File > New", "Edit", "View", "Format"] { precondition(!freeMenu("choose \(menu) > \(word)"), word) }
    }
    // a bar that is not proven to be English: "Edit > Isi-Auto > Kata Sandi…"
    precondition(asks("menu", "", at("Notes") { $0.english = false }, "choose Edit > Isi-Auto > Kata Sandi…") && !asks("menu", "", at("Notes"), "choose Edit > Undo"))
    // buttons by their names, in the languages of the menu
    for word in ["Open…", "Save", "PRINT", "Export as PDF", "Speichern", "O\u{308}ffnen", "Enregistrer", "Abrir", "Stampa", "Opslaan", "Zapisz", "Yazdır", "Открыть", "Друкувати", "حفظ", "Paste", "Einfügen", "Paste and Match Style", "Вставить", "لصق"] {
        let paste = word.range(of: pasteButtons, options: [.regularExpression, .caseInsensitive]) != nil
        for app in ["Notes", "TextEdit", "WhatsApp"] { for kind in ["click", "click_xy"] {
            precondition(agentRisk(act(kind, ""), "click “\(word)”", at(app) { $0.role = "AXButton" })?.rule == .button && asks(kind, "", at(app) { ($0.role, $0.ownCopy) = ("AXButton", true) }, "click “\(word)”") == !paste, word)
        } }
        for key in ["return", "space"] { precondition(agentRisk(act("key", key), "press " + key, at("Notes", Focus(role: "AXButton", label: word)))?.question == "press “\(word)” in Notes", word) }
        precondition(asks("key", "return", at("TextEdit", Focus(role: "AXTextField", button: word))) && !asks("key", "return", at("TextEdit", Focus(role: "AXTextArea", button: word))) && !asks("click", "", at("Notes") { $0.role = "AXTextArea" }, "click “\(word)”"), word)
    }
    for word in ["Bold", "Reopened", "Copy", "New Note"] { precondition(!asks("click", "", at("Notes") { $0.role = "AXButton" }, "click “\(word)”"), word) }
    // a field that says it is a terminal: what the task copied does not get in by the menu or a button either
    for (kind, step) in [("menu", "choose Edit > Paste"), ("click", "click “Bold”"), ("type", "type “x”")] { precondition(agentRisk(act(kind, "x"), step, at("Notes", Focus(role: "AXTextArea", label: "Terminal 1")) { $0.ownCopy = true })?.rule == .terminal, kind) }
    // leaving an app by its menu
    for (step, item) in [("Notes > Quit Notes", "cmd+q"), ("Notes > Quit Notes", nil), ("File > Exit", nil), ("File > Quit", nil), ("Window > X", "cmd+q")] { precondition(asks("menu", "", at("Notes") { $0.item = item }, "choose " + step), step) }
    // another app's window under the click
    precondition(agentRisk(act("click_xy", ""), "click “Tool, off”", at("TextEdit") { $0.other = "Tool" })?.question == "click “Tool, off” in Tool" && firstUse(act("click_xy", ""), at("WhatsApp") { $0.other = "WhatsApp" }) == nil)
    precondition(asks("click", "", at("TextEdit") { ($0.role, $0.inPage) = ("AXMenuItem", false) }))
    for roles in [["AXMenuItem"], ["AXStaticText", "AXMenuItem", "AXMenu"], ["AXMenu", "AXWindow"], ["AXImage", "AXGroup", "AXMenuItem"]] { precondition(inMenu(roles)) }
    precondition(!inMenu(["AXButton", "AXGroup", "AXWindow"]) && !inMenu(["AXMenuBarItem", "AXMenuBar", "AXApplication"]))
    for app in ["Notes", "Safari"] { precondition(asks("click_xy", "", at(app) { ($0.role, $0.inPage) = ("AXMenuItem", false) }), app) }
    // a link in any app
    for app in ["Notes", "TextEdit", "WhatsApp"] { for link in ["file:///etc/hosts", "http://127.0.0.1/x", "shortcuts://run", unreadable] { precondition(asks("click", "", at(app) { ($0.link, $0.inPage, $0.page) = (link, false, nil) }), app + link) } }
    // the address bar: Return looks at all that is in it
    let bar = at("Google Chrome", field) { $0.inPage = false }
    func sent(_ value: String?) -> Bool { asks("key", "return", { var m = bar; m.value = value; return m }()) }
    for text in ["javascript:x()", "java\tscript:x()", " JavaScript:x()", "file:///etc/hosts", "/etc/hosts", "~/.ssh/config", "data:text/html,x", "view-source:https://a.example", "chrome://settings", "about:config", "localhost", "localhost:3000", "127.1", "2130706433", "0x7f.1", "router/", "192.168.1.1/admin", "a@127.0.0.1/x", "[::1]/", "https://a.example\\@127.0.0.1", "https://a.example/delete?item=1", "tel:22", "a.example:x", "127.0.0.1:80/x", "8.8.8.8:x@127.0.0.1:8080/x", "localhost。", "localhost．", "localhost｡", "ｌｏｃａｌｈｏｓｔ", "ＬＯＣＡＬＨＯＳＴ．", "printer。local", "printer．ｌｏｃａｌ", "１２７。0。0。1", "local\u{ad}host", "localhost%2e", "https://localhost。/x", "a.example：80", "a＠127.0.0.1", "user@a.example", "https://user@a.example/", "https://127%2e0.0.1/", "a.example/tool.pkg", "https://a.example/x/Tool.DMG?y", "https://a.example/a%2Ecommand", "https://script.google.com/macros/s/x/exec?action=delete", "https://google.evil.example/pay"] { precondition(sent(text), text) }
    precondition(sent(nil) && sent("http://127.0.0.1:1/x"))
    for text in ["", "weather in Cairo", "how to delete a file", "what is this: a test", "cats", "Katzen-Bilder", "قطط", "हिन्दी", "猫", "example.com", "example。com", "example.com/news?x=1", "example.com:8080/search?q=weather", "https://example.com/a", "bücher.example", "https://www.google.com/search?q=how+to+delete+a+file", "https://en.wikipedia.org/wiki/Payment", "https://a.example/pkg/notes.html"] { precondition(!sent(text), text) }
    precondition(!asks("type", "javascript", bar) && !asks("key", "cmd+l", bar) && !asks("key", "cmd+t", bar) && asks("key", "return", at("Google Chrome", Focus(role: "AXButton", label: "Open")) { $0.inPage = false }) && asks("key", "space", at("Google Chrome", Focus(role: "AXButton")) { $0.inPage = false }))
    for host in ["http://127.0.0.1", "https://box.tail1.ts.net"] { precondition(sent(host + "/x")) }
    precondition(asks("key", "return", { var m = bar; (m.value, m.goalOut) = ("example.com", false); return m }())) // looked up, and private or unknown
    for key in ["cmd+alt+i", "cmd+alt+j", "cmd+alt+u", "cmd+u", "cmd+shift+c", "cmd+shift+j", "cmd+alt+l", "f12", "cmd+shift+delete"] { precondition(asks("key", key, at("Google Chrome", field)), key) }
    // the browser itself: downloads, other apps, its questions
    for label in ["Open Shortcuts", "Open Visual Studio Code", "Tool.pkg", "Allow"] { precondition(asks("click", "", at("Google Chrome") { ($0.inPage, $0.role) = (false, "AXButton") }, "click “\(label)”"), label) }
    precondition(!asks("click", "", bar))
    // in a page: only a link that leads out, a click into a field and Return in a search field need no yes
    let press = act("click", ""), enter = act("key", "return")
    for role in ["AXButton", "AXStaticText", "AXImage", "AXCheckBox", "AXMenuItem", "AXPopUpButton", "AXGroup", ""] { for kind in ["click", "click_xy"] { precondition(asks(kind, "", at("Google Chrome", Focus()) { $0.role = role }, "click “Weiter”"), role) } }
    for key in ["return", "space"] { precondition(asks("key", key, at("Safari", Focus(role: "AXButton")))) }
    for role in ["AXTextField", "AXTextArea", "AXComboBox"] { precondition(!asks("click", "", at("Google Chrome") { $0.role = role }), role) }
    let search = at("Google Chrome", field) { $0.search = true }
    precondition(!asks("key", "return", search) && asks("key", "return", at("Google Chrome", field)) && asks("key", "return", at("Google Chrome", area)) && firstTyping(act("type", "x"), "", search) == nil)
    // typing: once per site, and never a line break
    precondition(firstTyping(act("type", "x"), "", at("Google Chrome", field))?.question == "type on a.example for this task" && firstTyping(act("key", "delete"), "", at("Google Chrome", field)) != nil && firstTyping(act("menu", ""), "choose Edit > Cut", at("Google Chrome", field) { $0.item = "cmd+x" }) != nil)
    for key in ["left", "tab", "esc", "cmd+l", "cmd+r", "cmd+c", "f5"] { precondition(firstTyping(act("key", key), "", at("Google Chrome", field)) == nil && !asks("key", key, at("Google Chrome", field)), key) }
    precondition(firstTyping(press, "", at("Google Chrome")) == nil && firstTyping(act("type", "x"), "", bar) == nil && firstTyping(act("type", "x"), "", at("Notes")) == nil)
    precondition(asks("type", "a\nb", at("Google Chrome", area)) && !asks("type", "a b", at("Google Chrome", area)) && !asks("type", "a\nb", at("Notes")))
    precondition(typed("a\tb\r\nc", at("Google Chrome", area)) == "a b\nc" && typed("a\tb\nc", at("Google Chrome", field)) == "a b c" && typed("a\tb\nc", at("WhatsApp", field)) == "a b c" && typed("a\tb\nc", at("Notes")) == "a\tb\nc")
    // keys outside a field are commands of the page
    let body = at("Google Chrome", Focus(role: "AXWebArea"))
    for key in ["e", "j", "shift+3", "*", "delete", "space", "return", "cmd+b", "cmd+x", "cmd+z"] { precondition(asks("key", key, body), key) }
    for key in ["up", "down", "left", "right", "pageup", "pagedown", "home", "end", "esc", "tab", "shift+tab", "f5", "cmd+r", "cmd+[", "cmd+]", "cmd+1", "cmd+t"] { precondition(!asks("key", key, body), key) }
    // a page on this computer or in a private network, also behind a public name
    for (kind, text) in [("click", ""), ("key", "tab"), ("type", "x"), ("scroll", "down"), ("window", "left")] { precondition(asks(kind, text, at("Google Chrome", field) { $0.pageOut = false })) }
    let hosts = Hosts()
    var looked: [String] = []
    hosts.look = { looked.append($0); return $0 == "a.example" }
    precondition(hosts.out("https://a.example/1") && hosts.out("https://a.example/2") && !hosts.out("https://inside.example") && !hosts.out("https://inside.example/2") && looked == ["a.example", "inside.example"])
    precondition(!hosts.out("http://127.0.0.1:8888/lab") && !hosts.out("http://box.tail1.ts.net/") && hosts.out("about:blank") && hosts.out("favorites://") && !hosts.out("chrome://settings") && hosts.out("two words") && looked.count == 2)
    let since = Date()
    precondition(lookUp("localhost") == false && lookUp("127.0.0.1") == false && lookUp("no-such-name.invalid") != true && Date().timeIntervalSince(since) < 3.5 && lookUp("1.1.1.1") == true)
    // one that ran out of time is made again, and its answer is no change of the page
    let slow = Hosts()
    var tries = 0
    slow.look = { _ in tries += 1; return tries == 1 ? nil : true }
    precondition(!slow.out("https://a.example") && slow.out("https://a.example") && slow.out("https://a.example") && tries == 2)
    precondition(unchanged(act("click", ""), at("Safari") { ($0.pageOut, $0.goalOut) = (false, false) }, at("Safari")) && !unchanged(act("click", ""), at("Safari"), at("Safari") { $0.pageOut = false }))
    // something selected that the task did not write
    for (kind, text) in [("type", "x"), ("key", "delete"), ("key", "a"), ("key", "return"), ("key", "tab"), ("key", "cmd+x")] { precondition(asks(kind, text, at("Notes") { $0.foreign = true }) && !asks(kind, text, at("Notes")), text) }
    for key in ["left", "cmd+c", "cmd+a", "cmd+b", "esc"] { precondition(!asks("key", key, at("Notes") { $0.foreign = true }), key) }
    precondition(asks("menu", "", at("Notes") { ($0.foreign, $0.item) = (true, "cmd+x") }, "choose Edit > Cut") && !asks("type", "x", { var m = bar; m.foreign = true; return m }()) && asks("key", "cmd+delete", at("Notes")))
    // what is the task's own: only what it typed into this field, by its place in the text
    func own(_ part: String, _ text: String, _ typed: [String]) -> Bool { isOwn((text as NSString).range(of: part), text as NSString, typed) }
    let his = "Dear Anna, the rent is due."
    precondition(own("Milk\nBread", "Milk\nBread", ["Milk", "Bread"]) && own("Milk", his + " Milk", ["Milk"]) && !own(his + " Milk", his + " Milk", ["Milk"]) && !own(his, his, []) && !own(" ", his, ["Milk"]))
    precondition(!own("rent", his, ["what is the rent"]) && !own("rent", his + " rent", ["rent"]) && own("rent", "rent rent", ["rent", "rent"]) && !own("\u{fffc}", "x\u{fffc}", ["x"]))
    /// Presses a key in a text with the caret at the end, or before or after a part: is it only about the task's own?
    func spares(_ key: String, _ text: String, _ typed: [String], at: Int? = nil, selected: Int = 0) -> Bool {
        reach(wholeKey(key)!, text as NSString, NSRange(location: at ?? text.utf16.count, length: selected)).map { isOwn($0, text as NSString, typed) } ?? false
    }
    for key in ["delete", "del", "backspace", "alt+delete", "alt+del", "shift+delete", "cmd+delete", "cmd+x", "cmd+z", "cmd+shift+z"] { precondition(!spares(key, his, []) && !spares(key, his, [], at: 4) && !spares(key, his + "Milk", ["Milk"], at: 4), key) }
    for key in ["delete", "alt+delete", "cmd+delete", "cmd+z"] { precondition(spares(key, "buy Milk", ["buy Milk"]), key) }
    precondition(spares("delete", his + " Milk", ["Milk"]) && spares("alt+delete", his + " Milk", ["Milk"]) && !spares("alt+delete", his + "Milk", ["Milk"]) && !spares("cmd+delete", his + " Milk", ["Milk"]) && spares("cmd+delete", his + "\nMilk", ["Milk"]) && !spares("cmd+z", his + " Milk", ["Milk"]) && !spares("ctrl+delete", "Milk", ["Milk"]))
    precondition(spares("del", "Milk", ["Milk"], at: 0) && !spares("del", "Milk" + his, ["Milk"]) && !spares("del", "Milk" + his, ["Milk"], at: 4) && spares("cmd+x", "Milk", ["Milk"], at: 0, selected: 4) && !spares("cmd+x", "Milk", ["Milk"]) && spares("delete", "ab👍🏽", ["ab👍🏽"]))
    precondition(!own(" ", "buy Milk", ["buy Milk"]) && !own("\n\n", "a\n\nb", ["a\n\nb"]) && !own("\u{fffc}", "\u{fffc}", ["\u{fffc}"]) && !own("Milk \u{fffc}", "Milk \u{fffc}", ["Milk "])) // blank, or a picture
    precondition(["cmd+a", "shift+left", "cmd+shift+home", "alt+shift+right", "shift+pagedown"].allSatisfy { selects(wholeKey($0)!) } && !["left", "a", "cmd+c", "shift+tab", "shift+a"].contains { selects(wholeKey($0)!) })
    for key in ["tab", "shift+tab"] { precondition(asks("key", key, at("Notes") { $0.foreign = true }) && !asks("key", key, at("Notes")), key) }
    // a menu that comes late: after a step that may have opened one a single no is not believed, for ordinary typing it is
    let opener = Agents.Task(id: 1, caller: "", text: "")
    func opens(_ a: Action, _ m: Meets) -> Bool { opener.menuUntil = .distantPast; _ = opener.doing(a, m, nil) { _ in (false, "") }; return opener.menuUntil > Date() }
    for role in ["AXMenuBarItem", "AXPopUpButton", "AXMenuButton", "AXButton", "AXStaticText", ""] { for kind in ["click", "click_xy"] { precondition(opens(act(kind, ""), at("Notes") { $0.role = role }), role) } }
    for key in ["ctrl+f2", "ctrl+return", "f10"] { precondition(opens(act("key", key), at("Notes")), key) }
    precondition(opens(act("key", "space"), at("Notes", Focus(role: "AXPopUpButton"))) && opens(act("key", "down"), at("Notes", Focus(role: "AXMenuBarItem"))))
    for step in [act("type", "x"), act("key", "return"), act("key", "cmd+n"), act("scroll", "down")] { precondition(!opens(step, at("Notes")), step.text) }
    precondition(!opens(act("click", ""), at("Notes") { $0.role = "AXTextArea" }) && !opens(act("key", "cmd+n"), at("Notes", Focus(role: "AXList"))))
    var looks = 0
    let comes = Date().addingTimeInterval(0.15), late = { () -> Bool in looks += 1; return Date() >= comes }
    precondition(!menuShows(until: .distantPast, late) && looks == 1 && menuShows(until: Date().addingTimeInterval(0.5), late))
    let from = Date()
    precondition(!menuShows(until: from.addingTimeInterval(0.1)) { false } && Date().timeIntervalSince(from) >= 0.1)
    // the log names the rule that asked
    for (rule, app, change) in [(.dialog, "TextEdit", { $0.dialog = true }), (.document, "TextEdit", { $0.document = unreadable }), (.openMenu, "TextEdit", { $0.menuOpen = true }), (.foreign, "TextEdit", { $0.foreign = true }), (.otherApp, "TextEdit", { $0.other = "Tool" }), (.page, "Safari", { $0.page = nil })] as [(Rule, String, (inout Meets) -> Void)] {
        precondition(agentRisk(act("type", "x"), "type “x”", at(app).with(change))?.rule == rule, rule.rawValue)
    }
    // what the last step did: only the keys that keep a selection keep it in mind, and without a field before there is no new one
    let doer = Agents.Task(id: 1, caller: "", text: ""), somewhere = AXUIElementCreateApplication(getpid())
    func does(_ kind: String, _ text: String, _ field: AXUIElement? = nil) { _ = doer.doing(act(kind, text), at("Notes", Focus(role: "AXList")), field) { _ in (true, "") } }
    for (key, kept) in [("cmd+a", true), ("cmd+c", true), ("left", false), ("shift+left", true), ("cmd+b", true)] { does("key", key); precondition(doer.selecting == kept, key) }
    does("scroll", "down"); precondition(doer.selecting); does("type", "x"); precondition(!doer.selecting)
    does("key", "cmd+n"); precondition(doer.made == nil)
    does("key", "cmd+n", somewhere); precondition(doer.made != nil || Places().windows == nil); does("key", "left"); precondition(doer.made == nil)
    // what comes to the front with an open step is the owner's, also when the step fails; waiting brings nothing
    for kind in ["open_app", "open_url", "open_place"] { for ok in [true, false] {
        does("key", "cmd+n", somewhere); does("wait", ""); precondition(doer.made != nil || Places().windows == nil)
        _ = doer.doing(act(kind, "x"), Meets(), nil) { _ in (ok, "") }
        precondition(doer.made == nil, kind)
    } }
    // an app that gives no answer has not said that it has no windows and no tabs; one that has none has said so
    let silent = Places(AXUIElementCreateApplication(-1))
    precondition(silent.windows == nil && silent.tabs == nil && !silent.opened(by: doer))
    precondition(list(.cannotComplete, nil) == nil && list(.apiDisabled, nil) == nil && list(.noValue, nil)?.isEmpty == true && list(.attributeUnsupported, nil)?.isEmpty == true && list(.success, [somewhere] as CFArray)?.count == 1)
    precondition(pieces(["tidy up"], "x tidy up", without: NSRange(location: 8, length: 1), typed: "") == ["tidy u"] && pieces(["Mlk"], "Mlk", without: NSRange(location: 1, length: 1), typed: "il") == ["Milk"] && pieces(["Milk"], his as NSString, without: NSRange(location: 0, length: 0), typed: "Oh ") == ["Milk", "Oh "])
    // where nothing can be written there is nothing of the task's own
    for key in ["cmd+x", "cmd+z", "cmd+shift+z", "delete", "del"] { for app in ["Notes", "Finder"] { precondition(asks("key", key, at(app, Focus(role: "AXList"))) && asks("menu", "", at(app, Focus(role: "AXList")) { $0.item = key }, "choose Edit > X") && !asks("key", key, at("Notes")) && asks("key", key, at("Notes") { $0.foreign = true }), key) } }
    // Edit and Format items over something selected
    for step in ["Edit > Transformations > Make Upper Case", "Edit > Writing Tools > Make Concise", "Edit > Attach File…", "Format > Make Plain Text", "Insert > Table"] { precondition(asks("menu", "", at("Notes") { $0.foreign = true }, "choose " + step) && !asks("menu", "", at("Notes"), "choose " + step), step) }
    for (step, item) in [("Edit > Copy", "cmd+c"), ("Edit > Select All", "cmd+a"), ("Format > Font > Bold", "cmd+b"), ("View > Zoom In", nil)] { precondition(!asks("menu", "", at("Notes") { ($0.foreign, $0.item) = (true, item) }, "choose " + step), step) }
    // closing what the task did not open
    for m in [at("TextEdit"), at("Safari", Focus(role: "AXWebArea")), bar] { precondition(asks("key", "cmd+w", m) && !asks("key", "cmd+w", m.with { $0.mine = true }) && asks("key", "cmd+shift+w", m.with { $0.mine = true }) && asks("key", "cmd+alt+w", m.with { $0.mine = true })) }
    precondition(asks("menu", "", at("TextEdit") { $0.item = "cmd+w" }, "choose File > Close") && !asks("menu", "", at("TextEdit") { ($0.item, $0.mine) = ("cmd+w", true) }, "choose File > Close") && asks("menu", "", at("Safari"), "choose File > Close Other Tabs"))
    // in an app that is asked about once Return can send; menus
    precondition(asks("key", "return", at("WhatsApp")) && asks("key", "shift+return", at("WhatsApp")) && asks("type", "a\nb", at("WhatsApp")) && !asks("key", "return", at("TextEdit") { $0.document = "/x/a.txt" }))
    for key in ["return", "space"] { precondition(asks("key", key, at("TextEdit") { $0.menuOpen = true }) && asks("key", key, at("TextEdit", Focus(role: "AXMenuItem"))) && asks("key", key, bar.with { $0.menuOpen = true })) }
    for (kind, text) in [("type", "Restart"), ("type", "x"), ("key", "r"), ("key", "*")] { precondition(asks(kind, text, at("TextEdit") { $0.menuOpen = true }) && asks(kind, text, at("Notes", Focus(role: "AXMenuItem"))), text) }
    let layer = kCGWindowLayer as String, popUp = Int(CGWindowLevelForKey(.popUpMenuWindow))
    precondition(showsMenu(nil) && showsMenu([]) && showsMenu([[layer: 0], [layer: popUp]]) && !showsMenu([[layer: 0]]), "a menu, and nothing that tells")
    for key in ["down", "esc"] { precondition(!asks("key", key, at("TextEdit") { $0.menuOpen = true }), key) }
    for app in ["TextEdit", "Safari"] { for role in ["AXStaticText", "AXImage", "AXButton", "AXTextField", ""] { for kind in ["click", "click_xy"] { precondition(agentRisk(act(kind, ""), "click “x”", at(app) { ($0.menuOpen, $0.role) = (true, role) })?.rule == .openMenu, role) } } }
    for key in ["left", "right", "up", "down"] { precondition(mayOpenMenu(act("key", key), at("TextEdit")) && !mayOpenMenu(act("key", "cmd+" + key), at("TextEdit")), key) }
    // the keyboard is nowhere that can be read: in the page, and not in a text field
    for page in ["https://a.example", "favorites://"] {
        let lost = at("Google Chrome", Focus()) { ($0.inPage, $0.page) = (false, page) }
        for key in ["e", "j", "shift+3", "space", "return", "delete", "cmd+b", "cmd+x", "cmd+z"] { precondition(asks("key", key, lost), key) }
        for key in ["cmd+l", "cmd+t", "cmd+n", "tab", "down", "cmd+r", "cmd+c"] { precondition(!asks("key", key, lost), key) }
        precondition(asks("type", "ey", lost) && asks("key", "e", lost.with { ($0.role, $0.focus.role) = ("AXWindow", "AXWindow") }))
    }
    // links that are buttons
    precondition(linkPlace(["AXLink"]) == 0 && linkPlace(["AXStaticText", "AXLink", "AXGroup"]) == 1 && linkPlace(["AXButton", "AXLink"]) == nil && linkPlace(["AXImage", "AXButton", "AXGroup", "AXLink"]) == nil && linkPlace(["AXStaticText", "AXGroup"]) == nil)
    for (address, page) in [("https://a.example/x#", "https://a.example/y"), ("https://a.example/#!", "https://b.example/"), ("https://a.example/cart", "https://a.example/cart"), ("https://a.example/cart", "https://a.example/cart#top")] {
        precondition(asks("click", "", at("Safari") { ($0.link, $0.page) = (address, page) }) && asks("key", "return", at("Safari", Focus(role: "AXLink")) { ($0.link, $0.page) = (address, page) }) && asks("click", "", at("Safari") { ($0.link, $0.frames) = (address, [page]) }), address)
    }
    precondition(!asks("click", "", at("Safari") { ($0.link, $0.page) = ("https://a.example/cart#prices", "https://a.example/cart") })) // a table of contents
    // a frame is named beside its page, and has its own yes
    let framed = at("Safari", field) { $0.frames = ["https://b.example/pay"] }
    precondition(framed.place == "Safari · a.example · b.example" && firstTyping(act("type", "x"), "", framed)?.question == "type on a.example · b.example for this task" && firstTyping(act("type", "x"), "", framed)?.key != firstTyping(act("type", "x"), "", at("Safari", field))?.key && at("Safari") { $0.frames = ["https://a.example/x"] }.place == "Safari · a.example")
    // Return right after typing: the address bar must show it
    precondition(holds("https://a.example/x", "a.example/X ") && !holds("https://a.example", "127.0.0.1/x") && !holds("", "x") && holds("x", nil))
    // what cannot be read
    precondition(asks("click", "", at("Notes") { $0.link = unreadable }) && asks("click", "", at("Safari") { $0.link = unreadable }))
    // no false questions
    precondition(!asks("key", "cmd+n", at("TextEdit") { $0.dialog = true }) && asks("key", "cmd+n", at("Notes") { $0.dialog = true }) && !asks("key", "cmd+l", at("Safari") { $0.page = "favorites://" }))
    // the question says where, as Vesper read it
    precondition(at("Safari").place == "Safari · a.example" && at("Notes") { $0.page = nil }.place == "Notes" && at("TextEdit") { ($0.other, $0.page) = ("Tool", nil) }.place == "Tool")
    for page in ["chrome://downloads/", "chrome://settings", "devtools://x", "file:///x/x.html", "view-source:https://a.example", "about:debugging", "data:text/html,x", "chrome-extension://x/y"] { precondition(asks("click", "", at("Google Chrome") { $0.page = page }), page) }
    for page in ["about:blank", "chrome://newtab/", "chrome://new-tab-page/", "https://a.example"] { precondition(!asks("key", "cmd+l", at("Google Chrome") { $0.page = page }), page) }
    // a page whose address cannot be read is not an empty tab
    let steps = [("click", ""), ("click_xy", ""), ("key", "tab"), ("type", "x"), ("scroll", "down"), ("window", "left"), ("menu", "")]
    for page in [nil, ""] { for (kind, text) in steps { precondition(asks(kind, text, at("Google Chrome") { ($0.page, $0.item) = (page, "cmd+c") }, kind == "menu" ? "choose Edit > Copy" : nil), kind + text) } }
    for (kind, text) in steps where !kind.hasPrefix("click") && kind != "type" { precondition(!asks(kind, text, at("Google Chrome") { ($0.page, $0.item) = ("about:blank", "cmd+c") }, kind == "menu" ? "choose Edit > Copy" : nil), kind + text) }
    let blind = { (value: String?) in at("Google Chrome", field) { ($0.inPage, $0.page, $0.value) = (false, nil, value) } }
    precondition(!asks("click", "", blind(nil)) && !asks("type", "example.com", blind(nil)) && !asks("key", "cmd+a", blind(nil)) && !asks("key", "return", blind("example.com")) && asks("key", "return", blind("javascript:x()")) && asks("key", "return", blind(nil)))
    precondition(asks("scroll", "down", blind(nil)) && asks("window", "left", blind(nil)) && asks("menu", "", blind(nil), "choose Edit > Copy") && asks("key", "tab", at("Safari", Focus()) { ($0.inPage, $0.page) = (false, nil) }) && asks("type", "x", at("Google Chrome", field) { ($0.inPage, $0.page) = (false, "chrome://settings") }))
    // a page of no site: every step that edits in it asks, not only the first; what moves does not
    for page in ["about:blank", "favorites://", "chrome://newtab/"] { for (kind, text) in [("type", "x"), ("key", "x"), ("key", "delete"), ("key", "cmd+b"), ("menu", "")] {
        let m = at("Google Chrome", area) { $0.page = page }
        precondition(agentRisk(act(kind, text), "choose Edit > Undo", m)?.rule == .page && !asks("key", "down", m) && !asks(kind, text, m.with { $0.page = "HTTPS://a.example" }, "choose Edit > Undo"), page + text)
    } }
    // which page it sits in; a chain that was cut off does not make a radio button of a page one of the browser's tabs
    let deep = Array(repeating: "AXGroup", count: 200)
    let top = ["AXWindow", "AXApplication"]
    precondition(insidePage(["AXRadioButton", "AXWebArea", "AXGroup", "AXWebArea", "AXGroup"] + top) == (true, 3) && insidePage(["AXRadioButton"] + deep + ["AXWebArea"] + top) == (true, 201) && insidePage(["AXRadioButton", "AXTabGroup"] + top) == (false, nil))
    // a dialog the page has made is a part of it, and so is a page in a sheet; a window that is not the app's own is no end
    precondition(insidePage(["AXRadioButton", "AXWindow", "AXGroup", "AXWebArea"] + top) == (true, 3) && insidePage(["AXTextField", "AXWebArea", "AXSheet"] + top) == (true, 1) && insidePage(["AXButton", "AXSheet"] + top) == (false, nil))
    precondition(insidePage(["AXRadioButton", "AXWindow"]) == (true, nil) && insidePage(["AXRadioButton", "AXWindow", "AXGroup", "AXApplication"]) == (true, nil))
    // whose a frame is
    precondition(frameAddresses(["https://a.example"]) == [] && frameAddresses([]) == [] && frameAddresses([nil, "https://a.example"]) == [unreadable])
    let reached = Hosts()
    reached.look = { !$0.hasPrefix("in.") }
    func inFrames(_ pages: [String?]) -> (at: Meets, asks: Bool) {
        var m = at("Safari", field) { ($0.page, $0.frames) = (pages.last!.map(siteAddress), frameAddresses(pages)) }
        m.pageOut = m.out(reached)
        return (m, asks("type", "x", m))
    }
    // an empty frame is of the nearest one around it with an address, and every site on the way is named
    for empty in ["about:blank", "about:srcdoc", "ABOUT:BLANK#x"] {
        let inside = inFrames([empty, empty, "https://c.example/x", "https://b.example", "https://a.example"])
        precondition(!inside.asks && inside.at.site == "a.example · b.example · c.example" && !inFrames([empty, "https://a.example"]).asks && inFrames([empty, "https://in.example", "https://a.example"]).asks && inFrames([empty, nil, "https://a.example"]).asks, empty)
    }
    // blob: names its site, for a page as well; data: names nobody
    let blob = inFrames(["blob:https://b.example/1", "https://a.example"])
    precondition(!blob.asks && blob.at.site == "a.example · b.example" && inFrames(["BLOB:https://in.example/1", "https://a.example"]).asks && inFrames(["blob:https://b.example/1"]).at.site == "b.example")
    for none in ["data:text/html,https://b.example", "DATA:,x", "blob:null/1", "blob:data:x"] {
        for pages in [[none, "https://a.example"], ["about:blank", none, "https://a.example"]] { precondition(inFrames(pages).asks && inFrames(pages).at.place == "Safari · a.example · a part of the page without an address", none) }
    }
    // many frames do not push the last one out of the question
    precondition(agentQuestion(act("type", "x"), "x", "x", nil, inFrames((1...8).map { "https://\(String(repeating: "x", count: 60))\($0).example" }).at.place)!.hasSuffix("1.example"))
    precondition(asks("click", "", at("Google Chrome", field) { $0.page = "about:blank" }) && asks("click", "", at("Safari") { ($0.page, $0.link) = ("favorites://", "https://a.example/x") }))
    // the end of a host says whose it is
    let long = String(repeating: "www.bank.example.", count: 13) + "evil.example"
    precondition(at("Safari") { $0.page = "https://\(long)/x" }.place.hasSuffix(".evil.example") && at("Safari") { ($0.page, $0.frames) = ("https://\(long)/x", ["https://x\(long)"]) }.place.count < 200 && at("Safari") { ($0.app, $0.page) = (String(repeating: "x", count: 300), "https://a.example") }.place.hasSuffix("a.example"))
    precondition(agentQuestion(act("click", ""), "x", "x", nil, at("Safari") { $0.page = "https://\(long)/x" }.place)!.hasSuffix("evil.example") && firstTyping(act("type", "x"), "", at("Safari", field) { $0.page = "https://1\(long)" })?.key != firstTyping(act("type", "x"), "", at("Safari", field) { $0.page = "https://2\(long)" })?.key)
    precondition(shownAddress("https://bank.example" + String(repeating: "a", count: 400) + "@evil.example/x").hasPrefix("evil.example: https://bank") && shownAddress("https://a.example/x") == "https://a.example/x")
    precondition(insidePage(["AXRadioButton"] + deep) == (true, nil) && insidePage(["AXTextField", "AXWebArea", "AXGroup"]) == (true, nil) && insidePage([]) == (true, nil))
    // the page while the question was open
    let there = at("Google Chrome")
    func with(_ m: Meets, _ page: String?, _ value: String? = nil) -> Meets { var m = m; (m.page, m.value) = (page, value); return m }
    precondition(unchanged(press, there, there) && !unchanged(press, there, with(there, "https://b.example")) && !unchanged(press, there, with(there, nil)) && unchanged(press, with(there, nil), there) && !unchanged(act("click_xy", ""), with(there, nil), there) && !unchanged(act("scroll", "down"), with(there, nil), there)
        && !unchanged(press, with(there, nil), there.with { $0.role = "AXButton" }) && !unchanged(press, with(there, nil), there.with { $0.inPage = false }))
    precondition(unchanged(enter, bar, with(bar, nil)) && unchanged(enter, with(bar, nil), bar) && !unchanged(enter, bar, with(bar, "https://b.example")) && !unchanged(enter, bar, with(bar, nil, "javascript:x()")))
    precondition(!unchanged(act("menu", ""), bar, with(bar, nil)) && !unchanged(act("scroll", "down"), bar, with(bar, nil)))
    for link in ["zoommtg://x", "file:///etc/hosts", "http://localhost/x", "javascript:x()", "shortcuts://run"] { precondition(asks("click", "", at("Safari") { $0.link = link }) && asks("key", "return", at("Safari", Focus(role: "AXLink")) { $0.link = link }), link) }
    let link = { (address: String) in at("Safari", Focus(role: "AXLink")) { $0.link = address } }
    precondition(!asks("click", "", link("https://a.example/x")) && !asks("key", "return", link("https://a.example/x")) && asks("click", "", link("https://a.example/x").with { $0.goalOut = false }) && asks("click", "", link("https://a.example/delete/1")) && asks("click", "", link("https://a.example/x.dmg")))
    // this computer and private networks
    for host in ["localhost", "LOCALHOST.", "a.localhost", "127.0.0.1", "127.0.0.2", "127.1", "2130706433", "0x7f000001", "0177.0.0.1", "0.0.0.0", "0", "10.1.2.3", "172.16.0.1", "172.31.255.1", "192.168.1.1", "192.168.257", "169.254.169.254", "100.100.100.100", "::1", "[::1]", "::", "::ffff:127.0.0.1", "64:ff9b::a00:1", "fc00::1", "fd12::1", "fe80::1%en0", "printer.local", "box.tail1.ts.net", "198.18.0.1", "router", "１２７.0.0.1", "127。0。0。1", "local\u{ad}host", "127.0.0.1.", ""] {
        precondition(isLocal(host), host)
        precondition(!Hosts().out("http://\(host.contains("::") && !host.hasPrefix("[") ? "[\(host)]" : host)/"), host)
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
