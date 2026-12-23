// Vesper's avatar: an original little dusk bat, drawn in code.
import Cocoa

enum Mood: CaseIterable { case idle, listening, thinking, working, happy }

enum Avatar: String, CaseIterable {
    case bat, cat, ghost, picture
    var title: String { tr(self == .picture ? "Your picture" : rawValue.capitalized) }
}

/// What the user chose in the settings.
enum Look {
    static let usual = (main: 0x8B6FE8, second: 0xFFC857)
    private static func number(_ key: String) -> Int? { UserDefaults.standard.object(forKey: key) as? Int }
    static var main: NSColor { color(number("color") ?? usual.main) }
    static var second: NSColor { color(number("color2") ?? usual.second) }
    static var avatar: Avatar { Avatar(rawValue: UserDefaults.standard.string(forKey: "avatar") ?? "") ?? .bat }
    static func color(_ hex: Int) -> NSColor {
        NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
    }
    static func hex(_ c: NSColor) -> Int {
        guard let c = c.usingColorSpace(.sRGB) else { return usual.main }
        let part = { (v: CGFloat) in Int((min(1, max(0, v)) * 255).rounded()) }
        return part(c.redComponent) << 16 | part(c.greenComponent) << 8 | part(c.blueComponent)
    }
    private static let file = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Vesper/avatar.png")
    private(set) static var picture: NSImage? = NSImage(contentsOf: file)
    /// Keeps the middle of the picture, small; the original is not needed again.
    static func keep(_ image: NSImage) -> Bool {
        let side = min(image.size.width, image.size.height)
        guard side > 0, let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 256, pixelsHigh: 256, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                                   colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return false }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: NSRect(x: 0, y: 0, width: 256, height: 256), from: NSRect(x: (image.size.width - side) / 2, y: (image.size.height - side) / 2, width: side, height: side), operation: .copy, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard let png = rep.representation(using: .png, properties: [:]), (try? png.write(to: file)) != nil else { return false }
        picture = NSImage(data: png)
        return true
    }
}

final class Bat: NSView {
    var avatar: Avatar? // nil = the chosen one
    var plain = false // the app icon keeps the original colors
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

    private func color(_ hex: Int) -> NSColor { Look.color(hex) }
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
        let kind = plain ? .bat : avatar ?? Look.avatar
        let body = plain ? color(Look.usual.main) : Look.main, gold = plain ? color(Look.usual.second) : Look.second
        let dark = body.blended(withFraction: 0.38, of: color(0x140A46)) ?? body, light = body.blended(withFraction: 0.55, of: .white) ?? body
        let ink = color(0x1F1740), pink = color(0xFF9EC4)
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

        if kind == .picture, let image = Look.picture {
            let round = NSRect(x: 18, y: 18, width: 84, height: 84), edge = NSBezierPath(ovalIn: round)
            NSGraphicsContext.saveGraphicsState()
            edge.addClip()
            image.draw(in: round)
            NSGraphicsContext.restoreGraphicsState()
            (mood == .idle || mood == .happy ? body : gold).setStroke()
            edge.lineWidth = mood == .listening ? 7 + sin(t * 8) * 2 : 5
            edge.stroke()
            if mood == .thinking { for i in 0..<3 { oval(92 + Double(i) * 9, 104 + max(0, sin(t * 6 - Double(i))) * 5, 6, 6, gold) } }
            NSGraphicsContext.restoreGraphicsState()
            return
        }
        let flap = sin(t * (busy ? 18 : mood == .happy ? 10 : 2.2)) * (busy || mood == .happy ? 9 : 3)
        if kind == .bat { for side in [-1.0, 1.0] { // wings
            func x(_ d: Double) -> Double { 60 + side * d }
            shape(dark, (x(26), 60), [(x(46), 78 + flap, x(56), 64 + flap), (x(50), 56 + flap, x(52), 42 + flap),
                                      (x(45), 48 + flap / 2, x(40), 38 + flap / 2), (x(36), 46, x(26), 40)])
        } }
        if kind == .cat { // tail
            let tail = NSBezierPath()
            tail.move(to: NSPoint(x: 86, y: 30))
            tail.curve(to: NSPoint(x: 104 + flap / 2, y: 66), controlPoint1: NSPoint(x: 112, y: 24), controlPoint2: NSPoint(x: 98, y: 50))
            tail.lineWidth = 9; tail.lineCapStyle = .round
            dark.setStroke(); tail.stroke()
        }
        let perk = mood == .listening ? 8.0 + sin(t * 8) * 2 : 0
        if kind != .ghost { for side in [-1.0, 1.0] { // ears
            func x(_ d: Double) -> Double { 60 + side * d }
            if kind == .cat {
                shape(body, (x(6), 80), [(x(16), 92, x(27), 104 + perk), (x(33), 90, x(34), 66)])
                shape(pink, (x(14), 80), [(x(20), 88, x(26), 95 + perk), (x(29), 86, x(29), 74)])
                continue
            }
            shape(body, (x(8), 82), [(x(18), 108 + perk, x(30), 108 + perk), (x(37), 92, x(32), 68)])
            shape(pink, (x(15), 82), [(x(21), 99 + perk, x(28), 100 + perk), (x(31), 89, x(28), 76)])
        } }
        if kind == .ghost { // a sheet with a wavy hem
            let w = sin(t * 3) * 2
            shape(body, (24, 58), [(24, 94, 60, 94), (96, 94, 96, 58), (97, 36, 94, 18 + w), (87, 12, 80, 21 - w), (73, 28, 66, 19 + w), (60, 12, 54, 19 + w), (47, 28, 40, 21 - w), (33, 12, 26, 18 + w), (23, 36, 24, 58)])
        } else {
            oval(60, 54, 70, 66, body)
            oval(48, 22, 11, 9, dark); oval(72, 22, 11, 9, dark) // feet
        }
        oval(60, 38, 38, 26, light)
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
            if kind == .bat { shape(.white, (61.5, 49.6), [(62.5, 49.8, 65, 51), (63.5, 45, 63.5, 45)]) }
        }
        if kind == .cat { // whiskers
            ink.withAlphaComponent(0.55).setStroke()
            for side in [-1.0, 1.0] { for y in [0.0, 5] {
                let w = NSBezierPath()
                w.move(to: NSPoint(x: 60 + side * 25, y: 47 + y)); w.line(to: NSPoint(x: 60 + side * 41, y: 44 + y * 1.8))
                w.lineWidth = 1.6; w.stroke()
            } }
        }
        if mood == .thinking { // three dots
            for i in 0..<3 { oval(92 + Double(i) * 9, 100 + max(0, sin(t * 6 - Double(i))) * 5, 6, 6, gold) }
        }
        NSGraphicsContext.restoreGraphicsState()
    }
}

/// All moods side by side on a dark card, one row for each avatar.
func renderMoods(to path: String) {
    let size = 240.0, moods = Mood.allCases, avatars: [Avatar] = [.bat, .cat, .ghost]
    let image = NSImage(size: NSSize(width: size * Double(moods.count), height: size * Double(avatars.count)))
    image.lockFocus()
    NSColor(white: 0.11, alpha: 1).setFill()
    NSRect(origin: .zero, size: image.size).fill()
    for (row, avatar) in avatars.enumerated() { for (i, mood) in moods.enumerated() {
        let v = Bat(frame: NSRect(x: 0, y: 0, width: size, height: size))
        v.mood = mood
        v.avatar = avatar
        NSGraphicsContext.saveGraphicsState()
        let move = NSAffineTransform()
        move.translateX(by: size * Double(i), yBy: size * Double(avatars.count - 1 - row))
        move.concat()
        v.draw(v.bounds)
        NSGraphicsContext.restoreGraphicsState()
    } }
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
    let bat = Bat(frame: NSRect(x: 0, y: 0, width: 720, height: 720))
    bat.plain = true
    bat.draw(.zero)
    image.unlockFocus()
    if let tiff = image.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
        try? png.write(to: URL(fileURLWithPath: path))
    }
}
