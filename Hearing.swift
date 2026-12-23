// Being called by name, knowing when a sentence or the talk is over, and the pointer that shows where Vesper works.
import Cocoa
import CoreAudio

func spokenWords(_ text: String) -> [String] {
    text.lowercased().replacingOccurrences(of: "’", with: "'").split { !$0.isLetter && !$0.isNumber && $0 != "'" }.map(String.init)
}

/// How many words there are up to and with the name; nil = not called. The recognizer often writes the name as a word it knows better.
func nameEnd(_ text: String) -> Int? {
    let names: Set = ["vesper", "vespers", "vesper's", "vespa", "vespar", "فيسبر", "فسبر", "ڤيسبر"]
    return text.split(separator: " ").firstIndex { spokenWords(String($0)).contains(where: names.contains) }.map { $0 + 1 } // counted as they are cut off later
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

/// "OK bye bye", "see you later Vesper": nothing but a goodbye.
func isGoodbye(_ text: String) -> Bool {
    let said = plainArabic(spokenWords(text).joined(separator: " "))
    let polite = "(?:(?:ok|okay|alright|great|cool|thanks|thank you|and|vesper|طيب|شكرا) )*"
    let bye = "(?:(?:bye|good bye|goodbye)(?: bye)*(?: for now)?|bye-?bye|see (?:you|ya)(?: later| soon| tomorrow| around)?|talk to you later|stop listening|باي(?: باي)?|مع السلامه|وداعا|اشوفك بعدين)"
    return said.range(of: "^\(polite)\(bye)(?: \(bye))*(?: vesper)?$", options: .regularExpression) != nil
}

/// How long to wait for more words. An unfinished sentence ("could you just") gets longer, a goodbye goes at once.
func pauseAfter(_ text: String) -> TimeInterval {
    if isGoodbye(text) { return 0.4 }
    let words = spokenWords(text), said = words.joined(separator: " ")
    let open: Set = ["and", "or", "but", "to", "the", "a", "an", "my", "your", "of", "for", "with", "from", "into", "so", "because", "then", "is", "are", "i", "i'm", "you're", "i'd", "i'll",
                     "what", "what's", "which", "who", "how", "when", "where", "if", "just", "um", "uh", "gonna", "want", "wanna", "need", "called", "و", "في", "على", "من", "الى", "إلى", "ممكن", "عايز"]
    if open.contains(words.last ?? "") || ["can you", "could you", "would you", "want you", "tell you", "hey"].contains(where: { said == $0 || said.hasSuffix(" " + $0) }) { return 2.5 }
    return words.count == 1 && instant(text) == nil ? 1.5 : 0.9
}

/// A reply that says nothing the user does not see: shown, not read aloud, so the next command need not wait for it.
func isPlainDone(_ reply: String, to command: String) -> Bool {
    if let (_, say) = instant(command) { return reply == say || reply == inLanguage(of: command, say) }
    return ["done", "all done", "تم"].contains(spokenWords(reply).joined(separator: " "))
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
    case "click", "highlight": return elements.indices.contains(a.target) ? frame(elements[a.target].ax).map { CGPoint(x: $0.midX, y: $0.midY) } : nil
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
    var t = Transcript()
    precondition(["Hey", "Hey Vesper", "Open", "Open Safari"].map { t.add($0) }.last == "Hey Vesper Open Safari")
    var u = Transcript()
    precondition(["Could you", "Could you just open", "Could you just", "Could you just open the notes"].map { u.add($0) }.last == "Could you just open the notes") // a correction, not a new piece
    precondition(nameEnd("so I said hey Vesper open Safari") == 5 && nameEnd("Vespa, stop") == 1 && nameEnd("he whispered it") == nil)
    for s in ["Bye bye", "bye", "OK, bye-bye!", "See you later", "see ya", "Thanks, see you later Vesper", "OK great goodbye", "stop listening", "مع السلامة", "باي باي"] { precondition(isGoodbye(s), s) }
    for s in ["say bye to Sara", "write see you later", "type goodbye", "see you later alligator", "thank you", "open Goodbye", "stop"] { precondition(!isGoodbye(s), s) }
    for s in ["Could you just", "You're", "And I'm gonna tell you what's", "yeah it's called skydive and", "can you"] { precondition(pauseAfter(s) > 2, s) }
    precondition(pauseAfter("open Safari") < 1 && pauseAfter("turn it on") < 1 && pauseAfter("see you later") < 0.5)
    precondition(isPlainDone("Done.", to: "write hello in the note") && !isPlainDone("651.", to: "what is 93 times 7") && !isPlainDone("Done, but the last one failed.", to: "close them"))
    precondition(isPlainDone(instant("scroll down")!.1, to: "scroll down") && !isPlainDone("I couldn't do that: no app.", to: "scroll down"))
}
