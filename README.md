<p align="center"><img src="docs/icon.png" width="128" alt="Vesper app icon: a violet bat"></p>

<h1 align="center">Vesper</h1>
<p align="center">Talk to your Mac and watch it work. It clicks, types, writes and draws on your screen.</p>
<p align="center"><a href="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/build.yml"><img src="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/build.yml/badge.svg?branch=main" alt="build status"></a></p>

![A sun, a sailing boat and a hot-air balloon that Vesper drew and labelled on a Mac desktop](docs/draw.png)

You say or type what you want. Vesper looks at the screen, asks the AI you chose what to do, and shows with its own pointer where it works. Your mouse pointer mostly stays where it is; scrolling and some clicks move it.

**[Install](#install)** · [Use](#use) · [Choose the AI](#choose-the-ai) · [Safety and privacy](#safety-and-privacy) · [Known gaps](#status-and-known-gaps) · [License](#license)

## What it does
- **Works in your apps**: clicks, types, picks menu items, arranges windows, opens folders and settings.
- **Points and explains**: circles, arrows, labels and sketches on the screen, with lines that look hand-drawn.
- **Changes its drawings piece by piece**: "make the sun bigger", "move the text to an empty spot", "take away the rain". The rest stays.
- **Answers questions** about a whole web page, a text document, a PDF in Preview or the text you selected.
- **Asks first** before sending, deleting, buying or overwriting. [It can miss some cases](#status-and-known-gaps).
- **Keeps listening**: after one command it is ready for the next, until you say "bye bye".
- **Ignores talk that is not for it**: the AI is told to do nothing when it picks up other people's conversation.
- **Does simple things without an AI**: "open Chrome", "scroll down", "new tab", "volume up".

Vesper does not speak. Answers appear as text on the screen. It understands English and Arabic speech.

| Points and explains | Asks before it deletes |
|---|---|
| ![Vesper circling the percent and divide keys in Calculator, with a label for each and a short explanation](docs/point.png) | ![Vesper asking "Delete all text in the document" with Cancel and Allow buttons, in front of TextEdit](docs/confirm.png) |

## Install
You need macOS 15 or later on Apple silicon, Apple's command line tools (`xcode-select --install`) and [one AI](#choose-the-ai).

```bash
git clone https://github.com/abdelrahmanwesamgad/vesper.git
cd vesper
./build.sh
open /Applications/Vesper.app
```
Allow **Accessibility** (to click and type), **Screen Recording** (to see the screen), **Microphone** and **Speech Recognition** when macOS asks, then restart Vesper.

## Use
| Do | How |
|---|---|
| Talk | tap ⌥Space and speak |
| Call it by name | say "Hey Vesper", after turning on **Start when I say “Hey Vesper”** in Settings |
| Give one command only | hold ⌥Space, speak, let go |
| Type | click the avatar |
| End the talk | say "bye bye" or "see you later", or tap ⌥Space |
| Stop what it is doing | Esc twice, or "Vesper, stop" if starting by name is on |
| Change your mind midway | click the avatar while it works and type what you want instead |

Try: *"open Calculator and work out 93 times 7"*, *"point at the search box"*, *"put Safari on the left and TextEdit on the right"*, *"translate the selected text to French"*.

## Settings
**Right-click the avatar > Settings…**

![Five Vesper avatars: a violet bat, an orange cat, a blue ghost, a red bat and a gray cat](docs/avatars.png)

- **Looks**: bat, cat, ghost or your own picture, in two colors you choose. You can also hide the avatar.
- **Talking**: start by name, language, and another shortcut if ⌥Space is taken. If it misses its name, press **Teach it** and say "Hey Vesper", or any name you like, four times.
- **AI**: which one Vesper uses. "If it does not answer, ask another one" is off until you turn it on.
- **Safety and updates**: "Never ask before risky steps" and "Update automatically". Both are off until you turn them on.

<p align="center"><img src="docs/settings.png" width="420" alt="Vesper settings: avatar and colors, start by name, language, shortcut, AI, risky steps, automatic updates and version"></p>

**Automatic updates**: Vesper checks this repository a minute after it starts and every 6 hours, builds a newer version, checks it and swaps itself while you are not using it. This runs new code from here without asking you each time. It needs an Apple Development certificate, because without one macOS would ask for all permissions again. A build with your own commits is never replaced. To update once by hand, right-click the avatar > **Check for updates**.

## Choose the AI
**Right-click the avatar > Settings… > AI.** Without a choice, Vesper takes the first one installed, in this order: Codex, Claude, Antigravity.

| AI | You need | Average time* | Sees screenshots |
|---|---|---|---|
| Claude | [Claude Code](https://code.claude.com/docs), sign in by running `claude` | 2.5 s (Sonnet 5.6) | yes |
| Antigravity (Gemini) | [Antigravity CLI](https://antigravity.google/docs/cli), sign in by running `agy` | 3.6 s | no, so precise drawing and apps that show no controls work worse |
| Codex (ChatGPT) | [Codex CLI](https://github.com/openai/codex), `codex login` | 4.1 s | yes |
| Another AI | an OpenAI-style web address, for example Ollama or LM Studio on your own Mac | not measured | if the model does |

<sub>*The same short question, average of 3 runs on an M4 Mac on 23 December 2026, including starting the AI program. Longer tasks take longer.</sub>

Vesper runs the official programs and never sees your login. Your plan's own terms apply: Anthropic says apps built on Claude Code should use an [API key](https://code.claude.com/docs/en/legal-and-compliance), and does not say how that applies to an app that only starts your own signed-in `claude`.

## Safety and privacy
**What leaves your Mac**
- **To the AI you chose** (OpenAI, Anthropic, Google or the address you entered): your command (and any other talk it hears while it listens for commands, until you end the talk), the list of on-screen controls, selected text, the time and battery level, sometimes a screenshot, and text from anywhere in a page or document you ask about. Only a model on your own Mac keeps this there. If you turn on "If it does not answer, ask another one", the same data can also go to another installed AI (Claude, Codex or Antigravity). Don't use Vesper over anything you wouldn't send. Antigravity also keeps its conversations in `~/.gemini`.
- **To Apple, from the moment you start a talk until you end it**: Apple's speech recognition may send the audio, the names of your apps and names seen on your screen. Vesper passes those names along as hints so that they are recognized correctly.
- **While it waits for its name**: nothing. The microphone stays on, but the sound is turned into text on the Mac itself.

**What it can do**
- The AI's own tools (shell, files, web, plugins) are switched off, and Vesper stops the AI if it starts one anyway. The AI only returns a list of steps, and Vesper carries them out.
- Those clicks and keys can still do anything you could do by hand, in any open app.
- Vesper does not click or type while a macOS permission or password pop-up is open. You always answer those yourself.
- Text on the screen is treated as untrusted, but no defence against planted instructions is perfect.
- **Never ask before risky steps** removes every confirmation by Vesper.
- A log of your commands is kept at `~/Library/Logs/Vesper.log`, readable only by you.

## Status and known gaps
Young project, built with Claude, Codex and Antigravity. Tested by hand mainly in Calculator, TextEdit and Safari. Voice has had less testing than typing. After every change GitHub builds it on macOS 15 and 26 and tries risky commands in Terminal, Finder and Safari ([tests](tests)).

- **Risky steps can slip through.** The check goes by button names, keys and app names, so it can miss a neutral button such as OK or Continue.
- That check knows English, German, French, Spanish, Portuguese, Italian and some Arabic. Other languages are not covered, except that every menu item asks in an app whose menus are not in English.
- The name can be missed, above all "Vesper" without "Hey". Teaching it your voice should help, but this is new and little tested. Starting by name does not work with a Bluetooth microphone.
- Talk that is not for Vesper is ignored by the AI's judgement, so it can get that wrong.
- One command works on one display: the one with the front window.
- At most 400 visible controls of a window are read.
- Without an Apple Development certificate, macOS asks for the permissions again after each rebuild.

## License
Vesper is source-available: you may use, change and share it for free, but not sell it. The exact terms are the MIT License plus the Commons Clause, in [LICENSE](LICENSE). The first published versions, up to commit a7156f5, were under the plain MIT License and stay that way.

Vesper is an independent project, not affiliated with or endorsed by OpenAI, Anthropic or Google.
