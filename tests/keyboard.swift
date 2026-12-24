// keyboard <name>: changes to this keyboard layout, "French", and prints the one before
import Carbon
func id(_ s: TISInputSource) -> String { Unmanaged<CFString>.fromOpaque(TISGetInputSourceProperty(s, kTISPropertyInputSourceID)).takeUnretainedValue() as String }
let before = id(TISCopyCurrentKeyboardLayoutInputSource().takeRetainedValue()), want = "com.apple.keylayout." + CommandLine.arguments[1]
let source = (TISCreateInputSourceList(nil, true).takeRetainedValue() as! [TISInputSource]).first { id($0) == want }!
guard TISEnableInputSource(source) == noErr, TISSelectInputSource(source) == noErr else { print("cannot change to \(want)"); exit(1) }
RunLoop.current.run(until: Date().addingTimeInterval(1))
print(before.replacingOccurrences(of: "com.apple.keylayout.", with: ""))
