// The settings page.
import SwiftUI
import Speech
import UniformTypeIdentifiers

enum SettingsWindow {
    private(set) static var window: NSWindow?
    private static var front: NSRunningApplication?
    /// Without an Edit menu, cmd+V does nothing in a text field.
    static func addEditMenu() {
        if NSApp.mainMenu == nil {
            let bar = NSMenu(), edit = NSMenu(title: "Edit"), file = NSMenu(title: "File")
            for (title, action, key) in [("Undo", "undo:", "z"), ("Cut", "cut:", "x"), ("Copy", "copy:", "c"), ("Paste", "paste:", "v"), ("Select All", "selectAll:", "a")] {
                edit.addItem(withTitle: title, action: Selector((action)), keyEquivalent: key)
            }
            file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
            for menu in [NSMenu(), file, edit] { bar.addItem(withTitle: "", action: nil, keyEquivalent: "").submenu = menu }
            NSApp.mainMenu = bar
        }
    }
    /// The page as a picture, for the README and to look at every language; nothing appears on the screen.
    static func picture(to file: String) {
        _ = NSApplication.shared
        let view = NSHostingView(rootView: SettingsPage(app: nil).frame(height: 900)), w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 480, height: 900), styleMask: [.titled], backing: .buffered, defer: false)
        w.contentView = view
        RunLoop.main.run(until: Date().addingTimeInterval(1))
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: file))
    }
    static func show(_ app: App) {
        if !NSApp.isActive { front = NSWorkspace.shared.frontmostApplication }
        if window == nil {
            let w = NSWindow(contentViewController: NSHostingController(rootView: SettingsPage(app: app)))
            w.title = "Vesper Settings"
            w.styleMask = [.titled, .closable, .miniaturizable, .resizable]
            w.isReleasedWhenClosed = false
            w.center()
            window = w
            NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: w, queue: .main) { _ in
                app.stopTeaching()
                if NSApp.isActive { front?.activate() } // the next command is for the app from before
            }
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }
}

/// One avatar in one mood, as a picture.
func avatarPicture(_ avatar: Avatar, _ size: Double, mood: Mood = .idle) -> NSImage {
    if avatar == .picture, Look.picture == nil, let add = NSImage(systemSymbolName: "photo.badge.plus", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size * 0.4, weight: .light)) {
        return NSImage(size: NSSize(width: size, height: size), flipped: false) { r in
            add.draw(in: NSRect(x: r.midX - add.size.width / 2, y: r.midY - add.size.height / 2, width: add.size.width, height: add.size.height))
            return true
        }
    }
    return NSImage(size: NSSize(width: size, height: size), flipped: false) { r in
        let v = Bat(frame: r)
        v.avatar = avatar
        v.mood = mood
        v.draw(r)
        return true
    }
}

struct SettingsPage: View {
    let app: App?
    @AppStorage("avatar") private var avatar = Avatar.bat.rawValue
    @AppStorage("color") private var color = Look.usual.main
    @AppStorage("color2") private var color2 = Look.usual.second
    @AppStorage("locale") private var locale = Texts.locale
    @AppStorage("shortcut") private var shortcut = 0
    @AppStorage("byName") private var byName = false
    @AppStorage("hideBat") private var hidden = false
    @AppStorage("bypass") private var bypass = false
    @AppStorage("agents") private var agents = false
    @AppStorage("autoUpdate") private var autoUpdate = false
    @AppStorage("standIn") private var standIn = false
    @AppStorage("aiAddress") private var address = WebAI.home
    @AppStorage("aiModel") private var model = ""
    @State private var ai = AI.chosen
    @State private var key = ""
    @State private var lessonText: String?
    @State private var learned = learnedNames
    @State private var picture = 0 // counts up when another file is chosen

    private func hex(_ value: Binding<Int>) -> Binding<Color> {
        Binding(get: { Color(nsColor: Look.color(value.wrappedValue)) }, set: { value.wrappedValue = Look.hex(NSColor($0)) })
    }
    var body: some View {
        Form {
            Section(tr("Looks")) {
                HStack(spacing: 10) {
                    ForEach(Avatar.allCases, id: \.rawValue) { a in
                        Button { if a != .picture || Look.picture != nil { avatar = a.rawValue } else { choose() } } label: {
                            VStack(spacing: 2) {
                                Image(nsImage: avatarPicture(a, 62)).id("\(color)-\(color2)-\(picture)")
                                Text(a.title).font(.caption)
                            }
                            .frame(maxWidth: .infinity).padding(.vertical, 6)
                            .background(RoundedRectangle(cornerRadius: 10).fill(avatar == a.rawValue ? Color(nsColor: Look.color(color)).opacity(0.25) : .clear))
                            .contentShape(Rectangle())
                        }.buttonStyle(.plain).accessibilityLabel(tr("Avatar: \(a.title)")).accessibilityAddTraits(avatar == a.rawValue ? .isSelected : [])
                    }
                }
                if avatar == Avatar.picture.rawValue { Button(tr("Choose another picture…")) { choose() } }
                ColorPicker(tr("Main color (avatar and pointer)"), selection: hex($color), supportsOpacity: false)
                ColorPicker(tr("Second color"), selection: hex($color2), supportsOpacity: false)
                if color != Look.usual.main || color2 != Look.usual.second { Button(tr("Original colors")) { color = Look.usual.main; color2 = Look.usual.second } }
                Toggle(tr("Show the avatar"), isOn: Binding(get: { !hidden }, set: { if $0 == hidden { app?.toggleBat() } }))
            }
            Section(tr("Talking")) {
                Toggle(tr("Start when I say “Hey Vesper”"), isOn: $byName).onChange(of: byName) { if !byName { app?.stopDozing() } }
                if byName {
                    LabeledContent {
                        Button(tr(lessonText == nil ? "Teach it" : "Stop")) {
                            if lessonText != nil { app?.stopTeaching(); lessonText = nil } else { app?.teach { lessonText = $0; learned = learnedNames } }
                        }
                        if !learned.isEmpty, lessonText == nil { Button(tr("Forget")) { UserDefaults.standard.removeObject(forKey: "learnedNames"); learned = [] } }
                    } label: {
                        Text(tr("Teach it your voice"))
                        Text(lessonText ?? (learned.isEmpty ? tr("Say “Hey Vesper”, or any name you like, four times.") : tr("It knows: " + learned.map { "“\($0)”" }.joined(separator: ", "))))
                    }
                }
                if byName { Text(tr("The microphone stays on. What it hears stays on this Mac until you say the name. Not with a Bluetooth microphone.")).font(.caption).foregroundStyle(.secondary) }
                Picker(tr("I speak"), selection: $locale) {
                    ForEach(Texts.languages, id: \.1) { Text(Texts.name($0.0)).tag($0.1) }
                    Divider()
                    ForEach(Texts.others, id: \.self) { Text(Texts.name($0)).tag($0) }
                }
                    .onChange(of: locale) { app?.stopDozing(); app?.nameMenu() } // it opens again in that language
                if byName, SFSpeechRecognizer(locale: Locale(identifier: locale))?.supportsOnDeviceRecognition != true {
                    Text(tr("This Mac can hear the name in this language only after you add the language under System Settings, Keyboard, Dictation.")).font(.caption).foregroundStyle(.orange)
                }
                Picker(tr("Shortcut"), selection: $shortcut) { ForEach(App.shortcuts.indices, id: \.self) { Text(App.shortcuts[$0].0).tag($0) } }
                    .onChange(of: shortcut) { app?.registerHotkey() }
            }
            Section(tr("AI")) {
                Picker(tr("Thinks with"), selection: $ai) { ForEach(AI.allCases, id: \.self) { a in Text(a.installed ? a.title : tr(a.title + " – not installed")).tag(a) } }
                    .onChange(of: ai) { old, _ in UserDefaults.standard.set(ai.rawValue, forKey: "ai"); app?.switchAI(from: old) }
                if ai == .web {
                    TextField(tr("Address"), text: $address, prompt: Text(WebAI.home))
                    TextField(tr("Model"), text: $model, prompt: Text(tr("the name of the model")))
                    SecureField(tr("Key"), text: $key, prompt: Text(tr("none needed on this Mac"))).onChange(of: key) { WebAI.key = key.trimmingCharacters(in: .whitespacesAndNewlines) }
                    Text(tr("Any AI with an OpenAI-style address, for example Ollama, LM Studio or OpenRouter. The key is kept in the Keychain.")).font(.caption).foregroundStyle(.secondary)
                } else {
                    Toggle(tr("If it does not answer, ask another one"), isOn: $standIn)
                    if standIn { Text(tr("Your request and what is on the screen then go to that company.")).font(.caption).foregroundStyle(.secondary) }
                }
                if !ai.installed { Text(tr("Its command line program is not installed. The README says where to get it.")).font(.caption).foregroundStyle(.orange) }
            }
            Section(tr("Safety and updates")) {
                Toggle(tr("Never ask before risky steps"), isOn: $bypass).onChange(of: bypass) { log("bypass permissions \(bypass ? "ON" : "off")") }
                if bypass { Text(tr("Vesper now deletes, sends and pays without asking when it thinks you want that.")).font(.caption).foregroundStyle(.orange) }
                Toggle(tr("Let other programs control Vesper"), isOn: $agents).onChange(of: agents) { app?.serveAgents(agents) }
                if agents { Text(tr("Programs like Claude Code can then give Vesper tasks and read the screen. Their risky steps always ask you.")).font(.caption).foregroundStyle(.secondary) }
                Toggle(tr("Update automatically"), isOn: $autoUpdate).onChange(of: autoUpdate) { app?.autoUpdate() }
                LabeledContent(tr("Version"), value: builtFrom.isEmpty ? tr("own build") : String(builtFrom.prefix(7)))
            }
        }
        .formStyle(.grouped)
        .environment(\.layoutDirection, Texts.language == "ar" ? .rightToLeft : .leftToRight)
        .frame(width: 480).frame(minHeight: 420, idealHeight: 640, maxHeight: .infinity)
        .onAppear { ai = AI.chosen; key = WebAI.key }
    }
    private func choose() {
        let open = NSOpenPanel()
        open.allowedContentTypes = [.image]
        guard open.runModal() == .OK, let url = open.url, let image = NSImage(contentsOf: url) else { return }
        if Look.keep(image) { avatar = Avatar.picture.rawValue; picture += 1 }
    }
}
