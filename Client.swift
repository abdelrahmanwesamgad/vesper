// The `vesper` command (agent control): one request to the running Vesper over its socket, one answer back.
//   vesper do "text" [--limit N] [--as NAME] | screen | status | stop   [--json]
//   vesper mcp   (Mcp.swift)
import Foundation

/// Where Vesper is and how to reach it. The tests point this at a fake one.
struct AgentHome {
    var socket = (ProcessInfo.processInfo.environment["HOME"] ?? NSHomeDirectory()) + "/Library/Application Support/Vesper/agents.sock"
    /// The owner's switch. Only ever read; asked again each time, he may turn it on or off while `mcp` runs.
    var on: () -> Bool = {
        _ = CFPreferencesAppSynchronize("local.vesper" as CFString)
        return CFPreferencesGetAppBooleanValue("agents" as CFString, "local.vesper" as CFString, nil)
    }
    var start: () -> Void = {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        p.arguments = ["-g", "-a", "Vesper"]
        // under `mcp` stdin and stdout carry the protocol
        p.standardInput = FileHandle.nullDevice
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        if (try? p.run()) != nil { p.waitUntilExit() }
    }
    var wait = 15.0 // for Vesper to start
    var grace = 30.0 // past the limit, for its answer
}

let agentExits: [String: Int32] = ["done": 0, "failed": 1, "off": 3, "busy": 4, "waiting": 5, "refused": 6, "stopped": 7, "timeout": 8, "unreachable": 9]

struct AgentReply {
    let line: String; let json: [String: Any]
    var state: String { json["state"] as? String ?? "failed" }
    subscript(_ key: String) -> String? { json[key] as? String }

    /// Vesper's line; nil when it is cut short or not an answer.
    init?(_ data: Data) {
        guard let j = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any], let s = j["state"] as? String, agentExits[s] != nil else { return nil }
        line = String(decoding: data, as: UTF8.self); json = j
    }
    /// An answer the client gives itself.
    init(_ state: String, _ error: String) {
        json = ["v": 1, "state": state, "id": NSNull(), "steps": [String](), "result": NSNull(), "error": error,
                "asked": NSNull(), "by": NSNull(), "screen": NSNull(), "untrusted": false]
        line = agentLine(json)
    }
}

func agentLine(_ json: [String: Any]) -> String {
    String(decoding: (try? JSONSerialization.data(withJSONObject: json, options: [.sortedKeys, .withoutEscapingSlashes])) ?? Data(), as: UTF8.self)
}

func agentTextFits(_ text: String) -> Bool { (1...4000).contains(text.unicodeScalars.count) }

/// The given name, cleaned to 40 visible characters; without one, the program that called us.
func agentName(_ given: String?) -> String {
    func clean(_ s: String) -> String {
        let visible = s.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }
        return String(String.UnicodeScalarView(visible.prefix(40))).trimmingCharacters(in: .whitespaces)
    }
    let name = clean(given ?? "")
    if !name.isEmpty { return name }
    var buffer = [CChar](repeating: 0, count: 256)
    proc_name(getppid(), &buffer, UInt32(buffer.count))
    return clean(String(cString: buffer))
}

/// One request. cancel() hangs up from another thread, which stops the task in Vesper.
final class AgentCall {
    private let lock = NSLock()
    private var fd: Int32 = -1
    private var dropped = false
    var cancelled: Bool { lock.lock(); defer { lock.unlock() }; return dropped }

    func cancel() {
        lock.lock(); defer { lock.unlock() }
        dropped = true
        if fd >= 0 { shutdown(fd, SHUT_RDWR) }
    }

    func ask(_ op: String, text: String? = nil, limit: Int = 120, caller: String, home: AgentHome) -> AgentReply {
        guard home.on() else {
            return AgentReply("off", "Vesper is not open to other programs. Its owner can turn on \"Let other programs control Vesper\" in Vesper's Settings.")
        }
        var request: [String: Any] = ["v": 1, "op": op, "limit": limit, "caller": caller]
        if let text { request["text"] = text }
        var (sock, why) = connectAgent(home.socket)
        if sock < 0, why == ENOENT || why == ECONNREFUSED { // not running
            home.start()
            let until = Date().addingTimeInterval(home.wait)
            while sock < 0, Date() < until, !cancelled {
                usleep(200_000)
                (sock, why) = connectAgent(home.socket)
            }
        }
        guard sock >= 0 else {
            return AgentReply("unreachable", why == EPERM ? "The socket at \(home.socket) is not this user's own Vesper, nothing was sent."
                                                         : "Could not reach Vesper: \(String(cString: strerror(why))).")
        }
        lock.lock()
        fd = sock
        let send = !dropped
        lock.unlock()
        defer { lock.lock(); close(sock); fd = -1; lock.unlock() }
        if !send { return AgentReply("stopped", "Cancelled before it was sent.") }

        let bytes = Array((agentLine(request) + "\n").utf8)
        var sent = 0
        while sent < bytes.count {
            let n = bytes.withUnsafeBytes { write(sock, $0.baseAddress! + sent, bytes.count - sent) }
            if n <= 0 { break } // it may have answered and closed already
            sent += n
        }

        var answer = Data(), chunk = [UInt8](repeating: 0, count: 65536)
        let until = Date().addingTimeInterval((op == "do" ? Double(limit) : 0) + home.grace)
        while !answer.contains(10), answer.count < 4 << 20 {
            var p = pollfd(fd: sock, events: Int16(POLLIN), revents: 0)
            let ready = poll(&p, 1, Int32(max(0, until.timeIntervalSinceNow) * 1000))
            if ready < 0 && errno == EINTR { continue }
            if ready == 0 { return AgentReply("failed", "Vesper did not answer in time. Ask `status` before trying again.") }
            let n = read(sock, &chunk, chunk.count)
            if n <= 0 { break }
            answer.append(contentsOf: chunk[0..<n])
        }
        // "failed", not "unreachable": the task may have run in part, so a caller must not simply repeat it
        return AgentReply(Data(answer.prefix { $0 != 10 }))
            ?? AgentReply("failed", "Vesper closed the connection without a whole answer. Ask `status` before trying again.")
    }
}

/// A connected socket, or -1 and why. EPERM: something else stands where Vesper's socket belongs.
private func connectAgent(_ path: String) -> (Int32, Int32) {
    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    let bytes = Array(path.utf8)
    guard bytes.count < MemoryLayout.size(ofValue: address.sun_path) else { return (-1, ENAMETOOLONG) }
    withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
    var info = stat()
    guard lstat(path, &info) == 0 else { return (-1, errno) } // lstat: a symlink is refused, not followed
    guard info.st_mode & S_IFMT == S_IFSOCK, info.st_uid == getuid() else { return (-1, EPERM) }
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { return (-1, errno) }
    var yes: Int32 = 1, patience = timeval(tv_sec: 10, tv_usec: 0)
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &yes, socklen_t(MemoryLayout.size(ofValue: yes)))
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &patience, socklen_t(MemoryLayout.size(ofValue: patience)))
    let result = withUnsafePointer(to: &address) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
    }
    if result != 0 { let why = errno; close(fd); return (-1, why) }
    var uid: uid_t = 0, gid: gid_t = 0
    guard getpeereid(fd, &uid, &gid) == 0, uid == getuid() else { close(fd); return (-1, EPERM) }
    return (fd, 0)
}

private func agentUsage() -> Never {
    fputs("""
    usage: vesper do "text" [--json] [--limit 1-600] [--as NAME]
           vesper screen|status|stop [--json]
           vesper mcp
    The text is one argument of 1 to 4000 characters.

    """, stderr)
    exit(2)
}

/// `args` start with the word: do, screen, status, stop or mcp.
func agentClient(_ args: [String], home: AgentHome = AgentHome()) -> Never {
    signal(SIGPIPE, SIG_IGN)
    let op = args.first ?? ""
    if args == ["mcp"] { agentMcp(home) }
    var words: [String] = [], json = false, limit = 120, name: String?, rest = args.dropFirst(), options = true
    while let a = rest.popFirst() {
        if !options || !a.hasPrefix("--") { words.append(a) }
        else if a == "--" { options = false }
        else if a == "--json" { json = true }
        else if a == "--limit", op == "do", let n = rest.popFirst().flatMap({ Int($0) }), (1...600).contains(n) { limit = n }
        else if a == "--as", op == "do", let n = rest.popFirst() { name = n }
        else { agentUsage() }
    }
    guard ["do", "screen", "status", "stop"].contains(op), words.count == (op == "do" ? 1 : 0), words.allSatisfy(agentTextFits) else { agentUsage() }

    let reply = AgentCall().ask(op, text: words.first, limit: limit, caller: agentName(name), home: home)
    if json {
        print(reply.line)
    } else {
        let done = reply.state == "done"
        let parts = done ? [reply["screen"] ?? reply["result"]] : [reply["error"], reply["asked"]]
        var text = parts.compactMap { $0 }.joined(separator: "\n")
        if text.isEmpty && !done { text = reply.state + (reply["by"].map { " (\($0))" } ?? "") }
        // screen text must not steer the terminal with escape codes
        text = String(String.UnicodeScalarView(text.unicodeScalars.filter { $0 == "\n" || $0 == "\t" || $0.properties.generalCategory != .control }))
        if !text.isEmpty { fputs(text + "\n", done ? stdout : stderr) }
    }
    exit(agentExits[reply.state] ?? 1)
}
