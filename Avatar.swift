// Vesper's avatar: an original little dusk bat, drawn in code.
import Cocoa

enum Mood: CaseIterable { case idle, listening, thinking, working, happy }

final class Bat: NSView {
    var mood = Mood.idle { didSet { needsDisplay = true } }
    var tap: () -> Void = {}
    private var t = 0.0
    private var timer: Timer?

    func animate() {
        timer = Timer.scheduledTimer(withTimeInterval: 1.0 / 20, repeats: true) { [weak self] _ in
            self?.t += 1.0 / 20
            self?.needsDisplay = true
        }
    }

    // a click taps, a drag moves the window (and never taps)
    var onMove: () -> Void = {}
    private var downAt = NSPoint.zero, origin = NSPoint.zero, dragged = false

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {
        downAt = NSEvent.mouseLocation
        origin = window?.frame.origin ?? .zero
        dragged = false
    }
    override func mouseDragged(with event: NSEvent) {
        let p = NSEvent.mouseLocation
        if !dragged, hypot(p.x - downAt.x, p.y - downAt.y) < 3 { return }
        dragged = true
        window?.setFrameOrigin(NSPoint(x: origin.x + p.x - downAt.x, y: origin.y + p.y - downAt.y))
        onMove()
    }
    override func mouseUp(with event: NSEvent) { if !dragged { tap() } }

    private func color(_ hex: Int) -> NSColor {
        NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
    }
    private func oval(_ x: Double, _ y: Double, _ w: Double, _ h: Double, _ c: NSColor) {
        c.setFill()
        NSBezierPath(ovalIn: NSRect(x: x - w / 2, y: y - h / 2, width: w, height: h)).fill()
    }
    private func shape(_ c: NSColor, _ start: (Double, Double), _ curves: [(Double, Double, Double, Double)]) {
        let p = NSBezierPath()
        p.move(to: NSPoint(x: start.0, y: start.1))
        var from = p.currentPoint
        for (cx, cy, x, y) in curves { // quadratic curves
            let to = NSPoint(x: x, y: y)
            p.curve(to: to, controlPoint1: NSPoint(x: from.x + (cx - from.x) * 2 / 3, y: from.y + (cy - from.y) * 2 / 3),
                    controlPoint2: NSPoint(x: to.x + (cx - to.x) * 2 / 3, y: to.y + (cy - to.y) * 2 / 3))
            from = to
        }
        p.close()
        c.setFill()
        p.fill()
    }

    /// Designed on a 120 x 120 grid, y up.
    override func draw(_ dirty: NSRect) {
        let body = color(0x8B6FE8), dark = color(0x5B43B5), ink = color(0x1F1740), pink = color(0xFF9EC4), gold = color(0xFFC857)
        NSGraphicsContext.saveGraphicsState()
        let scale = NSAffineTransform()
        scale.scale(by: bounds.width / 120)
        scale.concat()

        let busy = mood == .working
        let bob = sin(t * (busy ? 9 : 2.2)) * (busy ? 3 : 2)
        oval(60, 10, 46 - bob * 2, 7, NSColor.black.withAlphaComponent(0.18))
        let shift = NSAffineTransform()
        shift.translateX(by: 0, yBy: bob)
        shift.concat()

        let flap = sin(t * (busy ? 18 : mood == .happy ? 10 : 2.2)) * (busy || mood == .happy ? 9 : 3)
        for side in [-1.0, 1.0] { // wings
            func x(_ d: Double) -> Double { 60 + side * d }
            shape(dark, (x(26), 60), [(x(46), 78 + flap, x(56), 64 + flap), (x(50), 56 + flap, x(52), 42 + flap),
                                      (x(45), 48 + flap / 2, x(40), 38 + flap / 2), (x(36), 46, x(26), 40)])
        }
        let perk = mood == .listening ? 8.0 + sin(t * 8) * 2 : 0
        for side in [-1.0, 1.0] { // ears
            func x(_ d: Double) -> Double { 60 + side * d }
            shape(body, (x(8), 82), [(x(18), 108 + perk, x(30), 108 + perk), (x(37), 92, x(32), 68)])
            shape(pink, (x(15), 82), [(x(21), 99 + perk, x(28), 100 + perk), (x(31), 89, x(28), 76)])
        }
        oval(60, 54, 70, 66, body)
        oval(48, 22, 11, 9, dark); oval(72, 22, 11, 9, dark) // feet
        oval(60, 38, 38, 26, color(0xC9B8FF))
        shape(gold, (60, 46), [(48, 42, 55, 31), (61, 26, 68, 33), (56, 32, 60, 46)]) // crescent on the tummy

        let blink = mood == .idle && t.truncatingRemainder(dividingBy: 4) > 3.85
        for side in [-1.0, 1.0] {
            let x = 60 + side * 15
            oval(x + side * 7, 53, 11, 6, pink.withAlphaComponent(0.75)) // cheeks
            if mood == .happy || blink {
                let arc = NSBezierPath()
                arc.appendArc(withCenter: NSPoint(x: x, y: mood == .happy ? 61 : 67), radius: 7,
                              startAngle: mood == .happy ? 20 : 200, endAngle: mood == .happy ? 160 : 340)
                arc.lineWidth = 3.2
                arc.lineCapStyle = .round
                ink.setStroke()
                arc.stroke()
                continue
            }
            let big = mood == .listening ? 2.0 : 0
            oval(x, 64, 17 + big, 19 + big, ink)
            let lookX = mood == .thinking ? sin(t * 3) * 2.5 : 0, lookY = mood == .thinking ? 3.0 : 0
            oval(x + 3 + lookX, 68 + lookY, 6.5, 6.5, .white)
            oval(x - 3 + lookX, 60 + lookY, 3, 3, .white)
        }
        if mood == .listening { oval(60, 50, 7, 8, ink) }
        else { // little smile with one fang
            shape(ink, (54, 52), [(60, 44, 66, 52), (60, 49, 54, 52)])
            shape(.white, (61.5, 49.6), [(62.5, 49.8, 65, 51), (63.5, 45, 63.5, 45)])
        }
        if mood == .thinking { // three dots
            for i in 0..<3 { oval(92 + Double(i) * 9, 100 + max(0, sin(t * 6 - Double(i))) * 5, 6, 6, gold) }
        }
        NSGraphicsContext.restoreGraphicsState()
    }
}

/// All moods side by side on a dark card, for checking the art.
func renderMoods(to path: String) {
    let size = 240.0, moods = Mood.allCases
    let image = NSImage(size: NSSize(width: size * Double(moods.count), height: size))
    image.lockFocus()
    NSColor(white: 0.11, alpha: 1).setFill()
    NSRect(origin: .zero, size: image.size).fill()
    for (i, mood) in moods.enumerated() {
        let v = Bat(frame: NSRect(x: 0, y: 0, width: size, height: size))
        v.mood = mood
        NSGraphicsContext.saveGraphicsState()
        let move = NSAffineTransform()
        move.translateX(by: size * Double(i), yBy: 0)
        move.concat()
        v.draw(v.bounds)
        NSGraphicsContext.restoreGraphicsState()
    }
    image.unlockFocus()
    if let tiff = image.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
        try? png.write(to: URL(fileURLWithPath: path))
    }
}

/// The app icon: the bat on a night-blue tile.
func renderIcon(to path: String) {
    let image = NSImage(size: NSSize(width: 1024, height: 1024))
    image.lockFocus()
    NSColor(srgbRed: 0.10, green: 0.08, blue: 0.22, alpha: 1).setFill()
    NSBezierPath(roundedRect: NSRect(x: 100, y: 100, width: 824, height: 824), xRadius: 186, yRadius: 186).fill()
    let move = NSAffineTransform()
    move.translateX(by: 152, yBy: 140)
    move.concat()
    Bat(frame: NSRect(x: 0, y: 0, width: 720, height: 720)).draw(.zero)
    image.unlockFocus()
    if let tiff = image.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
        try? png.write(to: URL(fileURLWithPath: path))
    }
}
