// The AIs that can plan for Vesper: Codex (in Vesper.swift), Claude, Antigravity, or any with an OpenAI-style web address.
import Cocoa

protocol Planner: AnyObject {
    var name: String { get }
    var seesPictures: Bool { get }
    /// Warm up so the first command is not the slow one.
    func warm()
    /// Lets go of what warm() started.
    func cool()
    /// onAction gets each action as soon as it is written; returning false abandons the plan (nil result).
    func plan(_ prompt: String, image: String?, talk: Talk, abandoned: () -> Bool, onAction: (Action) -> Bool) throws -> Plan?
}

enum AI: String, CaseIterable {
    case codex, claude, antigravity, web
    var title: String { ["Codex (ChatGPT)", "Claude", "Antigravity (Gemini)", "Another AI (Ollama, OpenRouter, …)…"][AI.allCases.firstIndex(of: self)!] }
    var installed: Bool {
        switch self {
        case .codex: return findCodex() != nil
        case .claude: return findProgram("claude") != nil
        case .antigravity: return findProgram("agy") != nil
        case .web: return true
        }
    }
    /// The one the user picked, else the first one installed.
    static var chosen: AI {
        if let name = ProcessInfo.processInfo.environment["VESPER_AI"] ?? UserDefaults.standard.string(forKey: "ai"), let ai = AI(rawValue: name) { return ai }
        return [.codex, .claude, .antigravity].first(where: \.installed) ?? .codex
    }
    private static let claudeOne = CommandLineAI(.claude), antigravityOne = CommandLineAI(.antigravity), webOne = WebAI()
    var planner: Planner { [Codex.shared, AI.claudeOne, AI.antigravityOne, AI.webOne][AI.allCases.firstIndex(of: self)!] }
}

/// A program from PATH or the usual install places (an app started from Finder has a short PATH).
func findProgram(_ name: String) -> String? {
    let home = NSHomeDirectory()
    let dirs = (ProcessInfo.processInfo.environment["PATH"] ?? "").split(separator: ":").map(String.init)
        + [home + "/.local/bin", "/opt/homebrew/bin", "/usr/local/bin", home + "/.npm-global/bin", home + "/.bun/bin", home + "/.cargo/bin"]
    return dirs.map { $0 + "/" + name }.first { FileManager.default.isExecutableFile(atPath: $0) }
}

/// Models without a forced format sometimes write words or ``` around the plan.
func planJSON(_ text: String) throws -> Plan {
    guard let a = text.firstIndex(of: "{"), let b = text.lastIndex(of: "}"), a < b else { throw Codex.Failed(why: "it did not answer with a plan") }
    return try JSONDecoder().decode(Plan.self, from: Data(text[a...b].utf8))
}

/// A running program that answers in lines. It is killed when nobody holds it any more.
final class LineProgram {
    private let process = Process(), input = Pipe(), output = Pipe()
    private var buffer = Data()
    var running: Bool { process.isRunning }

    init(_ program: String, _ arguments: [String], in folder: URL, _ extra: [String: String] = [:]) throws {
        let dir = URL(fileURLWithPath: program).deletingLastPathComponent().path
        // a Vesper started from inside Claude Code must not look like a part of it
        var env = ProcessInfo.processInfo.environment.filter { !$0.key.hasPrefix("CLAUDE") || $0.key == "CLAUDE_CONFIG_DIR" }
        env["PATH"] = "\(dir):\(NSHomeDirectory())/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
        process.executableURL = URL(fileURLWithPath: program)
        process.arguments = arguments
        process.environment = env.merging(extra) { $1 }
        process.currentDirectoryURL = folder
        process.standardInput = input
        process.standardOutput = output
        process.standardError = output
        try process.run()
    }
    deinit { if process.isRunning { process.terminate() } }

    func send(_ data: Data, last: Bool = false) throws {
        try input.fileHandleForWriting.write(contentsOf: data)
        if last { try input.fileHandleForWriting.close() }
    }
    enum Line { case text(Data), end, abandoned }
    /// Waiting is cut in slices, so that Esc works while the model thinks.
    func read(seconds: Double, abandoned: () -> Bool) throws -> Line {
        let limit = Date().addingTimeInterval(seconds)
        while true {
            if let nl = buffer.firstIndex(of: 10) {
                let line = Data(buffer[buffer.startIndex..<nl])
                buffer = Data(buffer[buffer.index(after: nl)...])
                return .text(line)
            }
            if abandoned() { return .abandoned }
            var fd = pollfd(fd: output.fileHandleForReading.fileDescriptor, events: Int16(POLLIN), revents: 0)
            if poll(&fd, 1, 100) <= 0 {
                if Date() > limit { throw Codex.Failed(why: "it stopped answering") }
                continue
            }
            let chunk = output.fileHandleForReading.availableData
            if chunk.isEmpty {
                defer { buffer = Data() }
                return buffer.isEmpty ? .end : .text(buffer)
            }
            buffer.append(chunk)
        }
    }
}

/// Hands over each action of an answer while it is still being written.
struct Handover {
    var text = "", given = 0
    /// false = the plan was abandoned.
    mutating func add(_ more: String, _ onAction: (Action) -> Bool) -> Bool {
        text += more
        guard more.contains("}") else { return true }
        let ready = streamedActions(text)
        while given < ready.count { if !onAction(ready[given]) { return false }; given += 1 }
        return true
    }
    func finish(_ onAction: (Action) -> Bool) throws -> Plan? {
        let plan = try planJSON(text)
        for a in plan.actions.dropFirst(given) { if !onAction(a) { return nil } }
        return plan
    }
}

let answerFormat = "\nAnswer with one JSON object only, no other text, that fits this schema:\n" + schema

/// Claude Code or the Antigravity CLI, signed in by the user, with every tool taken away. One process per command; the next one is started ahead.
final class CommandLineAI: Planner {
    private let ai: AI
    private var spare: LineProgram?
    private let lock = NSLock()
    init(_ ai: AI) { self.ai = ai }
    var name: String { ai == .claude ? "Claude" : "Antigravity" }
    var seesPictures: Bool { ai == .claude } // agy takes only text
    private var model: String { ProcessInfo.processInfo.environment["VESPER_MODEL"] ?? (ai == .claude ? "sonnet" : "gemini-4-hydrogen-low") }

    private func start() throws -> LineProgram {
        guard let program = findProgram(ai == .claude ? "claude" : "agy") else { throw Codex.Failed(why: "its command line program is not installed. See the README", final: true) }
        if ai == .claude {
            return try LineProgram(program, ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--include-partial-messages", "--verbose",
                "--model", model, "--effort", "low", "--tools", "", "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands",
                "--no-session-persistence", "--system-prompt", rules + answerFormat], in: workDir)
        }
        // an agent of our own without tools. The deny rules are a second lock: agy runs shell commands without asking otherwise
        let folder = workDir.appendingPathComponent("antigravity"), agents = folder.appendingPathComponent(".agents/agents")
        try FileManager.default.createDirectory(at: agents, withIntermediateDirectories: true)
        try ("---\nname: vesper\ndescription: Plans steps for the Mac\ntools: []\nexcludeDefaultComponents: true\n---\n" + rules + answerFormat)
            .write(to: agents.appendingPathComponent("vesper.md"), atomically: true, encoding: .utf8)
        let deny = ["command", "read_file", "write_file", "read_url", "execute_url", "mcp", "unsandboxed"].map { "\"\($0)(*)\"" }.joined(separator: ",")
        return try LineProgram(program, ["-p=", "--input-format", "stream-json", "--output-format", "stream-json", "--model", model, "--sandbox", "--agent", "vesper",
            "--disable-slash-commands", "--log-file", "/dev/null", "--settings", "{\"toolPermission\":\"strict\",\"permissions\":{\"deny\":[\(deny)]}}"], in: folder)
    }
    func warm() {
        lock.lock(); defer { lock.unlock() }
        if spare?.running != true { spare = try? start() } // what is wrong is said at the next command
    }
    func cool() { lock.lock(); spare = nil; lock.unlock() }

    func plan(_ prompt: String, image: String?, talk: Talk, abandoned: () -> Bool, onAction: (Action) -> Bool) throws -> Plan? {
        lock.lock()
        let ready = talk.program ?? spare
        if talk.program == nil { spare = nil }
        lock.unlock()
        talk.program = nil // back only after a clean end: a stopped or confused one is not used again
        defer { DispatchQueue.global().async { self.warm() } }
        let program = try ready?.running == true ? ready! : start()
        var content: [[String: Any]] = [["type": "text", "text": prompt]]
        if let image, let data = FileManager.default.contents(atPath: image) {
            content.append(["type": "image", "source": ["type": "base64", "media_type": mediaType(data), "data": data.base64EncodedString()]])
        }
        var message = try JSONSerialization.data(withJSONObject: [ai == .claude ? "type" : "event": "user", "message": ["role": "user", "content": content]])
        message.append(10)
        try program.send(message)
        var answer = Handover(), noise = ""
        while true {
            switch try program.read(seconds: 30, abandoned: abandoned) {
            case .abandoned: return nil
            case .end: throw explain(noise)
            case .text(let line):
                guard let m = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { noise += String(decoding: line, as: UTF8.self) + "\n"; continue }
                switch try event(m) {
                case .nothing: continue
                case .words(let more): if !answer.add(more, onAction) { return nil }
                case .failed(let why): throw explain(why)
                case .end:
                    let plan = try answer.finish(onAction)
                    if plan != nil { talk.program = program }
                    return plan
                }
            }
        }
    }

    enum Event: Equatable { case nothing, words(String), end, failed(String) }
    /// What a line means. Throws when a tool is started or could be: Vesper must stay the only one that acts.
    func event(_ m: [String: Any]) throws -> Event {
        func tool(_ name: String) -> Codex.Failed { Codex.Failed(why: "it tried to use a tool (\(name))", final: true) }
        if ai == .claude {
            switch m["type"] as? String {
            case "system":
                if m["subtype"] as? String == "init", let tools = m["tools"] as? [Any], !tools.isEmpty { throw tool("\(tools[0])") }
            case "stream_event":
                let e = m["event"] as? [String: Any] ?? [:]
                if let block = (e["content_block"] as? [String: Any])?["type"] as? String, !["text", "thinking", "redacted_thinking"].contains(block) { throw tool(block) }
                if let more = (e["delta"] as? [String: Any])?["text"] as? String { return .words(more) }
            case "result":
                return m["is_error"] as? Bool == true ? .failed(m["result"] as? String ?? "no reply") : .end
            default: break
            }
            return .nothing
        }
        switch m["event"] as? String {
        case "init":
            // without our agent it would run with all its tools
            if (m["init"] as? [String: Any])?["agent"] as? String != "vesper" { throw Codex.Failed(why: "this version of Antigravity cannot run without tools. Update it", final: true) }
        case "step_update":
            let step = m["step_update"] as? [String: Any] ?? [:]
            switch step["step_type"] as? String {
            case "agent_response": if let more = step["text_delta"] as? String { return .words(more) }
            case "user_input", "system_message", nil: break
            case let other?: throw tool(step["tool_name"] as? String ?? other)
            }
        case "result":
            let r = m["result"] as? [String: Any] ?? [:]
            return r["status"] as? String == "SUCCESS" ? .end : .failed(r["error"] as? String ?? "no reply")
        default: break
        }
        return .nothing
    }
    func explain(_ text: String) -> Codex.Failed {
        let low = text.lowercased()
        if ["not logged in", "/login", "authentication", "unauthorized", "401", "sign in"].contains(where: low.contains) {
            return .init(why: "it is not signed in. Run “\(ai == .claude ? "claude" : "agy")” in Terminal and sign in", final: true)
        }
        if ["usage limit", "hit your limit", "limit reached", "quota", "resource_exhausted"].contains(where: low.contains) { return .init(why: "your \(name) usage limit is reached", final: true) }
        return .init(why: text.isEmpty ? "it stopped" : String(oneLine(text).prefix(160)))
    }
}

func mediaType(_ data: Data) -> String { data.starts(with: [0x89, 0x50]) ? "image/png" : "image/jpeg" }

/// Any AI with an OpenAI-style address: Ollama or LM Studio on this Mac, OpenRouter, Gemini, … It gets no tools; it can only write the plan.
final class WebAI: Planner {
    let name = "The AI"
    let seesPictures = true
    static let home = "http://localhost:11434/v1"
    static var address: String { ProcessInfo.processInfo.environment["VESPER_AI_URL"] ?? UserDefaults.standard.string(forKey: "aiAddress") ?? home }
    static var model: String { ProcessInfo.processInfo.environment["VESPER_MODEL"] ?? UserDefaults.standard.string(forKey: "aiModel") ?? "" }
    static func isLocal(_ address: String) -> Bool { ["localhost", "127.0.0.1", "[::1]", "::1"].contains(URL(string: address)?.host ?? "") }
    /// A key never travels unencrypted.
    static func mayCarryKey(_ address: String) -> Bool { isLocal(address) || URL(string: address)?.scheme?.lowercased() == "https" }
    func warm() {}
    func cool() {}

    private static let place: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "local.vesper.ai", kSecAttrAccount as String: "key"]
    /// Kept in the Keychain, never in a file.
    static var key: String {
        get {
            var found: CFTypeRef?
            SecItemCopyMatching(place.merging([kSecReturnData as String: true]) { $1 } as CFDictionary, &found)
            return (found as? Data).map { String(decoding: $0, as: UTF8.self) } ?? ""
        }
        set {
            SecItemDelete(place as CFDictionary)
            if !newValue.isEmpty { SecItemAdd(place.merging([kSecValueData as String: Data(newValue.utf8)]) { $1 } as CFDictionary, nil) }
        }
    }

    func plan(_ prompt: String, image: String?, talk: Talk, abandoned: () -> Bool, onAction: (Action) -> Bool) throws -> Plan? {
        if WebAI.model.isEmpty { throw Codex.Failed(why: "no model is set. Right-click the bat > AI > Another AI", final: true) }
        var given = false
        func act(_ a: Action) -> Bool { given = true; return onAction(a) }
        do { return try ask(prompt, image, forced: true, abandoned, act) }
        catch let e as Codex.Failed where !given && !e.final { return try ask(prompt, nil, forced: false, abandoned, act) } // some know no format, or no pictures
    }

    private func ask(_ prompt: String, _ image: String?, forced: Bool, _ abandoned: () -> Bool, _ onAction: (Action) -> Bool) throws -> Plan? {
        let address = WebAI.address.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        var user: Any = prompt
        if let image, let data = FileManager.default.contents(atPath: image) {
            user = [["type": "text", "text": prompt], ["type": "image_url", "image_url": ["url": "data:\(mediaType(data));base64,\(data.base64EncodedString())"]]]
        }
        var body: [String: Any] = ["model": WebAI.model, "stream": true, "messages": [["role": "system", "content": rules + answerFormat], ["role": "user", "content": user]]]
        if forced {
            body["response_format"] = ["type": "json_schema", "json_schema": ["name": "plan", "strict": true, "schema": try JSONSerialization.jsonObject(with: Data(schema.utf8))]]
            if WebAI.isLocal(address) { body["reasoning_effort"] = "none" } // a small model that thinks first takes half a minute
        }
        var arguments = ["-sSN", "--connect-timeout", "5", "-H", "Content-Type: application/json", "--data-binary", "@-"], secret: [String: String] = [:]
        let key = WebAI.mayCarryKey(address) ? WebAI.key : ""
        if !key.isEmpty { arguments += ["--variable", "%VESPER_KEY", "--expand-header", "Authorization: Bearer {{VESPER_KEY}}"]; secret = ["VESPER_KEY": key] } // not in the arguments, which every program can read
        let curl = try LineProgram("/usr/bin/curl", arguments + ["--", address + (address.hasSuffix("/chat/completions") ? "" : "/chat/completions")], in: workDir, secret)
        try curl.send(JSONSerialization.data(withJSONObject: body), last: true)
        var answer = Handover(), other = ""
        reading: while true {
            switch try curl.read(seconds: 90, abandoned: abandoned) { // a local model may have to load first
            case .abandoned: return nil
            case .end: break reading
            case .text(let line):
                let text = String(decoding: line, as: UTF8.self)
                if text.hasPrefix("data: [DONE]") { break reading }
                guard text.hasPrefix("data:"), let m = try? JSONSerialization.jsonObject(with: Data(text.dropFirst(5).utf8)) as? [String: Any], m["error"] == nil else {
                    if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !text.hasPrefix(":") { other += text + "\n" }
                    continue
                }
                let more = ((m["choices"] as? [[String: Any]])?.first?["delta"] as? [String: Any])?["content"] as? String ?? ""
                if !answer.add(more, onAction) { return nil }
            }
        }
        if answer.text.isEmpty { throw WebAI.explain(other) }
        return try answer.finish(onAction)
    }
    static func explain(_ text: String) -> Codex.Failed {
        let low = text.lowercased()
        if low.contains("could not connect") || low.contains("couldn't connect") || low.contains("could not resolve") || low.contains("failed to connect") { return .init(why: "nothing answers at \(address)", final: true) }
        if ["api key", "api_key", "unauthorized", "401", "authentication"].contains(where: low.contains) { return .init(why: "the key is missing or wrong. Right-click the bat > AI > Another AI", final: true) }
        return .init(why: text.isEmpty ? "it sent no answer" : String(oneLine(text).prefix(160)))
    }

    /// Asks for the address, model and key. false = cancelled.
    static func setUp() -> Bool {
        let box = NSStackView(frame: NSRect(x: 0, y: 0, width: 340, height: 140)), alert = NSAlert()
        box.orientation = .vertical
        box.alignment = .leading
        func field(_ title: String, _ value: String, _ f: NSTextField) -> NSTextField {
            f.stringValue = value
            f.widthAnchor.constraint(equalToConstant: 340).isActive = true
            f.setAccessibilityLabel(title)
            box.addArrangedSubview(NSTextField(labelWithString: title))
            box.addArrangedSubview(f)
            return f
        }
        let a = field("Address", address, NSTextField()), m = field("Model", model, NSTextField())
        let k = field("Key (empty for one on this Mac; kept in the Keychain)", key, NSSecureTextField())
        a.nextKeyView = m; m.nextKeyView = k; k.nextKeyView = a
        alert.messageText = "Another AI"
        alert.informativeText = "Any AI with an OpenAI-style address, for example Ollama, LM Studio or OpenRouter. It gets the same things Codex would: your command and what is on the screen."
        alert.accessoryView = box
        alert.addButton(withTitle: "Use it")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = m
        NSApp.activate(ignoringOtherApps: true)
        guard alert.runModal() == .alertFirstButtonReturn else { return false }
        let clean = { (f: NSTextField) in f.stringValue.trimmingCharacters(in: .whitespacesAndNewlines) }
        UserDefaults.standard.set(clean(a).isEmpty ? home : clean(a), forKey: "aiAddress")
        UserDefaults.standard.set(clean(m), forKey: "aiModel")
        if clean(k) != key { key = clean(k) }
        return true
    }
}

func aiSelftest() {
    // plans with words or a fence around them, and fields a loose model leaves out
    precondition((try? planJSON("Sure!\n```json\n{\"actions\":[{\"kind\":\"key\",\"text\":\"cmd+t\"}],\"done\":true,\"say\":\"ok\"}\n```"))?.actions.first?.text == "cmd+t")
    precondition((try? planJSON("I cannot do that")) == nil)
    precondition((try? planJSON("{\"actions\":[{\"kind\":\"click_xy\",\"text\":\"\"}],\"done\":true,\"say\":\"\"}")) == nil) // never a click at a made-up 0,0
    // each action once, also when it comes in pieces
    var h = Handover(), seen: [String] = []
    for part in ["{\"actions\":[{\"kind\":\"key\",\"target\":0,\"te", "xt\":\"a\",\"x\":0,\"y\":0},{\"kind\":\"key\",", "\"target\":0,\"text\":\"b\",\"x\":0,\"y\":0}],\"done\":true,\"say\":\"\"}"] {
        precondition(h.add(part) { seen.append($0.text); return true })
    }
    precondition((try? h.finish { seen.append($0.text); return true }) != nil && seen == ["a", "b"])
    // any tool ends it
    let c = CommandLineAI(.claude), g = CommandLineAI(.antigravity)
    precondition((try? c.event(["type": "stream_event", "event": ["content_block": ["type": "tool_use"]]])) == nil)
    precondition((try? c.event(["type": "system", "subtype": "init", "tools": ["Bash"]])) == nil && (try? c.event(["type": "system", "subtype": "init", "tools": [String]()])) == .nothing)
    precondition((try? c.event(["type": "stream_event", "event": ["delta": ["text": "x"]]])) == .words("x"))
    precondition((try? g.event(["event": "step_update", "step_update": ["step_type": "tool", "tool_name": "run_command"]])) == nil && (try? g.event(["event": "step_update", "step_update": ["step_type": "subagent"]])) == nil)
    precondition((try? g.event(["event": "init", "init": ["tools": [String]()]])) == nil && (try? g.event(["event": "init", "init": ["agent": "vesper"]])) == .nothing)
    precondition(c.explain("Not logged in · Please run /login").final && !c.explain("overloaded").final)
    precondition(WebAI.mayCarryKey("https://openrouter.ai/api/v1") && WebAI.mayCarryKey("http://localhost:11434/v1") && !WebAI.mayCarryKey("http://192.168.1.5/v1") && !WebAI.mayCarryKey("http://localhost.evil.com/v1"))
}
