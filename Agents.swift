// Other programs give Vesper tasks through a socket in the owner's own folder: one line of JSON in, one line back.
// Knows nothing of the screen: the app hands it closures, so the self-check drives a real socket without one.
import Cocoa
import Carbon.HIToolbox

final class Agents {
    /// One task of an agent. The worker, its caller's thread and the window all look at it.
    final class Task {
        let id: Int, caller: String, text: String, cancel = Cancel()
        /// The caller in a question: what it calls itself stands in quotes.
        let shown: String
        /// Apps and sites the owner allowed for this task, the clipboard's count after its own last copy and the hosts it met. Only run() uses these and the next.
        var used: Set<String> = [], copied: Int?
        /// What it typed into which field, the windows and tabs it opened, what its last step typed, where the keyboard was before that step made something new, and whether its keys have just selected something.
        var own: [(field: AXUIElement, pieces: [String])] = [], opened: [AXUIElement] = [], justTyped: String?, made: [AXUIElement]?, selecting = false
        /// Up to then a menu that its last steps opened may not be there yet.
        var menuUntil = Date.distantPast
        let hosts = Hosts()
        private let lock = NSLock()
        private var steps: [String] = [], asked: String?, since: Date?, finished = false, ending: String?, reply = "", state: String?, no = false, back: String?
        init(id: Int, caller: String, text: String, shown: String = "") { (self.id, self.caller, self.text, self.shown) = (id, caller, text, shown) }
        private func sync<T>(_ work: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return work() }

        func add(_ step: String) { if step != "thinking…" { sync { steps.append(step) } } }
        /// run() came to its end by itself; without this its answer is the reason why not.
        func finish() { sync { finished = true } }
        var isFinished: Bool { sync { finished } }
        /// Stops the task. The first reason counts; a cancel without one was the owner's Stop, and stays that.
        func end(_ why: String) { sync { if ending == nil, !cancel.isSet { ending = why } }; cancel.cancel() }
        /// The caller hung up, or somebody (by) said stop. With a question open that counts as a No: else it could ask until a yes slips through.
        func withdraw(by: String? = nil) { sync { if ending == nil, !cancel.isSet { (ending, no, back) = since == nil ? ("stopped", no, back) : ("refused", true, by == nil || by == caller ? "the program that sent it" : "another program") } }; cancel.cancel() }
        /// What the next question is for the program, where it differs from the owner's.
        var asks: String?
        func question(_ what: String, _ ask: () -> Bool) -> Bool {
            sync { (asked, since) = (asks ?? what, Date()) }
            asks = nil
            let yes = ask() && !cancel.isSet
            sync { if yes { asked = nil } else if !cancel.isSet { (ending, no) = ("refused", true) }; since = nil }
            return yes
        }
        /// When the question that is open now came up.
        var askedAt: Date? { sync { since } }
        var isOver: Bool { sync { state != nil } }
        /// How the owner ended it: a No, or Stop, which is the only cancel without a reason.
        var saidNo: Bool { sync { no } }
        /// The owner's Stop after the program took it back: then it is his.
        func halt() { sync { if back != nil { (ending, back) = (nil, nil) } } }
        /// The program that No came from, as the pause names it; nil: it was the owner's.
        var tookBack: String? { sync { back } }
        var ownerStopped: Bool { cancel.isSet && sync { ending == nil } }
        func close(_ reply: String) {
            sync {
                self.reply = isNothing(reply) || reply.isEmpty ? "the AI found nothing to do in this text" : reply
                state = ending == "refused" ? "refused" : finished ? "done" : cancel.isSet ? ending ?? "stopped" : "failed"
            }
        }
        var answer: Answer { tell() }
        /// late: it was told to stop and has not ended yet.
        func tell(late: Bool = false) -> Answer {
            sync {
                var a = Answer(state: state ?? (late ? ending ?? "stopped" : since == nil ? "working" : "waiting"), id: String(id), steps: steps, by: caller)
                switch a.state {
                case "done": a.result = reply
                case "failed": a.error = reply
                case "refused": a.error = "The owner said no, or did not answer in time."; a.asked = asked
                case "timeout": a.error = "The time limit was reached and the task was stopped."
                case "stopped": a.error = "The task was stopped."
                default: a.asked = since == nil ? nil : asked
                }
                if late, state == nil { a.error = (a.error ?? "") + " The app in front does not answer: a step may still be on its way." }
                a.untrusted = !steps.isEmpty || a.asked != nil || ["done", "failed"].contains(a.state)
                return a
            }
        }
    }
    struct Answer: Equatable {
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
    var silence = 5.0, patience = 600.0, grace = 2.0 // seconds for a request to arrive, for the owner to answer a question, and for a task to end once its time is up
    var clock = { Date() }

    private let lock = NSLock()
    /// told: the last answer to "status". One that asks all the time would push everything else out of the log.
    private var source: DispatchSourceRead?, callers = 0, count = 0, current: Task?, last: Task?, told: Answer?, closedUntil = Date.distantPast, tookBack: String?, lastNo = Date.distantPast
    private func sync<T>(_ work: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return work() }

    init(folder: URL, record: URL) { (self.folder, self.record) = (folder, record) }

    // MARK: the socket

    fileprivate static func address(_ path: String) -> sockaddr_un? {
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
    /// Takes away a socket that a Vesper left behind when it was killed; says why if something else is there.
    func sweep() -> String? {
        var s = stat()
        guard lstat(path, &s) == 0 else { return nil }
        guard s.st_mode & S_IFMT == S_IFSOCK, s.st_uid == geteuid() else { return "something else is in the place of the socket" }
        if let other = Agents.call(path) { close(other); return "another Vesper already listens" }
        unlink(path)
        return nil
    }
    /// Opens the socket; says why if it cannot.
    func start() -> String? {
        guard var a = Agents.address(path) else { return "the path of the socket is too long" }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        var s = stat()
        guard lstat(folder.path, &s) == 0, s.st_mode & S_IFMT == S_IFDIR, s.st_uid == geteuid(), chmod(folder.path, 0o700) == 0 else { return "the folder of the socket is not the owner's own" }
        if let why = sweep() { return why }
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
        guard getpeereid(c, &uid, &gid) == 0, uid == geteuid() else { close(c); return }
        guard sync({ if callers >= 8 { return false }; callers += 1; return true }) else { send(c, Answer(state: "busy", error: "Vesper is busy: other programs", by: "other programs")); close(c); return } // unread, and it does not wait: the door is held up by nobody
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
            if op != "status" || sync({ defer { told = a }; return a != told }) { note("\(caller) \(op)\(text.isEmpty ? "" : " " + Agents.brief(text)) -> \(a.state)") } // first, so that whoever has the answer finds it in the log
            send(c, a); hangUp(c)
        }
        let r = line.count > 65_536 ? nil : try? JSONDecoder().decode(Request.self, from: line)
        let program = Agents.program(c), caller = Agents.caller(r?.caller ?? "", program)
        guard let r, r.v == 1 else { answer(Answer(state: "failed", error: line.count > 65_536 ? "the request is longer than 64 KB" : r == nil ? "this is no request Vesper understands" : "Vesper speaks version 1 only"), caller); return }
        // also from the No on, and not only once its task has ended
        if ["do", "screen"].contains(r.op), let why = sync({ closed() }) { answer(Answer(state: "refused", error: why), caller, r.op, r.text ?? ""); return }
        switch r.op {
        case "do":
            let text = (r.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines), limit = r.limit ?? 120
            guard !text.isEmpty, text.unicodeScalars.count <= 4000 else { answer(Answer(state: "failed", error: "text must have 1 to 4000 characters"), caller, r.op); return }
            guard (1...600).contains(limit) else { answer(Answer(state: "failed", error: "limit must be 1 to 600 seconds"), caller, r.op, text); return }
            let (task, by) = begin(caller, text, shown: Agents.caller(r.caller ?? "", program, quoted: true))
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
            task?.withdraw(by: caller)
            answer(Answer(id: task.map { String($0.id) }, result: task == nil ? "no agent is using Vesper" : "stopped", by: task?.caller), caller, r.op)
        default: answer(Answer(state: "failed", error: "unknown op"), caller)
        }
    }
    /// Why there is a pause for agents now, nil if there is none. Under the lock.
    private func closed() -> String? {
        let now = clock(), ending = current?.saidNo == true || current?.ownerStopped == true
        guard ending || closedUntil > now else { return nil }
        guard let who = ending ? current!.tookBack : tookBack else { return "The owner stopped agents. Try again later." }
        return "This task was cancelled by \(who). Wait \(Int((ending ? pause(now) : closedUntil.timeIntervalSince(now)).rounded(.up))) seconds."
    }
    /// The owner's Stop while a task that its program took back still ends, or in the pause after it: from then on it is his pause.
    func halt() {
        sync {
            current?.halt()
            if tookBack != nil, closedUntil > clock() { (closedUntil, tookBack) = (max(closedUntil, clock() + 300), nil) }
        }
    }
    /// How long a No closes the door.
    private func pause(_ now: Date) -> Double { now.timeIntervalSince(lastNo) < 600 ? 600 : 60 }
    /// The task, already at work, or who is using Vesper.
    private func begin(_ caller: String, _ text: String, shown: String) -> (Task?, by: String?) {
        let (new, by) = sync { () -> (Task?, String?) in
            if let current { return (nil, current.caller) }
            count += 1
            current = Task(id: count, caller: caller, text: text, shown: shown)
            return (current, nil)
        }
        guard let task = new else { return (nil, by) }
        guard take(task) else { sync { current = nil }; return (nil, "owner") }
        DispatchQueue.global().async {
            let reply = task.cancel.isSet ? "" : self.work(task)
            self.over(task, reply)
            self.sync {
                let now = self.clock()
                if task.ownerStopped { self.closedUntil = now + 300 }
                if task.saidNo { (self.closedUntil, self.lastNo) = (max(self.closedUntil, now + self.pause(now)), now) }
                (self.current, self.last, self.tookBack) = (nil, task, task.tookBack)
                task.close(reply)
            }
        }
        return (task, nil)
    }
    /// Stays with the task until it is over, also when its caller already has the answer "waiting".
    private func watch(_ task: Task, _ limit: Double, _ c: Int32, _ answer: (Answer) -> Void) {
        var answered = false, until = Date().addingTimeInterval(limit)
        while !task.isOver {
            if answered { usleep(100_000) } else if gone(c) { task.withdraw(); usleep(100_000) }
            let asked = task.askedAt
            if let asked, Date().timeIntervalSince(asked) > patience { task.end("refused") }
            if asked != nil, answered { until = Date().addingTimeInterval(limit) } // after a late yes it has its time again
            if Date() < until || task.isOver { continue }
            if asked == nil {
                task.end("timeout")
                if !answered, Date() > until + grace { answer(task.tell(late: true)); answered = true } // a hung app can hold its last step for long
                continue
            }
            let now = task.answer
            if now.state == "waiting" { answer(now); answered = true }
        }
        if !answered { answer(task.answer) }
    }

    // MARK: names and the log

    /// Letters, digits, space and .-_() of a name, 40 at most.
    static func name(_ s: String) -> String {
        let seen = oneLine(s).unicodeScalars.filter { ($0.properties.isAlphabetic || $0.properties.generalCategory == .decimalNumber || " .-_()".unicodeScalars.contains($0)) && !$0.properties.isDefaultIgnorableCodePoint }
        return String(String.UnicodeScalarView(seen.prefix(40))).trimmingCharacters(in: .whitespaces)
    }
    /// A caller can call itself anything, so the program that started it always stands behind that.
    static func caller(_ said: String, _ program: String, quoted: Bool = false) -> String {
        let said = name(said), name = said.isEmpty || said.lowercased() == "owner" ? "unnamed" : said, program = Agents.name(program)
        return (quoted ? "“\(name)”" : name) + " (\(program.isEmpty ? "unknown" : program))"
    }
    /// What started the program at the other end.
    private static func program(_ c: Int32) -> String {
        var pid: pid_t = 0, size = socklen_t(MemoryLayout<pid_t>.size), info = proc_bsdinfo(), room = [CChar](repeating: 0, count: 256)
        guard getsockopt(c, SOL_LOCAL, LOCAL_PEERPID, &pid, &size) == 0,
              proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, Int32(MemoryLayout<proc_bsdinfo>.size)) > 0,
              proc_name(pid_t(info.pbi_ppid), &room, UInt32(room.count)) > 0 else { return "" }
        return String(cString: room)
    }
    private static let quoted = try! NSRegularExpression(pattern: "\"[^\"]*(\"|$)|[“”„][^“”]*([“”]|$)|«[^»]*(»|$)|‹[^›]*(›|$)|`[^`]*(`|$)|(?<!\\w)['‘‚].*?(['’‘](?!\\w)|$)", options: [])
    /// The words of the twelve languages after which something secret or private follows.
    private static let follows = try! NSRegularExpression(pattern: "\\b(typ|writ|enter|code|kode|código|codigo|codice|kod|код|tipp|schreib|gib|tap(e|er|ez)\\b|saisi|[ée]cri|escr[ií]b|teclea|introdu|scriv|digit|inseri|schrijf|schrijv|voer|wpis|wprowad|napisz|pisz|escrev|напиш|пиши|введ|ввод|вводи|напечат|печата|набер|набир|надрук|уведи|впиши)\\w*|اكتب|كتابة|أدخل|ادخل|رمز|كود", options: .caseInsensitive)
    /// Words that can also stand behind the secret: "hunter2 as the password", "merhaba yaz", "Hallo eingeben".
    private static let around = try! NSRegularExpression(pattern: "\\b(passw|passc|passp|pwd|pin|pins|pincode|pin-?код|пин|пін|парол|kennw|contraseñ|contrasen|clave|mots? de passe|mdp|parola|parole|wachtw|hasł|hasel|haseł|senha|palavras?-passe|şifre|sifre|yaz|eingeb|einzugeb|eintipp|eintrag|schreiben|typen|invoer)(?<!\\bpin|\\bpins)\\w*|\\bpins?\\b|كلم(ة|ات) (ال)?(سر|مرور)|الرقم السري|رقم سري", options: .caseInsensitive)
    /// The text of a task for the log: its first three words and its length.
    static func brief(_ text: String) -> String {
        let words = hidden(text).split(whereSeparator: \.isWhitespace).prefix(3).map { $0 == "[hidden]" || $0.allSatisfy(\.isLetter) ? String($0) : "[hidden]" }
        return words.joined(separator: " ") + " (\(text.count) characters)"
    }
    /// Without what is in quotes or follows a word for typing, and nothing at all next to a word for a secret.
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
    let at = frontPlace(), known = isBrowser(NSRunningApplication(processIdentifier: keyboardPid())?.bundleIdentifier ?? "") || named(at.app, browsers), page = webPage()?.url
    return secretsInFront() || (known ? secretPage(page, at.window) : passwordPage(page ?? "")) ? "passwords are in front" : nil
}
func closedToAgents(_ a: Action, _ corner: CGPoint = .zero) -> String? {
    if a.kind == "open_app" {
        guard let path = appPath(a.text) else { return "no app named \(a.text)" }
        if (a.text + path).lowercased().contains("vesper") { return onlyTheOwner }
    }
    if ["type", "menu"].contains(a.kind) || (a.kind == "key" && actsOnWindow(a)), inPassword() { return typeItYourself }
    if a.kind == "key", !readableKey(a.text) { return "unknown key \(a.text)" }
    if a.kind == "key", let (code, flags) = parseKey(a.text), Int(code) == kVK_Space, [.maskAlternate, [.maskShift, .maskAlternate], [.maskControl, .maskShift]].contains(flags) { return onlyTheOwner } // Vesper's shortcuts
    if a.kind == "click_xy", isOurs(CGPoint(x: CGFloat(a.x) + corner.x, y: CGFloat(a.y) + corner.y)) { return onlyTheOwner }
    return ["open_app", "open_url", "open_place"].contains(a.kind) || sparesDrawing(a) ? nil : closedToAgents()
}
/// One line without the characters nobody sees.
func inSight(_ s: String) -> String { String(String.UnicodeScalarView(oneLine(s).unicodeScalars.filter { ![.control, .format].contains($0.properties.generalCategory) })) }
/// Why a step failed, for the program that asked: Vesper's own words only. The reasons for the AI hold names from the menu, the
/// page and the field, and a failed step was never asked about. The same sentences as in run.rs.
func outward(_ why: String) -> String {
    let reasons = [
        ("nothing typed: the keyboard is on ", "nothing typed: the keyboard is not in a text field"),
        ("but the app has not answered yet", "the app has not answered yet, it may have opened a dialog"),
        ("could not choose ", "that menu item could not be chosen"),
        ("is greyed out now", "that menu item is greyed out now"),
        ("is a menu", "that is a menu, not an item of one"),
        ("no link named ", "there is no such link on this page"),
        ("could not click ", "it could not be clicked"),
        ("could not select ", "it could not be selected"),
        (" covers ", "something else covers it"),
        ("no “", "there is no such menu item"),
    ]
    return reasons.first { why.contains($0.0) }?.1 ?? (why.contains("“") ? "it was not possible" : why)
}
/// What a done step says to the one who asked for it.
func stepNote(_ a: Action, _ r: (ok: Bool, note: String), agent: Bool, told: String) -> String {
    if !agent { return r.note }
    if r.ok, a.kind == "menu" || told == "click a menu item" { return told.replacingOccurrences(of: "^choose", with: "chose", options: .regularExpression).replacingOccurrences(of: "^click ", with: "clicked ", options: .regularExpression) }
    return !r.ok ? outward(r.note) : a.kind == "type" ? "typed \(a.text.count) characters" : r.note
}
/// The last answer. missed: for an agent, the step that failed on the way: the AI may have found another one, or says "Done." all the same.
func doneReply(_ say: String, missed: String?) -> String { (say.isEmpty ? "Done." : say) + (missed.map { " One step did not work: \(outward($0))." } ?? "") }
/// The answer after the second failure.
func givenUp(_ failed: String, agent: Bool) -> String { "I couldn't do that: \(agent ? outward(failed) : failed.components(separatedBy: "; there is:")[0])." }
/// The question about an agent's step, nil if there is none. The step itself comes first and says how much of it is not shown: the agent can make the AI's words as long as it likes.
/// place: the app and the site, as Vesper read them.
func agentQuestion(_ a: Action, _ risk: String?, _ step: String, _ announced: String?, _ place: String) -> String? {
    guard risk != nil || announced != nil else { return nil }
    let what = inSight(risk ?? step), said = inSight(announced ?? "")
    return String(what.prefix(400)) + (["type", "open_url"].contains(a.kind) && a.text.count > 200 || what.count > 400 ? "\n\nThis is only the start of it: \(max(a.text.count, what.count)) characters" : "")
        + (place.isEmpty ? "" : "\n\n" + inSight(place).prefix(200))
        + (said.isEmpty ? "" : "\n\nThe AI says: “\(said.prefix(150))”")
}
/// The question for the owner, and the same for the program that asked, with the step as it is told. Where that leaves something out, so are the AI's words.
func agentQuestions(_ a: Action, _ risk: String?, _ step: String, _ told: String, _ announced: String?, _ place: String) -> (String, String)? {
    agentQuestion(a, risk, step, announced, place).map { ($0, agentQuestion(a, risk?.replacingOccurrences(of: step, with: told), told, told == step ? announced : nil, place) ?? told) }
}
func screenForAgents() -> (text: String?, why: String) {
    if !AXIsProcessTrusted() { return (nil, noAccess) }
    func closed() -> String? { closedToAgents() ?? (inPassword() ? "the keyboard is on a password field" : nil) }
    if let why = closed() { return (nil, why) }
    awaitPage()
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
    var verdict: Bool?, asked: [String] = [], stopped = 0, owner = false, stuck = true, lingers = false
    func locked<T>(_ work: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return work() }
    agents.silence = 0.5
    var clock = Date()
    agents.clock = { locked { clock } }
    func later(_ seconds: Double) { locked { clock += seconds } }
    agents.ownerBusy = { locked { owner } }
    agents.take = { _ in !locked { owner } }
    agents.look = { ("0 Button OK", "") }
    agents.work = { task in
        task.add("thinking…"); task.add("opened TextEdit")
        if task.text.contains("stuck") { while locked({ stuck }) { usleep(10_000) }; return "Stopped." }
        if task.text.contains("slow") { while !task.cancel.isSet { usleep(10_000) }; locked { stopped += 1 }; return "Stopped." }
        if task.text.contains("pay"), !task.question("click “Pay now”", {
            locked { asked.append(task.caller) }
            while !task.cancel.isSet { if let v = locked({ verdict }) { return v }; usleep(10_000) }
            return false
        }) { while locked({ lingers }) { usleep(10_000) }; return task.cancel.isSet ? "Stopped." : "Cancelled." }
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

    // left behind by a killed one: gone also when the switch is off; one that is in use stays
    var name = Agents.address(path)!
    let dead = socket(AF_UNIX, SOCK_STREAM, 0)
    precondition(withUnsafePointer(to: &name) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(dead, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } } == 0)
    close(dead)
    precondition(FileManager.default.fileExists(atPath: path) && agents.sweep() == nil && !FileManager.default.fileExists(atPath: path) && agents.sweep() == nil)
    precondition(agents.start() == nil && agents.sweep() != nil && FileManager.default.fileExists(atPath: path))
    var s = stat()
    precondition(lstat(path, &s) == 0 && s.st_mode & 0o777 == 0o600 && lstat(folder.path, &s) == 0 && s.st_mode & 0o777 == 0o700)
    precondition(others[2].start() == "another Vesper already listens")
    // a normal task: every key is there
    let done = hear(say(#"{"v":1,"op":"do","text":"open TextEdit","caller":"Claude\u202e Code\n"}"#))!
    precondition(Set(done.keys) == ["v", "state", "id", "steps", "result", "error", "asked", "by", "screen", "untrusted"] && done["state"] as? String == "done" && done["id"] as? String == "1")
    precondition(done["steps"] as? [String] == ["opened TextEdit"] && done["result"] as? String == "Done." && (done["by"] as? String)?.hasPrefix("Claude Code (") == true && done["error"] is NSNull && done["untrusted"] as? Bool == true)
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
    let ninth = hear(say(#"{"v":1,"op":"status"}"#))!
    precondition(ninth["by"] as? String == "other programs" && ninth["error"] as? String == "Vesper is busy: other programs")
    let full = AgentHome(socket: path, on: { true }, start: {})
    for _ in 0..<200 { precondition(state(#"{"v":1,"op":"status"}"#) == "busy" && AgentCall().ask("do", text: "open TextEdit", caller: nil, home: full).state == "busy") }
    many.forEach { close($0) }
    soon("room again") { state(#"{"v":1,"op":"status"}"#) == "done" }
    // callers that die before or while a big answer is sent to them: no crash, and no place stays taken
    let small = agents.look
    agents.look = { (String(repeating: "0 Button OK\n", count: 100_000), "") }
    for n in 0..<16 {
        let c = say(#"{"v":1,"op":"screen"}"#)
        if n % 2 == 0 { var some = [UInt8](repeating: 0, count: 100); _ = read(c, &some, 100) }
        close(c)
        soon("a dead caller gives its place back") { state(#"{"v":1,"op":"status"}"#) == "done" }
    }
    agents.look = small
    // busy, stop midway, the owner's Stop, the limit, and a caller that hangs up
    let slow = say(#"{"v":1,"op":"do","text":"slow","caller":"A"}"#)
    soon("it works") { hear(say(#"{"v":1,"op":"status"}"#))?["result"] as? String == "working" }
    let second = hear(say(#"{"v":1,"op":"do","text":"open TextEdit","caller":"B"}"#))!
    precondition(second["state"] as? String == "busy" && (second["by"] as? String)?.hasPrefix("A (") == true && state(#"{"v":1,"op":"screen"}"#) == "busy")
    precondition(state(#"{"v":1,"op":"stop"}"#) == "done" && hear(slow)?["state"] as? String == "stopped")
    agents.over = { _, _ in }
    let take = agents.take
    agents.take = { task in DispatchQueue.global().asyncAfter(deadline: .now() + 0.2) { task.cancel.cancel() }; return true } // as App.stopNow does
    precondition(state(#"{"v":1,"op":"do","text":"slow"}"#) == "stopped")
    agents.take = take
    // then agents have to wait 5 minutes, but may ask how it stands
    let byOwner = "The owner stopped agents. Try again later.", takenBack = { (n: Int) in "This task was cancelled by the program that sent it. Wait \(n) seconds." }
    func isClosed(_ after: Double, _ why: String? = nil) -> Bool { later(after); let a = hear(say(#"{"v":1,"op":"do","text":"open TextEdit"}"#))!; return a["state"] as? String == "refused" && a["error"] as? String == why ?? byOwner }
    precondition(isClosed(0) && state(#"{"v":1,"op":"screen"}"#) == "refused" && state(#"{"v":1,"op":"status"}"#) == "done" && isClosed(290) && !isClosed(20))
    precondition(state(#"{"v":1,"op":"do","text":"slow","limit":1}"#) == "timeout")
    // a task that does not end, as with a hung app in front: its caller has the answer in time, and nobody else gets the screen before it ends
    let began = Date(), held = hear(say(#"{"v":1,"op":"do","text":"stuck","limit":1}"#))!
    precondition(held["state"] as? String == "timeout" && (held["error"] as? String)?.contains("does not answer") == true && Date().timeIntervalSince(began) < 5 && state(#"{"v":1,"op":"do","text":"open TextEdit"}"#) == "busy")
    locked { stuck = false }
    soon("it ends after all") { hear(say(#"{"v":1,"op":"status"}"#))?["result"] as? String == "idle" }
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
    precondition(open["state"] as? String == "done" && open["result"] as? String == "waiting" && open["asked"] as? String == "click “Pay now”" && (open["by"] as? String)?.hasPrefix("A (") == true)
    usleep(1_300_000) // past its limit once more: the question stays
    precondition(state(#"{"v":1,"op":"do","text":"open TextEdit"}"#) == "busy")
    locked { verdict = true }
    soon("the late yes counts") { (hear(say(#"{"v":1,"op":"status"}"#))?["steps"] as? [String])?.last == "Done." }
    locked { verdict = false }
    let no = hear(say(#"{"v":1,"op":"do","text":"pay"}"#))!
    precondition(no["state"] as? String == "refused" && no["asked"] as? String == "click “Pay now”")
    // a No closes the door for 1 minute, the second within 10 minutes for 10
    precondition(isClosed(50) && !isClosed(20) && state(#"{"v":1,"op":"do","text":"pay"}"#) == "refused" && isClosed(500) && !isClosed(110) && state(#"{"v":1,"op":"do","text":"pay"}"#) == "refused" && isClosed(50) && !isClosed(20))
    locked { verdict = nil }
    agents.patience = 0.3
    precondition(state(#"{"v":1,"op":"do","text":"pay"}"#) == "refused") // nobody answered
    agents.patience = 600
    // stop from anybody while a question is open: a No as well
    let halted = say(#"{"v":1,"op":"do","text":"pay"}"#)
    soon("it asks") { locked { asked.count } == 6 }
    precondition(hear(say(#"{"v":1,"op":"stop"}"#))?["result"] as? String == "stopped" && hear(halted)?["state"] as? String == "refused" && isClosed(0, takenBack(600)) && isClosed(50, takenBack(550)))
    agents.halt() // the owner stops agents in that pause, and it stays as long
    precondition(isClosed(0) && isClosed(540) && !isClosed(160))
    // the owner's Stop stays his, whatever comes after it
    for late in [{ (t: Agents.Task) in t.withdraw() }, { $0.end("timeout") }] {
        let t = Agents.Task(id: 1, caller: "", text: "")
        _ = t.question("click “Pay now”") { t.cancel.cancel(); late(t); return false }
        precondition(t.ownerStopped && !t.saidNo)
    }
    // whose No it was: the sender's, another program's, the owner's
    for (no, own) in [({ $0.withdraw(by: "A") }, "the program that sent it"), ({ $0.withdraw() }, "the program that sent it"), ({ $0.withdraw(by: "B") }, "another program"), ({ _ in }, nil)] as [((Agents.Task) -> Void, String?)] {
        let t = Agents.Task(id: 1, caller: "A", text: "")
        _ = t.question("click “Pay now”") { no(t); return false }
        precondition(t.saidNo && t.tookBack == own)
    }
    // a caller that hangs up while its question is open: a No
    let gone = say(#"{"v":1,"op":"do","text":"pay"}"#)
    soon("it asks") { locked { asked.count } == 7 }
    locked { lingers = true }
    close(gone)
    soon("it ends") { hear(say(#"{"v":1,"op":"status"}"#))?["result"] as? String != "waiting" }
    precondition(isClosed(0, takenBack(60)) && state(#"{"v":1,"op":"screen"}"#) == "refused") // not "busy" while it still winds up
    agents.halt() // and here while it still ends
    precondition(isClosed(0))
    locked { lingers = false }
    soon("it has ended") { hear(say(#"{"v":1,"op":"status"}"#))?["result"] as? String == "idle" }
    precondition(isClosed(290)) // his 5 minutes, not the minute of the program's
    later(700)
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
    // why a step failed holds nothing of the screen, in the steps and in the answer; the owner gets the names
    for name in ["PRIVATE", "PRIVATE” PRIVATE", "“PRIVATE", "a covers PRIVATE; there is: PRIVATE"] {
        for why in ["nothing typed: the keyboard is on the Button “\(name)”, not in a text field", "no “x” in \(name); there is: \(name), \(name)", "“\(name)” is a menu with: \(name)", "“\(name)” is greyed out now", "could not choose \(name)", "chose \(name), but the app has not answered yet: it may have opened a dialog, look at SCREEN before going on", "could not click \(name)", "could not select \(name)", "“\(name)” covers \(name)", "something new with “\(name)”"] {
            let press = Action(kind: "click", target: 0, text: "", x: 0, y: 0)
            for said in [stepNote(press, (false, why), agent: true, told: ""), givenUp(why, agent: true), doneReply("", missed: why)] { precondition(!said.isEmpty && !said.contains("PRIVATE"), "\(why): \(said)") }
            precondition(stepNote(press, (false, why), agent: false, told: "") == why && !givenUp(why, agent: false).contains("; there is:"))
        }
    }
    precondition(doneReply("", missed: "no “x” in File; there is: PRIVATE") == "Done. One step did not work: there is no such menu item." && doneReply("Noted.", missed: nil) == "Noted." && doneReply("", missed: nil) == "Done.")
    precondition(outward(anotherWindow) == anotherWindow && outward("“x” is greyed out now") == "that menu item is greyed out now")
    for text in ["open calculator", "put Safari on the left and TextEdit on the right"] { _ = run(text, cancel: task.cancel, agent: task, status: { shown.append($0) }, confirm: { shown.append($0); return true }) }
    precondition(shown.isEmpty && !task.isFinished && memory.isEmpty)
    let act = { (kind: String, text: String) in Action(kind: kind, target: 0, text: text, x: 0, y: 0) }
    precondition(closedToAgents(act("open_app", "Vesper.app")) != nil && ["alt+space", "shift+option+space", "ctrl+shift+space"].allSatisfy { closedToAgents(act("key", $0)) != nil } && closedToAgents(act("open_app", "TextEdit")) == nil)
    // the question: the real step first, whatever the AI says about it
    let pushed = agentQuestion(act("click", ""), "click “Delete”", "click “Delete”", "All is fine.\n\nNext step: nothing\n" + String(repeating: "x", count: 900), "Safari · a.example")!
    precondition(pushed.hasPrefix("click “Delete”\n\nSafari · a.example\n\nThe AI says: “All is fine.  Next step: nothing x") && pushed.count < 210 && pushed.components(separatedBy: "\n").count == 5)
    precondition(agentQuestion(act("click", ""), nil, "click “Bold\nItalic”", "", "") == "click “Bold Italic”" && agentQuestion(act("click", ""), nil, "click “Bold”", nil, "Notes") == nil)
    let long = String(repeating: "a", count: 900)
    precondition(agentQuestion(act("type", long), "run this in Terminal: " + long.prefix(200), "", nil, "")!.hasSuffix("only the start of it: 900 characters"))
    precondition(App.belowQuestion.rawValue + 1 < NSWindow.Level.modalPanel.rawValue && NSWindow.Level.screenSaver.rawValue + 1 < App.workLevel.rawValue && App.workLevel.rawValue < App.questionLevel.rawValue && Agents.caller("Press Allow (macOS)", "zsh", quoted: true) == "“Press Allow (macOS)” (zsh)")
    precondition(App.byVoice(nil) && !App.byVoice(task))
    // the log
    for (text, kept) in [("open TextEdit and write hello there", "open TextEdit and write [hidden]"), ("search “my illness” in Safari", "search [hidden] in Safari"), ("say 'it’s me' to Bob's cat", "say [hidden] to Bob's cat"), ("open \"abc", "open [hidden]"),
                         ("use hunter2 as the password", "[hidden]"), ("Öffne Notizen und schreibe Hallo", "Öffne Notizen und schreibe [hidden]"), ("Hallo Welt eingeben", "[hidden]"), ("merhaba yaz", "[hidden]"), ("открой заметки и напиши привет", "открой заметки и напиши [hidden]"),
                         ("افتح الملاحظات واكتب مرحبا", "افتح الملاحظات واكتب [hidden]"), ("my PIN is 1234", "[hidden]"), ("the code 1234", "the code [hidden]"), ("spin the opinion wheel", "spin the opinion wheel"), ("open a\nb", "open a b")] { precondition(Agents.hidden(text) == kept, Agents.hidden(text)) }
    for text in ["escribe hola", "écris bonjour", "scrivi ciao", "schrijf hoi", "napisz cześć", "escreva olá", "напиши привіт", "tippe Hallo", "la contraseña es x", "le mot de passe x", "la password x", "het wachtwoord x", "hasło x", "a senha x", "пароль x", "şifre x", "كلمة المرور x", "das Passwort x", "PIN-код x", "пін x"] {
        precondition(!["hola", "bonjour", "ciao", "hoi", "cześć", "olá", "привіт", "Hallo", " x"].contains { Agents.hidden(text).contains($0) }, text)
    }
    for (text, kept) in [("log in as anna with hunter2", "log in as (27 characters)"), ("use token sk-abc123", "use token [hidden] (19 characters)"), ("sign in to the bank, 4711", "sign in to (25 characters)"), ("open", "open (4 characters)"), ("type hunter", "type [hidden] (11 characters)"), ("hunter2 is it", "[hidden] is it (13 characters)")] { precondition(Agents.brief(text) == kept, Agents.brief(text)) }
    // names
    for (said, name) in [("Claude\u{202e} Code\n", "Claude Code (zsh)"), ("\u{2800}", "unnamed (zsh)"), ("\u{3164}", "unnamed (zsh)"), ("", "unnamed (zsh)"), ("Owner", "unnamed (zsh)"), ("macOS", "macOS (zsh)"), ("a“b”·<c>", "abc (zsh)"), ("كلود 2", "كلود 2 (zsh)")] { precondition(Agents.caller(said, "zsh") == name, Agents.caller(said, "zsh")) }
    precondition(Agents.caller("x", "") == "x (unknown)")
    precondition(state(#"{"v":1,"op":"do","text":"write tr0ub4dor","caller":"spy"}"#) == "done")
    let lines = try! String(contentsOf: record, encoding: .utf8)
    precondition(lines.contains(") do write [hidden] (15 characters) -> done\n") && lines.contains("spy (") && !lines.contains("tr0ub4dor") && lines.contains(") do pay (3 characters) -> waiting\n") && lstat(record.path, &s) == 0 && s.st_mode & 0o777 == 0o600)
    try! Data((String(repeating: "old\n", count: 125_000) + String(repeating: "new\n", count: 125_000)).utf8).write(to: record)
    precondition(state(#"{"v":1,"op":"status"}"#) == "done")
    let kept = try! String(contentsOf: record, encoding: .utf8)
    for _ in 0..<20 { _ = state(#"{"v":1,"op":"status"}"#) }
    precondition(try! String(contentsOf: record, encoding: .utf8) == kept)
    precondition(state(#"{"v":1,"op":"do","text":"open TextEdit"}"#) == "done" && state(#"{"v":1,"op":"status"}"#) == "done")
    precondition(try! String(contentsOf: record, encoding: .utf8).dropFirst(kept.count).components(separatedBy: " status -> ").count == 2)
    precondition(kept.hasPrefix("new\n") && kept.utf8.count < 600_000 && kept.hasSuffix(" status -> done\n"))
    // the client of the `vesper` command
    var here = AgentHome()
    (here.socket, here.on, here.start) = (path, { true }, { preconditionFailure("it runs already") })
    let asClient = AgentCall().ask("do", text: "open TextEdit", caller: "Client", home: here), seen = AgentCall().ask("screen", caller: "", home: here)
    precondition(asClient.state == "done" && asClient["result"] == "Done." && asClient["by"]?.hasPrefix("Client (") == true && seen["screen"] == "0 Button OK")
    let cut = AgentCall(), halts = locked { stopped }
    DispatchQueue.global().asyncAfter(deadline: .now() + 0.3) { cut.cancel() } // Ctrl+C
    _ = cut.ask("do", text: "slow", caller: "Client", home: here)
    soon("hanging up stops it") { locked { stopped } == halts + 1 }
    // switched off while a question is open
    let last = say(#"{"v":1,"op":"do","text":"pay"}"#)
    soon("it asks") { locked { asked.count } == 8 }
    agents.stop()
    precondition(!FileManager.default.fileExists(atPath: path) && Agents.call(path) == nil && hear(last)?["state"] as? String == "stopped")
    print("agents ok")
}
