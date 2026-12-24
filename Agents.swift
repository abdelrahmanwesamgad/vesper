// Other programs give Vesper tasks through a socket in the owner's own folder: one line of JSON in, one line back.
// Knows nothing of the screen: the app hands it closures, so the self-check drives a real socket without one.
import Cocoa
import Carbon.HIToolbox

final class Agents {
    /// One task of an agent. The worker, its caller's thread and the window all look at it.
    final class Task {
        let id: Int, caller: String, text: String, cancel = Cancel()
        private let lock = NSLock()
        private var steps: [String] = [], asked: String?, since: Date?, finished = false, ending: String?, reply = "", state: String?
        init(id: Int, caller: String, text: String) { (self.id, self.caller, self.text) = (id, caller, text) }
        private func sync<T>(_ work: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return work() }

        func add(_ step: String) { if step != "thinking…" { sync { steps.append(step) } } }
        /// run() came to its end by itself; without this its answer is the reason why not.
        func finish() { sync { finished = true } }
        var isFinished: Bool { sync { finished } }
        /// Stops the task. The first reason counts; a cancel without one was the owner's Stop.
        func end(_ why: String) { sync { if ending == nil { ending = why } }; cancel.cancel() }
        func question(_ what: String, _ ask: () -> Bool) -> Bool {
            sync { (asked, since) = (what, Date()) }
            let yes = ask() && !cancel.isSet
            sync { if yes { asked = nil } else if !cancel.isSet { ending = "refused" }; since = nil }
            return yes
        }
        /// When the question that is open now came up.
        var askedAt: Date? { sync { since } }
        var isOver: Bool { sync { state != nil } }
        func close(_ reply: String) {
            sync {
                self.reply = isNothing(reply) || reply.isEmpty ? "the AI found nothing to do in this text" : reply
                state = ending == "refused" ? "refused" : finished ? "done" : cancel.isSet ? ending ?? "stopped" : "failed"
            }
        }
        var answer: Answer {
            sync {
                var a = Answer(state: state ?? (since == nil ? "working" : "waiting"), id: String(id), steps: steps, by: caller)
                switch a.state {
                case "done": a.result = reply
                case "failed": a.error = reply
                case "refused": a.error = "The owner said no, or did not answer in time."; a.asked = asked
                case "timeout": a.error = "The time limit was reached and the task was stopped."
                case "stopped": a.error = "The task was stopped."
                default: a.asked = since == nil ? nil : asked
                }
                a.untrusted = !steps.isEmpty || a.asked != nil || ["done", "failed"].contains(a.state)
                return a
            }
        }
    }
    struct Answer {
        var state = "done", id: String?, steps: [String] = [], result: String?, error: String?, asked: String?, by: String?, screen: String?, untrusted = false
        var line: Data {
            let all: [String: Any?] = ["v": 1, "state": state, "id": id, "steps": steps, "result": result, "error": error, "asked": asked, "by": by, "screen": screen, "untrusted": untrusted]
            return try! JSONSerialization.data(withJSONObject: all.mapValues { $0 ?? NSNull() }, options: .withoutEscapingSlashes) + [10]
        }
    }
    private struct Request: Decodable { let v: Int, op: String, text: String?, limit: Int?, caller: String? }

    /// The switch in Settings. Read from the settings file alone: an argument "-agents YES" would count for UserDefaults.bool.
    static var allowed: Bool { UserDefaults.standard.persistentDomain(forName: Bundle.main.bundleIdentifier ?? "")?["agents"] as? Bool ?? false }
    static let home = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Vesper")

    private let folder: URL, record: URL
    private var path: String { folder.appendingPathComponent("agents.sock").path }
    /// Takes the screen for the task; false: the owner is using Vesper.
    var take: (Task) -> Bool = { _ in true }
    /// Runs the task to its end. Its questions must go through task.question.
    var work: (Task) -> String = { _ in "" }
    /// Gives the screen back.
    var over: (Task, String) -> Void = { _, _ in }
    var ownerBusy: () -> Bool = { false }
    /// The screen as text, or why not.
    var look: () -> (text: String?, why: String) = { (nil, "") }
    var silence = 5.0, patience = 600.0 // seconds for a request to arrive, and for the owner to answer a question

    private let lock = NSLock()
    private var source: DispatchSourceRead?, callers = 0, count = 0, current: Task?, last: Task?
    private func sync<T>(_ work: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return work() }

    init(folder: URL, record: URL) { (self.folder, self.record) = (folder, record) }

    // MARK: the socket

    private static func address(_ path: String) -> sockaddr_un? {
        var a = sockaddr_un()
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: a.sun_path) else { return nil }
        a.sun_family = sa_family_t(AF_UNIX)
        a.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        withUnsafeMutableBytes(of: &a.sun_path) { $0.copyBytes(from: bytes) }
        return a
    }
    /// A socket that is connected to path, or nil.
    static func call(_ path: String) -> Int32? {
        guard var a = address(path) else { return nil }
        let s = socket(AF_UNIX, SOCK_STREAM, 0)
        _ = fcntl(s, F_SETFD, FD_CLOEXEC)
        let ok = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(s, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } } == 0
        if !ok { close(s); return nil }
        return s
    }
    /// Opens the socket; says why if it cannot.
    func start() -> String? {
        guard var a = Agents.address(path) else { return "the path of the socket is too long" }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        var s = stat()
        guard lstat(folder.path, &s) == 0, s.st_mode & S_IFMT == S_IFDIR, s.st_uid == geteuid(), chmod(folder.path, 0o700) == 0 else { return "the folder of the socket is not the owner's own" }
        if lstat(path, &s) == 0 {
            guard s.st_mode & S_IFMT == S_IFSOCK, s.st_uid == geteuid() else { return "something else is in the place of the socket" }
            if let other = Agents.call(path) { close(other); return "another Vesper already listens" }
            unlink(path) // left behind by a Vesper that was killed
        }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        _ = fcntl(fd, F_SETFD, FD_CLOEXEC)
        _ = fcntl(fd, F_SETFL, O_NONBLOCK)
        let bound = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } } == 0
        guard bound, chmod(path, 0o600) == 0, listen(fd, 8) == 0 else { // nobody can connect before listen
            let why = String(cString: strerror(errno))
            close(fd)
            if bound { unlink(path) }
            return why
        }
        let source = DispatchSource.makeReadSource(fileDescriptor: fd, queue: DispatchQueue(label: "agents"))
        source.setEventHandler { [weak self] in self?.answerTheDoor(fd) }
        source.setCancelHandler { close(fd) }
        self.source = source
        source.resume()
        return nil
    }
    func stop() {
        guard let source else { return }
        unlink(path)
        source.cancel()
        self.source = nil
        sync { current }?.end("stopped")
    }

    private func answerTheDoor(_ fd: Int32) {
        let c = accept(fd, nil, nil)
        guard c >= 0 else { usleep(10_000); return }
        _ = fcntl(c, F_SETFD, FD_CLOEXEC)
        _ = fcntl(c, F_SETFL, 0) // it has O_NONBLOCK from the listening one
        var on: Int32 = 1, patient = timeval(tv_sec: 5, tv_usec: 0), uid: uid_t = 0, gid: gid_t = 0
        setsockopt(c, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        setsockopt(c, SOL_SOCKET, SO_SNDTIMEO, &patient, socklen_t(MemoryLayout<timeval>.size))
        guard getpeereid(c, &uid, &gid) == 0, uid == geteuid(), sync({ if callers >= 8 { return false }; callers += 1; return true }) else { close(c); return }
        Thread.detachNewThread { self.serve(c) }
    }
    private func hangUp(_ c: Int32) { close(c); sync { callers -= 1 } }
    private func send(_ c: Int32, _ answer: Answer) {
        var rest = answer.line
        while !rest.isEmpty {
            let n = rest.withUnsafeBytes { write(c, $0.baseAddress, $0.count) }
            if n <= 0 { return }
            rest = Data(rest.dropFirst(n))
        }
    }
    /// The first line; more than 64 KB comes back as it is, without its end. nil: hung up, or too slow.
    private func hear(_ c: Int32) -> Data? {
        var got = Data(), room = [UInt8](repeating: 0, count: 65_536)
        let until = Date().addingTimeInterval(silence)
        while got.count <= 65_536 {
            var p = pollfd(fd: c, events: Int16(POLLIN), revents: 0)
            let left = until.timeIntervalSinceNow
            guard left > 0, poll(&p, 1, Int32(left * 1000) + 1) > 0 else { return nil }
            let n = read(c, &room, room.count)
            guard n > 0 else { return nil }
            got += room[..<n]
            if let end = got.firstIndex(of: 10) { return Data(got[..<end]) }
        }
        return got
    }
    /// Waits up to 0.1 s; true when the caller has gone.
    private func gone(_ c: Int32) -> Bool {
        var p = pollfd(fd: c, events: Int16(POLLIN), revents: 0), junk = [UInt8](repeating: 0, count: 4096)
        guard poll(&p, 1, 100) > 0 else { return false }
        let n = recv(c, &junk, junk.count, MSG_DONTWAIT)
        return n == 0 || (n < 0 && errno != EAGAIN)
    }

    // MARK: requests

    private func serve(_ c: Int32) {
        guard let line = hear(c) else { hangUp(c); return }
        func answer(_ a: Answer, _ caller: String, _ op: String = "?", _ text: String = "") {
            note("\(caller) \(op)\(text.isEmpty ? "" : " " + Agents.hidden(text)) -> \(a.state)") // first, so that whoever has the answer finds it in the log
            send(c, a); hangUp(c)
        }
        let r = line.count > 65_536 ? nil : try? JSONDecoder().decode(Request.self, from: line)
        let caller = Agents.name(r?.caller ?? "") ?? Agents.program(c)
        guard let r, r.v == 1 else { answer(Answer(state: "failed", error: line.count > 65_536 ? "the request is longer than 64 KB" : r == nil ? "this is no request Vesper understands" : "Vesper speaks version 1 only"), caller); return }
        switch r.op {
        case "do":
            let text = (r.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines), limit = r.limit ?? 120
            guard !text.isEmpty, text.unicodeScalars.count <= 4000 else { answer(Answer(state: "failed", error: "text must have 1 to 4000 characters"), caller, r.op); return }
            guard (1...600).contains(limit) else { answer(Answer(state: "failed", error: "limit must be 1 to 600 seconds"), caller, r.op, text); return }
            let (task, by) = begin(caller, text)
            guard let task else { answer(Answer(state: "busy", by: by), caller, r.op, text); return }
            watch(task, Double(limit), c) { answer($0, caller, r.op, text) }
        case "screen":
            if let by = sync({ current?.caller }) ?? (ownerBusy() ? "owner" : nil) { answer(Answer(state: "busy", by: by), caller, r.op); return }
            let (screen, why) = look()
            answer(screen == nil ? Answer(state: "failed", error: why) : Answer(screen: screen, untrusted: true), caller, r.op)
        case "status":
            if let now = sync({ current })?.answer, now.state == "working" || now.state == "waiting" { answer(Answer(id: now.id, steps: now.steps, result: now.state, asked: now.asked, by: now.by, untrusted: now.untrusted), caller, r.op); return }
            if ownerBusy() { answer(Answer(state: "busy", by: "owner"), caller, r.op); return }
            var idle = Answer(result: "idle")
            if let before = sync({ last })?.answer {
                (idle.id, idle.by, idle.asked, idle.untrusted) = (before.id, before.by, before.asked, true)
                idle.steps = before.steps + [before.result ?? before.error ?? before.state]
            }
            answer(idle, caller, r.op)
        case "stop":
            let task = sync { current }
            task?.end("stopped")
            answer(Answer(id: task.map { String($0.id) }, result: task == nil ? "no agent is using Vesper" : "stopped", by: task?.caller), caller, r.op)
        default: answer(Answer(state: "failed", error: "unknown op"), caller)
        }
    }
    /// The task, already at work, or who is using Vesper.
    private func begin(_ caller: String, _ text: String) -> (Task?, by: String?) {
        let (new, by) = sync { () -> (Task?, String?) in
            if let current { return (nil, current.caller) }
            count += 1
            current = Task(id: count, caller: caller, text: text)
            return (current, nil)
        }
        guard let task = new else { return (nil, by) }
        guard take(task) else { sync { current = nil }; return (nil, "owner") }
        DispatchQueue.global().async {
            let reply = task.cancel.isSet ? "" : self.work(task)
            self.over(task, reply)
            self.sync { (self.current, self.last) = (nil, task); task.close(reply) }
        }
        return (task, nil)
    }
    /// Stays with the task until it is over, also when its caller already has the answer "waiting".
    private func watch(_ task: Task, _ limit: Double, _ c: Int32, _ answer: (Answer) -> Void) {
        var answered = false, until = Date().addingTimeInterval(limit)
        while !task.isOver {
            if answered { usleep(100_000) } else if gone(c) { task.end("stopped"); usleep(100_000) }
            let asked = task.askedAt
            if let asked, Date().timeIntervalSince(asked) > patience { task.end("refused") }
            if asked != nil, answered { until = Date().addingTimeInterval(limit) } // after a late yes it has its time again
            if Date() < until || task.isOver { continue }
            if asked == nil { task.end("timeout"); continue }
            let now = task.answer
            if now.state == "waiting" { answer(now); answered = true }
        }
        if !answered { answer(task.answer) }
    }

    // MARK: names and the log

    /// 40 visible characters of a name; nil if there are none. "owner" means the owner.
    static func name(_ s: String) -> String? {
        let seen = oneLine(s).unicodeScalars.filter { ![.control, .format, .privateUse, .unassigned, .lineSeparator, .paragraphSeparator].contains($0.properties.generalCategory) }
        let name = String(String.UnicodeScalarView(seen)).trimmingCharacters(in: .whitespaces).unicodeScalars.prefix(40)
        return name.isEmpty ? nil : String(name).lowercased() == "owner" ? "an agent" : String(name)
    }
    /// What started the program at the other end.
    private static func program(_ c: Int32) -> String {
        var pid: pid_t = 0, size = socklen_t(MemoryLayout<pid_t>.size), info = proc_bsdinfo(), room = [CChar](repeating: 0, count: 256)
        guard getsockopt(c, SOL_LOCAL, LOCAL_PEERPID, &pid, &size) == 0,
              proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, Int32(MemoryLayout<proc_bsdinfo>.size)) > 0,
              proc_name(pid_t(info.pbi_ppid), &room, UInt32(room.count)) > 0 else { return "an agent" }
        return name(String(cString: room)) ?? "an agent"
    }
    private static let quoted = try! NSRegularExpression(pattern: "\"[^\"]*(\"|$)|[“”„][^“”]*([“”]|$)|«[^»]*(»|$)|‹[^›]*(›|$)|`[^`]*(`|$)|(?<!\\w)['‘‚].*?(['’‘](?!\\w)|$)", options: [])
    /// The words of the twelve languages after which something secret or private follows.
    private static let follows = try! NSRegularExpression(pattern: "\\b(typ|writ|enter|code|kode|código|codigo|codice|kod|код|tipp|schreib|gib|tap(e|er|ez)\\b|saisi|[ée]cri|escr[ií]b|teclea|introdu|scriv|digit|inseri|schrijf|schrijv|voer|wpis|wprowad|napisz|pisz|escrev|напиш|пиши|введ|ввод|вводи|напечат|печата|набер|набир|надрук|уведи|впиши)\\w*|اكتب|كتابة|أدخل|ادخل|رمز|كود", options: .caseInsensitive)
    /// Words that can also stand behind the secret: "hunter2 as the password", "merhaba yaz", "Hallo eingeben".
    private static let around = try! NSRegularExpression(pattern: "\\b(passw|passc|passp|pwd|pin|pins|pincode|pin-?код|пин|пін|парол|kennw|contraseñ|contrasen|clave|mots? de passe|mdp|parola|parole|wachtw|hasł|hasel|haseł|senha|palavras?-passe|şifre|sifre|yaz|eingeb|einzugeb|eintipp|eintrag|schreiben|typen|invoer)(?<!\\bpin|\\bpins)\\w*|\\bpins?\\b|كلم(ة|ات) (ال)?(سر|مرور)|الرقم السري|رقم سري", options: .caseInsensitive)
    /// The text of a task for the log.
    static func hidden(_ text: String) -> String {
        var s = oneLine(text)
        if around.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)) != nil { return "[hidden]" }
        s = quoted.stringByReplacingMatches(in: s, range: NSRange(s.startIndex..., in: s), withTemplate: "[hidden]")
        if let m = follows.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)), let r = Range(m.range, in: s), r.upperBound < s.endIndex { s = s[..<r.upperBound] + " [hidden]" }
        return s
    }
    private let recording = NSLock()
    private func note(_ line: String) {
        recording.lock(); defer { recording.unlock() }
        let fd = open(record.path, O_RDWR | O_CREAT | O_APPEND | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { return }
        let h = FileHandle(fileDescriptor: fd, closeOnDealloc: true), new = Data("\(ISO8601DateFormatter().string(from: Date())) \(line)\n".utf8)
        fchmod(fd, 0o600)
        if let size = try? h.seekToEnd(), size + UInt64(new.count) > 1_000_000 { // the older half goes
            try? h.seek(toOffset: size / 2)
            let rest = (try? h.readToEnd()) ?? Data()
            try? h.truncate(atOffset: 0)
            try? h.write(contentsOf: rest.drop { $0 != 10 }.dropFirst())
        }
        try? h.write(contentsOf: new)
    }
}

// MARK: - what no agent may do, whatever the owner would answer

let onlyTheOwner = "Vesper's own windows are only for the owner"
/// Why an agent may not see what is in front; nil if it may.
func closedToAgents() -> String? {
    if systemPromptOpen() { return "macOS is asking the owner something" }
    if [keyboardPid(), NSWorkspace.shared.frontmostApplication?.processIdentifier].contains(getpid()) { return onlyTheOwner }
    let at = frontPlace()
    return secretsInFront() || (named(at.app, browsers) && secretPage(webPage()?.url, at.window)) ? "passwords are in front" : nil
}
func closedToAgents(_ a: Action, _ corner: CGPoint = .zero) -> String? {
    if a.kind == "open_app", a.text.lowercased().contains("vesper") { return onlyTheOwner }
    if a.kind == "open_app", address(a, []) == nil { return "no app named \(a.text)" }
    if a.kind == "key", let (code, flags) = parseKey(a.text), Int(code) == kVK_Space, [.maskAlternate, [.maskShift, .maskAlternate], [.maskControl, .maskShift]].contains(flags) { return onlyTheOwner } // Vesper's shortcuts
    if a.kind == "click_xy", isOurs(CGPoint(x: CGFloat(a.x) + corner.x, y: CGFloat(a.y) + corner.y)) { return onlyTheOwner }
    return ["open_app", "open_url", "open_place"].contains(a.kind) || sparesDrawing(a) ? nil : closedToAgents()
}
/// The address a step leads to, or the path of the app it opens; nil if it has none.
func address(_ a: Action, _ elements: [Element]) -> String? {
    switch a.kind {
    case "open_url": return a.text
    case "open_app": return NSWorkspace.shared.fullPath(forApplication: a.text) // where `open -a` finds it
    case "click": return elements.indices.contains(a.target) ? (attr(elements[a.target].ax, "AXURL") as? URL)?.absoluteString : nil
    default: return nil
    }
}
/// What an agent's step needs a yes for on top of stepRisk: its words are not the owner's, and it may sit in a sandbox that Vesper must not open.
func agentRisk(_ a: Action, _ step: String, _ app: String, _ f: Focus, address: String?, inDock: Bool = false) -> String? {
    let asks = "\(step) in \(app)"
    if touchesWindow(a) {
        // whatever runs what it is given; also without Return, a pasted text can hold one
        if isTerminal(app) || f.label.lowercased().contains("terminal") || named(app, ["spotlight", "raycast", "alfred", "launchbar", "launcher", "automator"]) || ["Script Editor", "Shortcuts", "System Settings"].contains(app) { return asks }
        let key = a.kind == "key" ? parseKey(a.text) : nil
        // whether the clipboard holds a line break is not looked up: macOS would ask the owner whether Vesper may read it
        if !f.writing, key.map({ $0.0 == 9 && $0.1.contains(.maskCommand) }) == true || (a.kind == "menu" && step.localizedCaseInsensitiveContains("paste")) { return asks }
        // Finder does not say from which folder: every file or program it opens
        if app == "Finder", key.map({ $0.1.contains(.maskCommand) && !$0.1.contains(.maskShift) && [31, 125].contains($0.0) }) == true || (["menu", "click", "click_xy"].contains(a.kind) && step.range(of: "\\bopen\\b", options: [.regularExpression, .caseInsensitive]) != nil) { return asks }
        if inDock { return step + " in the Dock" }
        if a.kind == "type", named(app, browsers), a.text.range(of: "^\\s*(?!https?:)[a-z][a-z0-9+.-]*:\\S", options: [.regularExpression, .caseInsensitive]) != nil { return asks }
    }
    guard let address else { return nil }
    if a.kind == "open_app" {
        let path = URL(fileURLWithPath: address).resolvingSymlinksInPath().path + "/"
        return [NSHomeDirectory() + "/Downloads/", "/Volumes/", "/tmp/", "/private/tmp/", "/var/", "/private/var/"].contains { path.lowercased().hasPrefix($0.lowercased()) } ? "open \(address)" : nil
    }
    return ["http", "https"].contains(URL(string: address)?.scheme?.lowercased() ?? "") ? nil : "open \(address.prefix(300))"
}
/// The question about an agent's step, nil if there is none. The step itself comes first and says how much of it is not shown: the agent can make the AI's words as long as it likes.
func agentQuestion(_ a: Action, _ risk: String?, _ step: String, _ announced: String?) -> String? {
    guard risk != nil || announced != nil else { return nil }
    func line(_ s: String) -> String { String(String.UnicodeScalarView(oneLine(s).unicodeScalars.filter { ![.control, .format].contains($0.properties.generalCategory) })) }
    let what = line(risk ?? step), said = line(announced ?? "")
    return String(what.prefix(400)) + (["type", "open_url"].contains(a.kind) && a.text.count > 200 || what.count > 400 ? "\n\nThis is only the start of it: \(max(a.text.count, what.count)) characters" : "")
        + (said.isEmpty ? "" : "\n\nThe AI says: “\(said.prefix(150))”")
}
func isInDock(_ a: Action, _ corner: CGPoint) -> Bool {
    var e: AXUIElement?, pid: pid_t = 0
    guard a.kind == "click_xy", AXUIElementCopyElementAtPosition(AXUIElementCreateSystemWide(), Float(CGFloat(a.x) + corner.x), Float(CGFloat(a.y) + corner.y), &e) == .success, let e else { return false }
    AXUIElementGetPid(e, &pid)
    return NSRunningApplication(processIdentifier: pid)?.bundleIdentifier == "com.apple.dock"
}
func screenForAgents() -> (text: String?, why: String) {
    if !AXIsProcessTrusted() { return (nil, noAccess) }
    func closed() -> String? { closedToAgents() ?? (inPassword() ? "the keyboard is on a password field" : nil) }
    if let why = closed() { return (nil, why) }
    let text = readScreen().text
    if let why = closed() { return (nil, why) } // it may have come to the front meanwhile
    return (text, "")
}

// MARK: - self-check

func agentsSelftest() {
    let box = FileManager.default.temporaryDirectory.appendingPathComponent("va\(getpid())"), folder = box.appendingPathComponent("v"), path = folder.appendingPathComponent("agents.sock").path
    let record = box.appendingPathComponent("agents.log")
    try! FileManager.default.createDirectory(at: box, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: box) }
    func hear(_ s: Int32) -> [String: Any]? { // up to the end: the server closes
        var all = Data(), room = [UInt8](repeating: 0, count: 65_536)
        while true { let n = read(s, &room, room.count); if n <= 0 { break }; all += room[..<n] }
        close(s)
        return all.last == 10 && all.filter { $0 == 10 }.count == 1 ? try? JSONSerialization.jsonObject(with: all) as? [String: Any] : nil
    }
    func say(_ line: String) -> Int32 {
        let s = Agents.call(path)!
        var on: Int32 = 1
        setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
        _ = Data((line + "\n").utf8).withUnsafeBytes { write(s, $0.baseAddress, $0.count) }
        return s
    }
    func state(_ line: String) -> String? { hear(say(line))?["state"] as? String }
    func soon(_ what: String, _ ok: () -> Bool) { let until = Date().addingTimeInterval(5); while !ok() { precondition(Date() < until, what); usleep(20_000) } }

    let agents = Agents(folder: folder, record: record)
    let lock = NSLock()
    var verdict: Bool?, asked: [String] = [], stopped = 0, owner = false
    func locked<T>(_ work: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return work() }
    agents.silence = 0.5
    agents.ownerBusy = { locked { owner } }
    agents.take = { _ in !locked { owner } }
    agents.look = { ("0 Button OK", "") }
    agents.work = { task in
        task.add("thinking…"); task.add("opened TextEdit")
        if task.text.contains("slow") { while !task.cancel.isSet { usleep(10_000) }; locked { stopped += 1 }; return "Stopped." }
        if task.text.contains("pay"), !task.question("click “Pay now”", {
            locked { asked.append(task.caller) }
            while !task.cancel.isSet { if let v = locked({ verdict }) { return v }; usleep(10_000) }
            return false
        }) { return task.cancel.isSet ? "Stopped." : "Cancelled." }
        if task.text.contains("broken") { return "I gave up after 15 steps." }
        task.finish()
        return "Done."
    }
    // off: nothing is there
    precondition(Agents.call(path) == nil && !FileManager.default.fileExists(atPath: path))
    // a link in the place of the socket, or of its folder
    try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let bait = box.appendingPathComponent("bait")
    try! Data("x".utf8).write(to: bait)
    try! FileManager.default.createSymbolicLink(at: URL(fileURLWithPath: path), withDestinationURL: bait)
    precondition(agents.start() != nil && (try? Data(contentsOf: bait)) == Data("x".utf8))
    unlink(path)
    symlink(folder.path, box.path + "/link")
    let others = [box.appendingPathComponent("link"), box.appendingPathComponent(String(repeating: "x", count: 100)), folder].map { Agents(folder: $0, record: record) }
    precondition(others[0].start() != nil && others[1].start() != nil)

    precondition(agents.start() == nil)
    var s = stat()
    precondition(lstat(path, &s) == 0 && s.st_mode & 0o777 == 0o600 && lstat(folder.path, &s) == 0 && s.st_mode & 0o777 == 0o700)
    precondition(others[2].start() == "another Vesper already listens")
    // a normal task: every key is there
    let done = hear(say(#"{"v":1,"op":"do","text":"open TextEdit","caller":"Claude\u202e Code\n"}"#))!
    precondition(Set(done.keys) == ["v", "state", "id", "steps", "result", "error", "asked", "by", "screen", "untrusted"] && done["state"] as? String == "done" && done["id"] as? String == "1")
    precondition(done["steps"] as? [String] == ["opened TextEdit"] && done["result"] as? String == "Done." && done["by"] as? String == "Claude Code" && done["error"] is NSNull && done["untrusted"] as? Bool == true)
    let idle = hear(say(#"{"v":1,"op":"status"}"#))!
    precondition(idle["state"] as? String == "done" && idle["result"] as? String == "idle" && idle["steps"] as? [String] == ["opened TextEdit", "Done."] && idle["id"] as? String == "1")
    precondition(state(#"{"v":1,"op":"do","text":"broken"}"#) == "failed")
    precondition(hear(say(#"{"v":1,"op":"screen"}"#))?["screen"] as? String == "0 Button OK")
    // what is no request
    for junk in ["", "x", "[]", "{}", #"{"v":2,"op":"status"}"#, #"{"v":1,"op":"allow"}"#, #"{"v":1,"op":"do"}"#, #"{"v":1,"op":"do","text":"  "}"#, #"{"v":1,"op":"do","text":"a","limit":0}"#, #"{"v":1,"op":"do","text":"a","limit":601}"#,
                 #"{"v":1,"op":"do","text":"\#(String(repeating: "a", count: 4001))"}"#, String(repeating: "a", count: 70_000), String(repeating: "a", count: 300_000)] { precondition(state(junk) == "failed", String(junk.prefix(60))) }
    // one that says nothing is dropped, and holds up nobody
    let silent = Agents.call(path)!, since = Date()
    precondition(state(#"{"v":1,"op":"status"}"#) == "done" && Date().timeIntervalSince(since) < 0.4)
    precondition(hear(silent) == nil && Date().timeIntervalSince(since) < 3)
    // eight at once, the ninth is turned away
    agents.silence = 3
    let many = (1...8).map { _ in Agents.call(path)! }
    usleep(200_000)
    precondition(hear(say(#"{"v":1,"op":"status"}"#)) == nil)
    many.forEach { close($0) }
    soon("room again") { state(#"{"v":1,"op":"status"}"#) == "done" }
    // busy, stop midway, the owner's Stop, the limit, and a caller that hangs up
    let slow = say(#"{"v":1,"op":"do","text":"slow","caller":"A"}"#)
    soon("it works") { hear(say(#"{"v":1,"op":"status"}"#))?["result"] as? String == "working" }
    let second = hear(say(#"{"v":1,"op":"do","text":"open TextEdit","caller":"B"}"#))!
    precondition(second["state"] as? String == "busy" && second["by"] as? String == "A" && state(#"{"v":1,"op":"screen"}"#) == "busy")
    precondition(state(#"{"v":1,"op":"stop"}"#) == "done" && hear(slow)?["state"] as? String == "stopped")
    agents.over = { _, _ in }
    let take = agents.take
    agents.take = { task in DispatchQueue.global().asyncAfter(deadline: .now() + 0.2) { task.cancel.cancel() }; return true } // as App.stopNow does
    precondition(state(#"{"v":1,"op":"do","text":"slow"}"#) == "stopped")
    agents.take = take
    precondition(state(#"{"v":1,"op":"do","text":"slow","limit":1}"#) == "timeout")
    let before = locked { stopped }
    let leaving = say(#"{"v":1,"op":"do","text":"slow"}"#)
    usleep(200_000)
    close(leaving)
    soon("it stops when the caller hangs up") { locked { stopped } == before + 1 }
    soon("free again") { state(#"{"v":1,"op":"do","text":"open TextEdit"}"#) == "done" }
    // the owner uses Vesper: no task, and no agent can stop that
    locked { owner = true }
    let mine = hear(say(#"{"v":1,"op":"do","text":"open TextEdit"}"#))!, now = hear(say(#"{"v":1,"op":"status"}"#))!
    precondition(mine["state"] as? String == "busy" && mine["by"] as? String == "owner" && now["state"] as? String == "busy" && now["by"] as? String == "owner" && (now["steps"] as? [String])?.isEmpty == true)
    precondition(hear(say(#"{"v":1,"op":"stop"}"#))?["result"] as? String == "no agent is using Vesper")
    locked { owner = false }
    // a question: still open at the limit, seen by status, then a late yes
    let waiting = hear(say(#"{"v":1,"op":"do","text":"pay","limit":1,"caller":"A"}"#))!
    precondition(waiting["state"] as? String == "waiting" && waiting["asked"] as? String == "click “Pay now”")
    let open = hear(say(#"{"v":1,"op":"status"}"#))!
    precondition(open["state"] as? String == "done" && open["result"] as? String == "waiting" && open["asked"] as? String == "click “Pay now”" && open["by"] as? String == "A")
    usleep(1_300_000) // past its limit once more: the question stays
    precondition(state(#"{"v":1,"op":"do","text":"open TextEdit"}"#) == "busy")
    locked { verdict = true }
    soon("the late yes counts") { (hear(say(#"{"v":1,"op":"status"}"#))?["steps"] as? [String])?.last == "Done." }
    locked { verdict = false }
    let no = hear(say(#"{"v":1,"op":"do","text":"pay"}"#))!
    precondition(no["state"] as? String == "refused" && no["asked"] as? String == "click “Pay now”")
    locked { verdict = nil }
    agents.patience = 0.3
    precondition(state(#"{"v":1,"op":"do","text":"pay"}"#) == "refused") // nobody answered
    agents.patience = 600
    // "never ask" is on: that is for the owner's own commands. Only in this process, nothing is saved
    let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
    UserDefaults.standard.setVolatileDomain(arguments.merging(["bypass": true, "agents": true]) { $1 }, forName: UserDefaults.argumentDomain)
    let task = Agents.Task(id: 1, caller: "A", text: "")
    precondition(!App.mustAsk(nil) && App.mustAsk(task))
    precondition(UserDefaults.standard.bool(forKey: "agents") && Agents.allowed == (UserDefaults.standard.persistentDomain(forName: Bundle.main.bundleIdentifier ?? "")?["agents"] as? Bool ?? false)) // an argument does not turn it on
    UserDefaults.standard.setVolatileDomain(arguments, forName: UserDefaults.argumentDomain)
    // no shortcut past the questions: the owner's words open Calculator at once, an agent's go to the AI. This one is stopped before it gets there
    var shown: [String] = []
    task.cancel.cancel()
    precondition(instant("open calculator") != nil && sideBySide("put Safari on the left and TextEdit on the right") != nil)
    for text in ["open calculator", "put Safari on the left and TextEdit on the right"] { _ = run(text, cancel: task.cancel, agent: task, status: { shown.append($0) }, confirm: { shown.append($0); return true }) }
    precondition(shown.isEmpty && !task.isFinished && memory.isEmpty)
    let act = { (kind: String, text: String) in Action(kind: kind, target: 0, text: text, x: 0, y: 0) }
    precondition(closedToAgents(act("open_app", "Vesper.app")) != nil && ["alt+space", "shift+option+space", "ctrl+shift+space"].allSatisfy { closedToAgents(act("key", $0)) != nil } && closedToAgents(act("open_app", "TextEdit")) == nil)
    // what an agent is asked about on top; for the owner the same steps are as before
    let page = Focus(role: "AXWebArea"), field = Focus(role: "AXTextArea"), home = NSHomeDirectory()
    func asks(_ kind: String, _ text: String, _ app: String, _ f: Focus = field, _ address: String? = nil, step: String? = nil, dock: Bool = false) -> Bool {
        let a = act(kind, text), step = step ?? "\(kind) \(text)"
        precondition(kind == "type" || stepRisk(a, step, app, app == "System Settings" ? "Appearance" : "") == nil, "\(text) in \(app) is no question for the owner")
        return agentRisk(a, step, app, f, address: address, inDock: dock) != nil
    }
    for app in ["Terminal", "iTerm2", "Script Editor", "Shortcuts", "Spotlight", "Raycast", "Alfred", "System Settings"] { precondition(asks("click", "", app, step: "click “Bold”") && asks("key", "cmd+v", app) && asks("key", "tab", app) && (app == "Terminal" || app == "iTerm2" || asks("menu", "View > Bigger", app, step: "choose View > Bigger")), app) }
    precondition(asks("type", "ls", "Terminal") && asks("type", "ls", "Code", Focus(role: "AXTextArea", label: "Terminal 1, zsh")) && !asks("type", "ls", "Code") && !asks("key", "tab", "TextEdit") && !asks("click", "", "Safari", step: "click “Bold”"))
    precondition(asks("key", "cmd+v", "Safari", page) && asks("key", "cmd+shift+v", "Notes", page) && !asks("key", "cmd+v", "Notes") && !asks("key", "cmd+c", "Safari", page) && asks("menu", "Edit > Paste", "Notes", page, step: "choose Edit > Paste") && !asks("menu", "Edit > Paste", "Notes", step: "choose Edit > Paste"))
    precondition(asks("key", "cmd+o", "Finder", page) && asks("key", "cmd+down", "Finder", page) && asks("menu", "File > Open", "Finder", page, step: "choose File > Open") && !asks("key", "cmd+shift+n", "Finder", page) && !asks("key", "cmd+shift+o", "Finder", page) && !asks("key", "cmd+o", "TextEdit"))
    precondition(asks("open_app", "Tool", "Finder", page, home + "/Downloads/Tool.app") && asks("open_app", "Tool", "Finder", page, "/Volumes/Tool/Tool.app") && asks("open_app", "Tool", "Finder", page, "/private/tmp/Tool.app") && !asks("open_app", "Notes", "Finder", page, "/System/Applications/Notes.app"))
    precondition(asks("open_url", "file:///etc/hosts", "Safari", page, "file:///etc/hosts") && !asks("open_url", "https://example.com", "Safari", page, "https://example.com") && asks("click", "", "Safari", page, "zoommtg://x", step: "click “Join”") && asks("type", "file:///etc", "Safari") && !asks("type", "Note: hello", "Safari") && !asks("type", "https://example.com", "Safari"))
    precondition(asks("click_xy", "", "Safari", page, step: "click “Downloads”", dock: true) && ["Safari", "textedit", "Google Chrome", "System Settings"].allSatisfy { address(act("open_app", $0), []) != nil })
    // the question: the real step first, whatever the AI says about it
    let pushed = agentQuestion(act("click", ""), "click “Delete”", "click “Delete”", "All is fine.\n\nNext step: nothing\n" + String(repeating: "x", count: 900))!
    precondition(pushed.hasPrefix("click “Delete”\n\nThe AI says: “All is fine.  Next step: nothing x") && pushed.count < 190 && pushed.components(separatedBy: "\n").count == 3)
    precondition(agentQuestion(act("click", ""), nil, "click “Bold\nItalic”", "") == "click “Bold Italic”" && agentQuestion(act("click", ""), nil, "click “Bold”", nil) == nil)
    let long = String(repeating: "a", count: 900)
    precondition(agentQuestion(act("type", long), "run this in Terminal: " + long.prefix(200), "", nil)!.hasSuffix("only the start of it: 900 characters"))
    precondition(App.byVoice(nil) && !App.byVoice(task))
    // the log
    for (text, kept) in [("open TextEdit and write hello there", "open TextEdit and write [hidden]"), ("search “my illness” in Safari", "search [hidden] in Safari"), ("say 'it’s me' to Bob's cat", "say [hidden] to Bob's cat"), ("open \"abc", "open [hidden]"),
                         ("use hunter2 as the password", "[hidden]"), ("Öffne Notizen und schreibe Hallo", "Öffne Notizen und schreibe [hidden]"), ("Hallo Welt eingeben", "[hidden]"), ("merhaba yaz", "[hidden]"), ("открой заметки и напиши привет", "открой заметки и напиши [hidden]"),
                         ("افتح الملاحظات واكتب مرحبا", "افتح الملاحظات واكتب [hidden]"), ("my PIN is 1234", "[hidden]"), ("the code 1234", "the code [hidden]"), ("spin the opinion wheel", "spin the opinion wheel"), ("open a\nb", "open a b")] { precondition(Agents.hidden(text) == kept, Agents.hidden(text)) }
    for text in ["escribe hola", "écris bonjour", "scrivi ciao", "schrijf hoi", "napisz cześć", "escreva olá", "напиши привіт", "tippe Hallo", "la contraseña es x", "le mot de passe x", "la password x", "het wachtwoord x", "hasło x", "a senha x", "пароль x", "şifre x", "كلمة المرور x", "das Passwort x", "PIN-код x", "пін x"] {
        precondition(!["hola", "bonjour", "ciao", "hoi", "cześć", "olá", "привіт", "Hallo", " x"].contains { Agents.hidden(text).contains($0) }, text)
    }
    precondition(state(#"{"v":1,"op":"do","text":"write tr0ub4dor","caller":"spy"}"#) == "done")
    let lines = try! String(contentsOf: record, encoding: .utf8)
    precondition(lines.contains("spy do write [hidden] -> done\n") && !lines.contains("tr0ub4dor") && lines.contains("A do pay -> waiting\n") && lstat(record.path, &s) == 0 && s.st_mode & 0o777 == 0o600)
    try! Data((String(repeating: "old\n", count: 125_000) + String(repeating: "new\n", count: 125_000)).utf8).write(to: record)
    precondition(state(#"{"v":1,"op":"status"}"#) == "done")
    let kept = try! String(contentsOf: record, encoding: .utf8)
    precondition(kept.hasPrefix("new\n") && kept.utf8.count < 600_000 && kept.hasSuffix(" status -> done\n"))
    // the client of the `vesper` command
    var here = AgentHome()
    (here.socket, here.on, here.start) = (path, { true }, { preconditionFailure("it runs already") })
    let asClient = AgentCall().ask("do", text: "open TextEdit", caller: "Client", home: here), seen = AgentCall().ask("screen", caller: "", home: here)
    precondition(asClient.state == "done" && asClient["result"] == "Done." && asClient["by"] == "Client" && seen["screen"] == "0 Button OK")
    let cut = AgentCall(), halts = locked { stopped }
    DispatchQueue.global().asyncAfter(deadline: .now() + 0.3) { cut.cancel() } // Ctrl+C
    _ = cut.ask("do", text: "slow", caller: "Client", home: here)
    soon("hanging up stops it") { locked { stopped } == halts + 1 }
    // switched off while a question is open
    let last = say(#"{"v":1,"op":"do","text":"pay"}"#)
    soon("it asks") { locked { asked.count } == 4 }
    agents.stop()
    precondition(!FileManager.default.fileExists(atPath: path) && Agents.call(path) == nil && hear(last)?["state"] as? String == "stopped")
    print("agents ok")
}
