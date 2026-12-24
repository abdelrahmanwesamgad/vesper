// Being called by name, knowing when a sentence or the talk is over, and the pointer that shows where Vesper works.
import Cocoa
import CoreAudio
import Speech

func spokenWords(_ text: String) -> [String] {
    text.lowercased().replacingOccurrences(of: "’", with: "'").split { !$0.isLetter && !$0.isNumber && $0 != "'" }.map(String.init)
}

/// How many words there are up to and with the name; nil = not called. The recognizer often writes the name as a word it knows better.
func nameEnd(_ text: String, learned: [String] = learnedNames) -> Int? {
    let names: Set = ["vesper", "vespers", "vesper's", "vespa", "vespar", "فيسبر", "فسبر", "ڤيسبر"]
    let words = text.split(separator: " ").enumerated().flatMap { i, w in spokenWords(String(w)).map { (word: $0, end: i + 1) } } // the end is counted as the words are cut off later
    let taught = learned.map(spokenWords).filter { !$0.isEmpty }
    for i in words.indices {
        if names.contains(words[i].word) { return words[i].end }
        for name in taught where words[i...].prefix(name.count).map(\.word) == name { return words[i + name.count - 1].end }
        // after a greeting whatever sounds like it will do: "hey vista", "hi fesber", "ok whisper", "hey best per"
        guard i > 0, greetings.contains(words[i - 1].word) else { continue }
        if soundsLikeName(words[i].word) { return words[i].end }
        if i + 1 < words.count, soundsLikeName(words[i].word + words[i + 1].word) { return words[i + 1].end }
    }
    return nil
}
let greetings: Set = ["hey", "hi", "ok", "okay", "hello", "hay", "يا", "هاي"]
func soundsLikeName(_ word: String) -> Bool {
    word.range(of: "^(?:[vfbwckj]|wh|ph)?[aeiou]+s+t?(?:[pbft]|th|ph)[aeiou]+r?s?$", options: .regularExpression) != nil
}
/// How the recognizer writes the name when this person says it, or another name they chose.
var learnedNames: [String] { UserDefaults.standard.stringArray(forKey: "learnedNames") ?? [] }
/// nil: too short or too common to be a name.
func lesson(_ said: String) -> String? {
    let words = spokenWords(said)
    return (1...4).contains(words.count) && words.joined().count >= 5 && !words.allSatisfy(greetings.contains) ? words.joined(separator: " ") : nil
}

/// After a pause macOS starts its text over. The pieces are put together, or the name and the first half of a sentence would be gone.
struct Transcript {
    private var before = "", now = ""
    mutating func add(_ text: String) -> String {
        let old = spokenWords(now), new = spokenWords(text)
        if !old.isEmpty, !new.isEmpty, new.count < old.count, new[0] != old[0] || new.count * 2 < old.count { before += now + " " }
        if !new.isEmpty { now = text }
        return before + now
    }
}

/// Tells when a voice begins that is clearly louder than the sound before it.
struct Loudness {
    private var usual: Float = 0, fast: Float = 0, since = 0.0
    /// level = loudness of the next piece of sound, seconds = its length
    mutating func freshStart(_ level: Float, _ seconds: Double) -> Bool {
        since += seconds
        fast += (level - fast) * Float(min(1, seconds / 0.06))
        defer { usual += (fast - usual) * Float(min(1, seconds / 0.8)) }
        // also now and then while people go on talking: the recognizer holds on to what it heard first
        guard fast > 0.004, since > 1.5 && fast > usual * 2 || since > 4 && fast > usual * 1.2 else { return false }
        usual = max(usual, fast); since = 0
        return true
    }
}

/// Names on the screen at the last look, so that a name is not heard as a common word.
final class Hints {
    private let lock = NSLock()
    private var names: [String] = []
    func set(_ labels: [String]) {
        var seen = Set<String>()
        let good = labels.compactMap { label -> String? in
            let name = label.components(separatedBy: CharacterSet(charactersIn: "|,:(“”\"")).lazy.map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty } ?? ""
            let words = name.split(separator: " ")
            guard (1...3).contains(words.count), (3...30).contains(name.count), name.first!.isUppercase || isArabic(name), !name.contains(where: \.isNumber), seen.insert(name).inserted else { return nil }
            return name
        }
        lock.lock(); names = Array(good.prefix(80)); lock.unlock()
    }
    var all: [String] { lock.lock(); defer { lock.unlock() }; return names }
}
let hints = Hints()

/// "PowerPoint", the way people say it, not "Microsoft PowerPoint".
func saidName(_ app: String) -> String { app.replacingOccurrences(of: "^(Microsoft|Google|Adobe) ", with: "", options: .regularExpression) }
func openApps() -> [String] { NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }.compactMap(\.localizedName).map(saidName) }
let installedApps = ((try? FileManager.default.contentsOfDirectory(atPath: "/Applications")) ?? []).filter { $0.hasSuffix(".app") }.map { saidName(String($0.dropLast(4))) }

/// One listening: sound in, text out. People may be talking in the room while it waits for the name, and the recognizer keeps to the voice it began with.
/// So a louder voice gets a fresh recognition that begins with the last moment of sound.
final class Ear {
    private let recognizer: SFSpeechRecognizer, forName: Bool, heard: (String?, Bool, Error?) -> Void
    private let lock = NSLock() // the sound comes on another thread
    private var request: SFSpeechAudioBufferRecognitionRequest?, recent: [AVAudioPCMBuffer] = [], loudness = Loudness()
    private var task: SFSpeechRecognitionTask?, transcript = Transcript()
    var called = false // the name was heard: what follows belongs to the same sentence

    init(_ recognizer: SFSpeechRecognizer, forName: Bool, heard: @escaping (String?, Bool, Error?) -> Void) {
        (self.recognizer, self.forName, self.heard) = (recognizer, forName, heard)
        begin()
    }
    private func begin() {
        let req = SFSpeechAudioBufferRecognitionRequest() // on-device only when the system decides; forcing it fails without the offline model
        // Apple advises 100 at most, but with all 152 names on a test Mac 31 of 40 app names were heard right, with 100 only 27, with none 25
        // the short commands of the language first: with them 44 of 50 were heard right in German, French and Arabic, without 38
        let commands = Texts.language == "en" ? [] : (saidIn[Texts.language] ?? [:]).filter { !isPart($0.key) }.values.flatMap { $0 }
        req.contextualStrings = Array((["Vesper"] + commands + openApps() + hints.all + installedApps).prefix(commands.count + 200))
        if forName {
            req.contextualStrings = ["Vesper", "Hey Vesper", "Hi Vesper", "OK Vesper", "Vesper stop", "Vesper open"] + learnedNames
            req.taskHint = .search // finds the name far more often
            req.requiresOnDeviceRecognition = true // the sound of the room never leaves this Mac
        }
        transcript = Transcript()
        let old = task
        lock.lock(); recent.forEach(req.append); request = req; lock.unlock()
        old?.cancel()
        task = recognizer.recognitionTask(with: req) { [weak self] result, error in
            DispatchQueue.main.async {
                guard let self, self.request === req else { return } // a fresh one has begun
                self.heard(result.map { self.transcript.add($0.bestTranscription.formattedString) }, result?.isFinal == true, error)
            }
        }
    }
    func add(_ sound: AVAudioPCMBuffer) {
        lock.lock(); defer { lock.unlock() }
        request?.append(sound)
        guard forName, !called, let copy = sound.copy() as? AVAudioPCMBuffer, let samples = sound.floatChannelData?[0], sound.frameLength > 0 else { return }
        recent.append(copy)
        while recent.dropFirst().reduce(0, { $0 + Double($1.frameLength) }) > sound.format.sampleRate * 0.8 { recent.removeFirst() }
        var sum: Float = 0
        for i in 0..<Int(sound.frameLength) { sum += samples[i] * samples[i] }
        if loudness.freshStart((sum / Float(sound.frameLength)).squareRoot(), Double(sound.frameLength) / sound.format.sampleRate) {
            DispatchQueue.main.async { [weak self] in if let self, !self.called, self.request != nil { self.begin() } }
        }
    }
    /// The recognizer stops by itself after a minute.
    func renew() { if !called, request != nil { begin() } }
    /// No more sound comes; the last words may still.
    func close() { lock.lock(); request?.endAudio(); lock.unlock() }
    func cancel() { lock.lock(); request = nil; lock.unlock(); task?.cancel() }
}

/// Listens for yes or no while a question is on the screen. The main queue stands still then, so a timer looks at what was heard.
final class AnswerEar {
    private let recognizer: SFSpeechRecognizer, answered: (Bool) -> Void
    private let lock = NSLock() // the sound and the words come on other threads
    private var request: SFSpeechAudioBufferRecognitionRequest?, task: SFSpeechRecognitionTask?, timer: Timer?
    private var said = "", since = Date(), over = false, empty = 0

    init(_ recognizer: SFSpeechRecognizer, answered: @escaping (Bool) -> Void) {
        (self.recognizer, self.answered) = (recognizer, answered)
        recognizer.queue = OperationQueue()
        begin()
        let timer = Timer(timeInterval: 0.1, repeats: true) { [weak self] _ in self?.look() }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }
    private func begin() {
        let req = SFSpeechAudioBufferRecognitionRequest()
        req.contextualStrings = Texts.said("#yes") + Texts.said("#no")
        lock.lock(); (request, said, since, over) = (req, "", Date(), false); lock.unlock()
        task?.cancel()
        task = recognizer.recognitionTask(with: req) { [weak self] result, error in
            guard let self else { return }
            self.lock.lock(); defer { self.lock.unlock() }
            guard self.request === req else { return }
            if let text = result?.bestTranscription.formattedString, !text.isEmpty, text != self.said { (self.said, self.since) = (text, Date()) }
            if !self.over, error != nil || result?.isFinal == true { (self.over, self.since) = (true, Date()) }
        }
    }
    func add(_ sound: AVAudioPCMBuffer) { lock.lock(); request?.append(sound); lock.unlock() }
    private func look() {
        lock.lock(); let (said, still, over) = (said, Date().timeIntervalSince(since), over); lock.unlock()
        let answer = answerIn(said)
        // a no counts at once; a yes must stand still, it may become "yesterday"
        if let answer, !answer || still > 0.5 { close(); answered(answer); return }
        empty = over && said.isEmpty && still > 0.5 ? empty + 1 : said.isEmpty ? empty : 0
        if empty > 5 { close() } else if still > (over ? 0.5 : 1), over || !said.isEmpty { begin() } // other talk must not stick to the answer
    }
    func close() { timer?.invalidate(); lock.lock(); request = nil; lock.unlock(); task?.cancel() }
}

/// "OK bye bye", "see you later Vesper": nothing but a goodbye.
func isGoodbye(_ text: String) -> Bool {
    if goodbyeHere(spokenWords(text).joined(separator: " ")) { return true }
    let said = plainArabic(spokenWords(text).joined(separator: " "))
    let polite = "(?:(?:ok|okay|alright|great|cool|thanks|thank you|and|vesper|طيب|شكرا) )*"
    let bye = "(?:(?:bye|good bye|goodbye)(?: bye)*(?: for now)?|bye-?bye|see (?:you|ya)(?: later| soon| tomorrow| around)?|talk to you later|stop listening|باي(?: باي)?|مع السلامه|وداعا|اشوفك بعدين)"
    return said.range(of: "^\(polite)\(bye)(?: \(bye))*(?: vesper)?$", options: .regularExpression) != nil
}

/// Sentences that can be whole although their last word looks open.
private let wholeEnd = ["\\b(the|this|that) .*(?<!\\b(?:can|could|would) )\\b(i|you|he|she|we|they)('\\w+)? ", // "the file I was looking for"
                        "(show|tell) me \\S+$", "\\b(button|link|one|\\w*thing) to click on$", "\\b(now|so|then|or) what$",
                        "\\bdon't know (how|what|who|where|when|which)$", "\\bif you (want|need|have) to$"].joined(separator: "|")

/// How long to wait for more words: a goodbye goes at once, a sentence that cannot end here ("could you just") gets the longest.
func pauseAfter(_ text: String) -> TimeInterval {
    if isGoodbye(text) { return 0.4 }
    let words = spokenWords(plainArabic(text)), said = words.joined(separator: " ")
    func ends(_ list: String) -> Bool { list.components(separatedBy: ", ").contains { said == $0 || said.hasSuffix(" " + $0) } }
    // "what is this for" can be whole, "a summary of" cannot
    let whole = words.dropLast().contains { ["what", "what's", "which", "who", "how", "when", "where", "وش", "ايش", "ايه"].contains($0) }
        || words.suffix(12).joined(separator: " ").range(of: wholeEnd, options: .regularExpression) != nil
    if ["tell me", "show me", "please open", "can you please", "could you please", "can you show me", "could you show me", "can you tell me", "could you tell me",
        "ابغى", "انا ابغى", "اريد", "انا اريد", "اشرح لي", "ممكن تشرح لي", "اشرح لي كيف", "اكتب لي", "ارسم لي", "ما هو", "ما هي", "وش هو"].contains(said) { return 3.5 }
    if ends("and, or, but, the, an, my, your, because, just, um, uh, gonna, wanna, and then, can you, could you, would you, want you, do you, what about, how about, how to, how to do, "
          + "what does, how does, difference between, tell me about, more about, something about, you know about, و, على, الى, عن, بين, مع, ان, او, اللي, "
          + "افتح لي, تفتح لي, ابغى افتح, عايز افتح, لو سمحت افتح") { return 3.5 }
    if !whole, ends("can you open, could you open, would you open, just open, maybe open, want to open, like to open, you to open, you please open, and open, then open, click on, "
          + "i would like, i'd like, email about, message about, summary about, post about, and can you show me, and could you show me, and can you tell me, and could you tell me, "
          + "explain to me, teach me, ممكن تفتح") { return 3.5 }
    if ends("to, of, for, with, from, into, tell you, i, i'm, you're, i'd, i'll, what, what's, which, who, how, when, where, if, called") { return whole ? 2.5 : 3.5 }
    if ends("a, is, are, so, then, need, want, hey, في, من, ممكن, عايز") { return 2.5 }
    return words.count == 1 && instant(text) == nil ? 1.5 : 0.9
}

/// An open Bluetooth microphone turns the sound of the headphones into that of a phone call.
func bluetoothMicrophone() -> Bool {
    func read(_ id: AudioObjectID, _ what: AudioObjectPropertySelector) -> UInt32 {
        var where_ = AudioObjectPropertyAddress(mSelector: what, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var value: UInt32 = 0, size = UInt32(MemoryLayout<UInt32>.size)
        return AudioObjectGetPropertyData(id, &where_, 0, nil, &size, &value) == noErr ? value : 0
    }
    let type = read(read(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultInputDevice), kAudioDevicePropertyTransportType)
    return type == kAudioDeviceTransportTypeBluetooth || type == kAudioDeviceTransportTypeBluetoothLE
}

// MARK: - pointer

var showPointer: (CGPoint, Bool) -> Void = { _, _ in } // set by the app; true = a click

/// Vesper's own pointer. It follows the work and never holds it up; the user's mouse stays theirs.
final class Pointer {
    private static let size = NSSize(width: 150, height: 90), tip = CGPoint(x: 30, y: 30) // from the top left
    let window = NSPanel(contentRect: NSRect(origin: .zero, size: size), styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: false)
    private let ring = CAShapeLayer()
    private var hiding: DispatchWorkItem?

    private final class Arrow: NSView {
        override var isFlipped: Bool { true }
        override func draw(_ dirty: NSRect) {
            let t = Pointer.tip
            let p = NSBezierPath()
            for (n, q) in [(0, 0), (0, 25), (6.5, 19), (11, 29), (15.5, 27), (11, 17.5), (19.5, 17)].enumerated() {
                let at = NSPoint(x: t.x + q.0, y: t.y + q.1)
                if n == 0 { p.move(to: at) } else { p.line(to: at) }
            }
            p.close()
            p.lineJoinStyle = .round
            p.lineWidth = 3
            NSColor.white.setStroke(); p.stroke()
            Look.main.setFill(); p.fill()
            let name = "Vesper" as NSString, look: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: NSColor.white]
            let s = name.size(withAttributes: look), box = NSRect(x: t.x + 20, y: t.y + 27, width: s.width + 14, height: s.height + 6)
            NSBezierPath(roundedRect: box, xRadius: box.height / 2, yRadius: box.height / 2).fill()
            name.draw(at: NSPoint(x: box.minX + 7, y: box.minY + 3), withAttributes: look)
        }
    }
    init() {
        window.backgroundColor = .clear
        window.isOpaque = false
        window.hasShadow = false
        window.level = .screenSaver
        window.ignoresMouseEvents = true
        window.isReleasedWhenClosed = false
        window.hidesOnDeactivate = false
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        let view = Arrow(frame: NSRect(origin: .zero, size: Pointer.size))
        view.wantsLayer = true
        window.contentView = view
        ring.path = CGPath(ellipseIn: CGRect(x: -20, y: -20, width: 40, height: 40), transform: nil)
        ring.position = Pointer.tip
        ring.fillColor = nil
        ring.lineWidth = 3
        ring.opacity = 0
        view.layer?.addSublayer(ring)
    }
    private func corner(_ p: CGPoint) -> NSPoint {
        NSPoint(x: p.x - Pointer.tip.x, y: (NSScreen.screens.first?.frame.maxY ?? 0) - p.y + Pointer.tip.y - Pointer.size.height)
    }
    /// p counts from the top left of the main display, like the accessibility frames.
    func go(to p: CGPoint, click: Bool, from start: CGPoint) {
        hiding?.cancel()
        window.contentView?.needsDisplay = true // the color may have changed
        ring.strokeColor = Look.main.cgColor
        if !window.isVisible || window.alphaValue < 1 {
            if !window.isVisible { window.setFrameOrigin(corner(start)) }
            window.animator().alphaValue = 1
            window.orderFrontRegardless()
        }
        NSAnimationContext.runAnimationGroup({ c in
            c.duration = 0.2
            c.timingFunction = CAMediaTimingFunction(name: .easeOut)
            window.animator().setFrame(NSRect(origin: corner(p), size: Pointer.size), display: true)
        }, completionHandler: { if click { self.pulse() } })
    }
    private func pulse() {
        let grow = CABasicAnimation(keyPath: "transform.scale"), fade = CABasicAnimation(keyPath: "opacity"), both = CAAnimationGroup()
        grow.fromValue = 0.2; grow.toValue = 1.2
        fade.fromValue = 1; fade.toValue = 0
        both.animations = [grow, fade]
        both.duration = 0.45
        ring.add(both, forKey: "pulse")
    }
    func hide(after s: TimeInterval) {
        hiding?.cancel()
        let work = DispatchWorkItem { [window] in
            NSAnimationContext.runAnimationGroup({ $0.duration = 0.25; window.animator().alphaValue = 0 }, completionHandler: { if window.alphaValue == 0 { window.orderOut(nil) } })
        }
        hiding = work
        DispatchQueue.main.asyncAfter(deadline: .now() + s, execute: work)
    }
}

/// Where an action happens on the screen, if it has a place.
func actionSpot(_ a: Action, _ elements: [Element], _ corner: CGPoint) -> CGPoint? {
    switch a.kind {
    case "highlight" where a.x != 0 || a.y != 0: return CGPoint(x: CGFloat(a.x) + corner.x, y: CGFloat(a.y) + corner.y)
    case "click", "highlight": return elements.indices.contains(a.target) ? frame(elements[a.target].ax).map { CGPoint(x: $0.midX, y: $0.midY) } : nil
    case "label" where a.y == 0: return nil // Canvas.label finds its place
    case "click_xy", "label": return CGPoint(x: CGFloat(a.x) + corner.x, y: CGFloat(a.y) + corner.y)
    case "type":
        guard let e = attr(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute), let f = frame(e as! AXUIElement) else { return nil }
        return CGPoint(x: f.minX + min(f.width / 2, 40), y: f.minY + min(f.height / 2, 20))
    case "scroll", "window":
        guard let w = attr(AXUIElementCreateApplication(keyboardPid()), kAXFocusedWindowAttribute), let f = frame(w as! AXUIElement) else { return nil }
        return CGPoint(x: f.midX, y: a.kind == "scroll" ? f.midY : f.minY + 14)
    default: return nil
    }
}

func hearingSelftest() {
    var l = Loudness()
    func starts(_ level: Float, _ seconds: Double) -> Int { (0..<Int(seconds / 0.02)).filter { _ in l.freshStart(level, 0.02) }.count }
    precondition(starts(0.001, 3) == 0 && starts(0.05, 1) == 1 && starts(0.05, 2) == 0 && starts(0.2, 1) == 1 && starts(0.001, 5) == 0)
    hints.set(["Amelia, see you tomorrow, 12:45", "Send", "12:45", "a long line of text that is no name at all", "Amelia"])
    precondition(hints.all == ["Amelia", "Send"], "\(hints.all)")
    hints.set([])
    precondition(nameEnd("hi vista open Safari") == 2 && nameEnd("I like this vista") == nil)
    precondition(["hey fesber what", "Hey, Vesta open", "OK whisper stop", "hey besper", "Hey Esther what"].allSatisfy { nameEnd($0, learned: []) == 2 } && nameEnd("hey best per go", learned: []) == 3)
    precondition(["hey just wait", "hey is there more", "hi first of all", "okay but this is", "hey best buy", "hello sister", "it is faster", "hey what is up"].allSatisfy { nameEnd($0, learned: []) == nil })
    precondition(nameEnd("so hey computer open", learned: ["hey computer"]) == 3 && nameEnd("hey you", learned: ["hey computer"]) == nil)
    precondition(lesson("Hey, Best Purr!") == "hey best purr" && lesson("Hey") == nil && lesson("hey hi hello") == nil && lesson("so I said to him yesterday") == nil)
    var t = Transcript()
    precondition(["Hey", "Hey Vesper", "Open", "Open Safari"].map { t.add($0) }.last == "Hey Vesper Open Safari")
    var u = Transcript()
    precondition(["Could you", "Could you just open", "Could you just", "Could you just open the notes"].map { u.add($0) }.last == "Could you just open the notes") // a correction, not a new piece
    precondition(nameEnd("so I said hey Vesper open Safari") == 5 && nameEnd("Vespa, stop") == 1 && nameEnd("he whispered it") == nil)
    for s in ["Bye bye", "bye", "OK, bye-bye!", "See you later", "see ya", "Thanks, see you later Vesper", "OK great goodbye", "stop listening", "مع السلامة", "باي باي"] { precondition(isGoodbye(s), s) }
    for s in ["say bye to Sara", "write see you later", "type goodbye", "see you later alligator", "thank you", "open Goodbye", "stop"] { precondition(!isGoodbye(s), s) }
    for s in ["Could you just", "You're", "And I'm gonna tell you what's", "yeah it's called skydive and", "can you", "It's like can you open", "a summary of", "OK what about",
              "Could you open PowerPoint and explain to me how", "explain how to", "what is the", "write an email about", "can you show me", "please open", "can you explain to me", "hey there brother could you teach me",
              "close this window and can you open", "read this email and can you tell me", "قارن بين", "أريد أن", "ممكن تفتح"] { precondition(pauseAfter(s) > 3, s) }
    for s in ["what is this button for", "show me how", "the file I was looking for", "find the file I'm looking for", "delete the ones I don't want", "now what", "zoom in if you need to", "press command A"] { precondition(pauseAfter(s) == 2.5, s) }
    for s in ["open Safari", "turn it on", "is it open", "is this file safe to open", "what can you open", "what is this email about", "open the file I told you about", "which button do I click on",
              "open Safari please", "open Chrome can you please", "I can't find it can you show me", "show me the button to click on", "ايش ممكن تفتح"] { precondition(pauseAfter(s) < 1, s) }
    let long = String(repeating: "the cat ", count: 2500), begun = Date(); _ = pauseAfter(long); precondition(Date().timeIntervalSince(begun) < 1) // it runs with every new word
    precondition(pauseAfter("see you later") < 0.5)
    precondition(saidName("Microsoft PowerPoint") == "PowerPoint" && saidName("Google Chrome") == "Chrome" && saidName("Google") == "Google")
}
