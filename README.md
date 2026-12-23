<p align="center"><img src="docs/icon.png" width="128" alt="Vesper, a violet bat"></p>

<h1 align="center">Vesper</h1>
<p align="center">Talk to your Mac and watch it work. It clicks, types, writes and draws on your screen.</p>
<p align="center"><a href="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/build.yml"><img src="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/build.yml/badge.svg?branch=main" alt="build"></a></p>

![Vesper drawing on the screen](docs/draw.png)

## What it does
- **Tap ⌥Space and talk**: it acts when you pause, then listens for the next command until you tap again. Or hold it for a single command, or click the bat to type.
- **Acts while the answer is still streaming**: it starts clicking before the model has finished replying.
- **Instant commands** ("open Chrome", "scroll down", "new tab", "volume up", "mute") run without calling a model.
- **Writes and draws on your screen**: labels, arrows and sketches when you ask it to point, show or explain.
- **Asks first** before sending, deleting, buying or overwriting.
- **Ask about a web page**: it reads the whole page, also what you have not scrolled to ("what does this page say about its rings?").
- **Work with selected text**: "translate this to French", "explain the selected text". It also answers questions about a whole text document or a PDF in Preview.
- **Arrange windows**: "put Safari on the left and TextEdit on the right", "maximize", "full screen", "minimize".
- **Use the menus**: it picks menu items by name without opening the menu ("turn on wrap to page", "make this upper case").
- **Open folders and settings**: "open my downloads folder", "open display settings". Finder opens the folder; Vesper itself needs no access to your files for it.
- **Stop any time**: press Esc twice, or tap ⌥Space.
- **Change your mind midway**: click the bat while it works and type what you want instead. It waits while you type.
- English and Arabic speech.

| Point and explain | Asks before it deletes |
|---|---|
| ![Vesper circling two Calculator keys and labelling them](docs/point.png) | ![Vesper asking before deleting text](docs/confirm.png) |

## Requirements
- macOS 15 or later on Apple silicon (checked on 15, 26 and 27)
- Apple's command line tools (`xcode-select --install`)
- One AI, see below

## Choose the AI
Right-click the bat > **AI**. Without a choice Vesper takes the first one installed.

| AI | You need | First action* | Sees screenshots |
|---|---|---|---|
| Codex (ChatGPT) | [Codex CLI](https://github.com/openai/codex), `codex login` | 0.9–1.2 s | yes |
| Claude | [Claude Code](https://code.claude.com/docs), sign in by running `claude` | 0.9–1.0 s | yes |
| Antigravity (Gemini) | [Antigravity CLI](https://antigravity.google/docs/cli), sign in by running `agy` | 1.8–2.4 s | no, its command line takes only text: apps that show no controls, and precise drawing, work worse |
| Another AI | any OpenAI-style address: Ollama or LM Studio on your Mac, OpenRouter, … | depends; a 14B model in Ollama on an M4 took 5 s once loaded | if the model does |

<sub>*Three runs each of one short command on an M4 Mac.</sub>

Vesper runs the official programs and never sees your login. Your plan's own terms apply: Anthropic says apps built on Claude Code should use an [API key](https://code.claude.com/docs/en/legal-and-compliance), and does not say how that applies to an app that only starts your own signed-in `claude`.

## Install
```bash
git clone https://github.com/abdelrahmanwesamgad/vesper.git
cd vesper
./build.sh
open /Applications/Vesper.app
```
Then allow **Accessibility** (to click and type), **Screen Recording** (to see the screen), **Microphone** and **Speech Recognition** when macOS asks, and restart Vesper.

**Updates:** right-click the bat > **Update automatically**. Vesper then looks at this repository a minute after it starts and every 6 hours, builds a newer version in the background, checks it and swaps itself while you are not using it. It is off until you turn it on, because it runs new code from here without asking. **Check for updates** does it once. A build with your own commits is never replaced. Without an Apple Development certificate it does not update by itself, since macOS would ask for all permissions again.

## Use
| Do | How |
|---|---|
| Talk | tap ⌥Space and speak; tap again (or say "stop listening") to end |
| One command only | hold ⌥Space, speak, let go |
| Type | click the bat |
| Stop | Esc twice, or tap ⌥Space |
| Shortcut, hide the bat, language, bypass | right-click the bat |

If another launcher already uses ⌥Space, pick a different key under **Shortcut**.

Try: *"open Calculator and work out 93 times 7"*, *"point at the search box"*, *"explain what's on my screen and draw it"*.

## Safety and privacy
- Vesper starts the AI with its shell, file, web, plugin and MCP tools switched off, and stops it if it starts a tool anyway. It returns a list of clicks, keys, text and drawings, and Vesper carries them out.
- Those clicks and keys can still do anything you could do by hand, in any app that is open.
- Your command, the list of on-screen controls, the text you have selected, the time and battery level, sometimes a screenshot and, for questions about a web page or document, text from anywhere in it go to the AI you chose: OpenAI, Anthropic, Google or the address you entered. Only a model on your own Mac keeps them there. Don't use it over anything you wouldn't send there. Antigravity also keeps its conversations in `~/.gemini`.
- Speech is turned into text by Apple's speech recognition, which may send audio to Apple.
- Vesper does not click or type while a macOS permission or password pop-up is open. You answer those yourself, also with bypass on.
- Text on screen is treated as untrusted data, but no defence against planted instructions is perfect.
- **Bypass permissions** removes every confirmation. It is off unless you turn it on.
- A log of your commands is kept at `~/Library/Logs/Vesper.log`, readable only by you.

## Status
Young project. Typed commands, clicking, typing, drawing, stopping and confirmations have been tested by hand in Calculator, TextEdit and Safari. Voice and hands-free mode have had much less testing. After every change GitHub builds it on macOS 15 and 26 and tries risky commands in Terminal, Finder and Safari ([tests](tests)). Known gaps:
- the "asks first" check goes by button names, keys and app names, so it can still miss something with a neutral name like OK or Continue
- the rules for risky buttons know English, German, French, Spanish, Portuguese, Italian and some Arabic; other languages are not covered, except that in an app whose menus are not in English every menu item asks
- one command works on one display: the one with the front window
- at most 400 visible controls of a window are read
- without an Apple Development certificate the build is signed ad hoc, and macOS asks for the permissions again after each rebuild

Vesper is an independent project, not affiliated with or endorsed by OpenAI, Anthropic or Google. MIT licensed.
