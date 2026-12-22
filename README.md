<p align="center"><img src="docs/icon.png" width="128" alt="Vesper, a violet bat"></p>

<h1 align="center">Vesper</h1>
<p align="center">Talk to your Mac and watch it work. It clicks, types, writes and draws on your screen.</p>

![Vesper drawing on the screen](docs/draw.png)

## What it does
- **Hold ⌥Space and speak**, or tap it to type. Or turn on a hands-free session.
- **Acts while the answer is still streaming**: it starts clicking before the model has finished replying.
- **Instant commands** ("open Safari", "scroll down", "new tab") run without calling a model.
- **Writes and draws on your screen**: labels, arrows and sketches when you ask it to point, show or explain.
- **Asks first** before sending, deleting, buying or overwriting.
- **Stop any time**: press Esc twice, or tap ⌥Space.
- English and Arabic speech.

| Point and explain | Asks before it deletes |
|---|---|
| ![Vesper circling two Calculator keys and labelling them](docs/point.png) | ![Vesper asking before deleting text](docs/confirm.png) |

## Requirements
- A recent macOS (built and tested on macOS 27, Apple silicon)
- Apple's command line tools (`xcode-select --install`)
- The [Codex CLI](https://github.com/openai/codex), signed in with your ChatGPT subscription (`codex login`)

## Install
```bash
git clone https://github.com/abdelrahmanwesamgad/vesper.git
cd vesper
./build.sh
open /Applications/Vesper.app
```
Then allow **Accessibility** (to click and type), **Screen Recording** (to see the screen), **Microphone** and **Speech Recognition** when macOS asks, and restart Vesper.

## Use
| Do | How |
|---|---|
| Talk | hold ⌥Space, speak, let go |
| Type | tap ⌥Space or click the bat |
| Stop | Esc twice, or tap ⌥Space |
| Hands-free, shortcut, hide the bat, language, bypass | right-click the bat |

If another launcher already uses ⌥Space, pick a different key under **Shortcut**.

Try: *"open Calculator and work out 93 times 7"*, *"point at the search box"*, *"explain what's on my screen and draw it"*.

## Safety and privacy
- Vesper starts Codex with its shell, file, web, plugin and MCP tools switched off, and kills it if it starts a tool anyway. It returns a list of clicks, keys, text and drawings, and Vesper carries them out.
- Those clicks and keys can still do anything you could do by hand, in any app that is open.
- Your command, the list of on-screen controls and sometimes a screenshot go to OpenAI through your Codex account. Don't use it over anything you wouldn't send there.
- Speech is turned into text by Apple's speech recognition, which may send audio to Apple.
- Vesper does not click or type while a macOS permission or password pop-up is open. You answer those yourself, also with bypass on.
- Text on screen is treated as untrusted data, but no defence against planted instructions is perfect.
- **Bypass permissions** removes every confirmation. It is off unless you turn it on.
- A log of your commands is kept at `~/Library/Logs/Vesper.log`, readable only by you.

## Status
Young project. Typed commands, clicking, typing, drawing, stopping and confirmations have been tested by hand in Calculator, TextEdit and Safari. Voice and hands-free mode have had much less testing. Known gaps:
- the "asks first" check can miss some cases in this version: Return in a terminal, delete keys on selected files or mails, and buttons whose name the model describes wrongly. A fix is being tested. Until then, do not use Vesper for payments, messages or deleting
- one command works on one display: the one with the front window
- at most 400 visible controls of a window are read
- without an Apple Development certificate the build is signed ad hoc, and macOS asks for the permissions again after each rebuild

Vesper is an independent project, not affiliated with or endorsed by OpenAI. MIT licensed.
