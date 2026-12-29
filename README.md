<p align="center"><img src="docs/icon.png" width="128" alt="Vesper app icon: a violet bat"></p>

<h1 align="center">Vesper</h1>
<p align="center">Talk to your computer and watch it work. It clicks, types, writes and draws on your screen. For Mac, Windows and Linux.</p>
<p align="center"><a href="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/build.yml"><img src="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/build.yml/badge.svg?branch=main" alt="Mac build"></a> <a href="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/pc.yml"><img src="https://github.com/abdelrahmanwesamgad/vesper/actions/workflows/pc.yml/badge.svg?branch=main" alt="Windows and Linux tests"></a></p>

![A sun, a sailing boat and a hot-air balloon that Vesper drew and labelled on a Mac desktop](docs/draw.png)

You say or type what you want. Vesper looks at the screen, asks the AI you chose what to do, and shows with its own pointer where it works. Your mouse pointer mostly stays where it is; scrolling and some clicks move it.

**[Install](#install)** · [Use](#use) · [Agents](#let-your-ai-agents-use-vesper) · [Choose the AI](#choose-the-ai) · [Safety and privacy](#safety-and-privacy) · [Known gaps](#status-and-known-gaps) · [License](#license)

## What it does
- **Works in your apps**: clicks, types, picks menu items, arranges windows, opens folders and settings.
- **Points and explains**: circles, arrows, labels and sketches on the screen, with lines that look hand-drawn.
- **Changes its drawings piece by piece**: "make the sun bigger", "move the text to an empty spot", "take away the rain". The rest stays.
- **Answers questions** about a whole web page, a text document, a PDF in Preview or the text you selected.
- **Asks first** before sending, deleting, buying, overwriting, calling somebody or accepting a contract. Answer with a click, or say yes or no while you talk with it. [It can miss some cases](#status-and-known-gaps).
- **Keeps listening**: after one command it is ready for the next, until you say "bye bye".
- **Ignores talk that is not for it**: the AI is told to do nothing when it picks up other people's conversation.
- **Does simple things without an AI**: "open Chrome", "scroll down", "new tab", "volume up". It knows them in all twelve languages of its menus: "nouvel onglet", "Öffne die Notizen", "busca recetas en Google", "انسخ".

Vesper does not speak. Answers appear as text on the screen. Its menus, messages and questions are in English, Arabic, German, Spanish, French, Italian, Portuguese, Russian, Turkish, Dutch, Polish and Ukrainian. On the Mac you can speak every language of Apple's speech recognition; on Windows and Linux all of these except Turkish (menu **I speak**). Typed commands can be in any language your AI knows.

<p align="center"><img src="docs/languages.png" width="760" alt="The question before a risky step in twelve languages"></p>

| Points and explains | Asks before it deletes |
|---|---|
| ![Vesper circling the percent and divide keys in Calculator, with a label for each and a short explanation](docs/point.png) | ![Vesper asking "Delete all text in the document" with Cancel and Allow buttons, in front of TextEdit](docs/confirm.png) |

| On Windows 11 | On Ubuntu 26.04 |
|---|---|
| ![Vesper explaining a solar eclipse on a Windows desktop: sun, moon and earth drawn by hand, with labels and a short text](docs/windows.png) | ![Vesper explaining rain on an Ubuntu desktop: sun, cloud, falling drops and sea drawn by hand, with labels and a short text](docs/linux.png) |

## Install
### Windows and Linux
| Your computer | Download |
|---|---|
| Windows 10 or 11 | **[Vesper-Setup.exe](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/Vesper-Setup.exe)** |
| Ubuntu 22.04, Debian 12, Mint 21 or later | **[vesper_amd64.deb](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/vesper_amd64.deb)**, then `sudo apt install ./vesper_amd64.deb` |
| Other Linux on a 64-bit PC | **[vesper-linux-x64.tar.gz](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/vesper-linux-x64.tar.gz)**, unpack it and run `./install.sh` |

You also need [one AI](#choose-the-ai). If Windows says that it does not know this app, choose **More info**, then **Run anyway**. The first time Vesper listens it downloads its speech recognition, about 175 MB.

On Linux with Wayland, the usual session of Ubuntu, Fedora and KDE Plasma, the desktop asks once whether Vesper may use the keyboard and the mouse: turn on **Allow Remote Interaction**, then press **Share** (in Plasma: **Approve**). Tested on Ubuntu 24.04 and 26.04 with GNOME and on 26.04 with Plasma. For the shortcut press **Add** when it asks (in Plasma: **OK**); GNOME on Ubuntu 24.04 does not ask, so give the command `vesper listen` a shortcut in its keyboard settings. Under Wayland each press of the shortcut starts or ends a conversation, however long you hold it. On Ubuntu 22.04 and Debian 12 choose the **Xorg** session on the login screen instead.

### Mac
You need macOS 15 or later on Apple silicon, Apple's command line tools (`xcode-select --install`) and [one AI](#choose-the-ai).

```bash
git clone https://github.com/abdelrahmanwesamgad/vesper.git
cd vesper
./build.sh
open /Applications/Vesper.app
```
Allow **Accessibility** (to click and type), **Screen Recording** (to see the screen), **Microphone** and **Speech Recognition** when macOS asks, then restart Vesper.

## Use
On Windows and Linux the shortcut is **Ctrl+Alt+Space** instead of ⌥Space, and the settings are in the menu that a right-click on the avatar opens.

| Do | How |
|---|---|
| Talk | tap ⌥Space and speak |
| Call it by name | say "Hey Vesper", after turning on **Start when I say “Hey Vesper”** in the settings |
| Give one command only | hold ⌥Space, speak, let go |
| Type | click the avatar |
| End the talk | say "bye bye" or "see you later", or tap ⌥Space |
| Stop what it is doing | Esc twice, or "Vesper, stop" if starting by name is on |
| Change your mind midway | click the avatar while it works and type what you want instead |

Try: *"open Calculator and work out 93 times 7"*, *"point at the search box"*, *"put Safari on the left and TextEdit on the right"*, *"translate the selected text to French"*.

## Settings
**Right-click the avatar > Settings…** (on Windows and Linux: right-click the avatar)

![Five Vesper avatars: a violet bat, an orange cat, a blue ghost, a red bat and a gray cat](docs/avatars.png)

- **Looks**: bat, cat, ghost or your own picture, in two colors you choose. You can also hide the avatar.
- **Talking**: start by name, your language (for speech and for Vesper's own words), and another shortcut if ⌥Space is taken. If it misses its name, press **Teach it** and say "Hey Vesper", or any name you like, four times.
- **AI**: which one Vesper uses. "If it does not answer, ask another one" is off until you turn it on.
- **Safety and updates**: "Never ask before risky steps" and "Update automatically". Both are off until you turn them on.

<p align="center"><img src="docs/settings.png" width="420" alt="Vesper settings: avatar and colors, start by name, language, shortcut, AI, risky steps, automatic updates and version"></p>

**Automatic updates**: Vesper checks this repository a minute after it starts and every 6 hours, builds a newer version, checks it and swaps itself while you are not using it. This runs new code from here without asking you each time. It needs an Apple Development certificate, because without one macOS would ask for all permissions again. A build with your own commits is never replaced. To update once by hand, right-click the avatar > **Check for updates**. On Windows and Linux Vesper downloads the [newest release](https://github.com/abdelrahmanwesamgad/vesper/releases/latest) instead, compares its SHA-256 with the one GitHub gives and tries it before it swaps. If you installed the `.deb`, install the newer one yourself.

## Let your AI agents use Vesper
Claude Code, Codex and other programs on your computer can give Vesper a task or ask what is on the screen. It is off until you turn it on, and it listens on a local socket or pipe for your user only, never on the network.

1. In Vesper's Settings, turn on **Let other programs control Vesper**.
2. Claude Code: `claude mcp add --scope user vesper -- vesper mcp`
3. Codex: `codex mcp add vesper -- vesper mcp`
4. Antigravity: `agy mcp add vesper vesper mcp`. Any other MCP program: command `vesper`, argument `mcp`, over stdio.
5. `vesper` not found? Write the whole path: `/Applications/Vesper.app/Contents/MacOS/Vesper` (Mac), `%LOCALAPPDATA%\Programs\Vesper\Vesper.exe` (Windows), `~/.local/bin/vesper` (Linux without the `.deb`).

On Windows the installer adds the `vesper` command; open a new terminal after it, and if you installed before 0.4.25, run the installer once more. A program that gives up on a tool before the task ends stops the task, so give it enough time (Codex: `tool_timeout_sec` in `~/.codex/config.toml`).

| Command | What it does |
|---|---|
| `vesper do "open TextEdit and write hello"` | runs one task; `--limit 120` seconds, `--as NAME` for the caller's name |
| `vesper screen` | the text of the window in front |
| `vesper status` | idle, working or waiting for your answer, and how the last task ended |
| `vesper stop` | ends the task of an agent, never your own |
| `vesper help` | the commands and exit codes |

`--json` gives the whole answer. Answers that are not a success also say what the program should do next: wait, ask `status`, or leave it and tell you.

**To stop an agent:** press **Stop** next to its name, click the avatar or press Esc twice. To shut agents out, turn the setting off. Only one task runs at a time.

**An agent is asked about more than you are**, also with "Never ask before risky steps" on:

| Where | For an agent's task |
|---|---|
| TextEdit, Notepad, gedit, GNOME Text Editor, mousepad, KWrite, Calculator, Notes, Calendar, Maps, Weather, Clock, the system's viewers | no question for ordinary steps |
| Web pages on public addresses, in a known browser | links with harmless words, clicks into text fields and Return in a search field go through; every other press asks; the first typing on a site asks once in each task |
| Any other app | one question the first time in each task; Return in a text area asks |
| Terminals, launchers, script tools, system settings, code editors, database tools, AI apps and AI browsers, remote desktops, crypto wallets, disk writers, local servers and containers, opening something in a file manager, any Open, Save or Print dialog, and pages on this computer or a private network | a question at every step |

These ask too, in every app:

- risky steps, and shortcuts that switch, search or launch;
- opening, saving and printing, downloads, developer tools, buttons that open another program;
- pasting what the task did not copy itself;
- deleting, cutting, undoing, redoing or replacing text the task did not type;
- closing a tab or window by key or menu, unless the task opened it;
- typing while a menu is open. On Linux with Wayland nothing tells for sure that none is: there the first typing in a window that the task did not open asks too, and that yes ends when another window comes to the front or after five minutes without a step;
- a link, clicked in any app, to this computer or a private network.

Nothing is typed into a password field. Each question names the app, and in a browser the site. Drawings are hidden while a question is open. After you stop an agent, agents are refused for 5 minutes; after a No, for 1 minute, or 10 after a second No within 10 minutes. A caller that hangs up on its question, or says `stop` to it, counts as a No. Turning the setting off and on lifts the pause. `agents.log` beside Vesper's log keeps who asked, how long the task was and its first three words.

**What this cannot protect against:**

- A public address can lead to this computer or a private network, or change after Vesper looked it up. The steps on such a page ask, but it is loaded.
- A program that can write to `/Applications` can pose as a browser.
- A program that may click for you (on a Mac: one with Accessibility) can press **Allow** itself. One that runs as you can change Vesper's settings file, the switch included.
- On a Mac, a click on a window's own close button does not ask.
- What an agent sees can leave your computer, for example inside a web address it opens.
- The questions [can miss some cases](#status-and-known-gaps).

Turn the switch on only if you would let that agent see your screen.

## Choose the AI
**Right-click the avatar > Settings… > AI.** Without a choice, Vesper takes the first one installed, in this order: Codex, Claude, Antigravity.

| AI | You need | Average time* | Sees screenshots |
|---|---|---|---|
| Claude | [Claude Code](https://code.claude.com/docs), sign in by running `claude` | 2.5 s (Sonnet 5.6) | yes |
| Antigravity (Gemini) | [Antigravity CLI](https://antigravity.google/docs/cli), sign in by running `agy` | 3.6 s | no, so precise drawing and apps that show no controls work worse |
| Codex (ChatGPT) | [Codex CLI](https://github.com/openai/codex), `codex login` | 4.1 s | yes |
| Another AI | an OpenAI-style web address, for example Ollama or LM Studio on your own computer | not measured | if the model does |

<sub>*The same short question, average of 3 runs on an M4 Mac on 23 December 2026, including starting the AI program. Longer tasks take longer.</sub>

Vesper runs the official programs and never sees your login. Your plan's own terms apply: Anthropic says apps built on Claude Code should use an [API key](https://code.claude.com/docs/en/legal-and-compliance), and does not say how that applies to an app that only starts your own signed-in `claude`.

## Safety and privacy
**What leaves your computer**
- **To the AI you chose** (OpenAI, Anthropic, Google or the address you entered): your command (and any other talk it hears while it listens for commands, until you end the talk), the list of on-screen controls, selected text, the time and battery level, sometimes a screenshot, and text from anywhere in a page or document you ask about. Only a model on your own computer keeps this there. If you turn on "If it does not answer, ask another one", the same data can also go to another installed AI (Claude, Codex or Antigravity). Don't use Vesper over anything you wouldn't send. Antigravity also keeps its conversations in `~/.gemini`.
- **To Apple, on a Mac, from the moment you start a talk until you end it**: Apple's speech recognition may send the audio, the names of your apps and names seen on your screen. Vesper passes those names along as hints so that they are recognized correctly.
- **Speech on Windows and Linux**: nothing. The recognition runs on your computer.
- **While it waits for its name**: nothing. The microphone stays on, but the sound is turned into text on the computer itself.
- **On Windows and Linux**, in every language but English, the last second of your sentence stays in memory until the next one: it helps to understand very short commands. It is never written to the disk or sent.

**What it can do**
- The AI's own tools (shell, files, web, plugins) are switched off, and Vesper stops the AI if it starts one anyway. The AI only returns a list of steps, and Vesper carries them out.
- Those clicks and keys can still do anything you could do by hand, in any open app.
- Vesper does not click or type while a permission or password pop-up of the system is open. You always answer those yourself.
- In password managers, and on the browser pages that keep your passwords, it asks before every step.
- It never types into a password field, and it does not press a button by typing into it.
- Text on the screen is treated as untrusted, but no defence against planted instructions is perfect.
- **Never ask before risky steps** removes every confirmation by Vesper.
- A log of your commands is kept on your computer, readable only by you: `~/Library/Logs/Vesper.log`, `%LOCALAPPDATA%\Vesper\vesper.log` on Windows, `~/.local/share/vesper/vesper.log` on Linux.

## Status and known gaps
Young project, built with Claude, Codex and Antigravity. Tested by hand mainly in Calculator, TextEdit and Safari. Voice has had less testing than typing. After every change GitHub builds it on macOS 15 and 26 and tries risky commands in Terminal, Finder and Safari ([tests](tests)).

The Windows and Linux version is new. After every change GitHub runs it on Windows 11, Windows Server 2022 (the desktop of Windows 10) and 2025, and on Ubuntu 22.04, 24.04 and 26.04 with GNOME, KDE Plasma, Cinnamon, MATE and Xfce: it opens apps, types, reads, clicks, moves windows, draws, asks, hears recorded speech, installs and updates ([tests](pc/tests)). It has seen few real desks and microphones so far: [tell us](https://github.com/abdelrahmanwesamgad/vesper/issues) what does not work on yours.

- **Risky steps can slip through.** The check goes by button names, keys and app names, so it can miss a neutral button such as OK or Continue.
- That check knows English, German, French, Spanish, Portuguese, Italian, Russian, Turkish, Arabic, Dutch, Polish and Ukrainian, English best. Other languages are not covered, except that every menu item asks in an app whose menus are not in English.
- On Windows and Linux it does not understand spoken Turkish yet. Arabic needs one more download (about 140 MB), and so do the nine other languages together (about 670 MB, and about 1 GB of memory). All of them write names of apps by their sound, which the AI mostly understands, and write your words when you stop talking, not while you talk. Short commands in Ukrainian are often misheard; whole sentences are not. In a noisy room about one command in four is misheard.
- On Linux, Chrome, Edge, VS Code, Slack and other apps built on Chromium hide their buttons and texts unless Vesper opens them (also from Snap and Flatpak). If such an app is already open, quit it completely and say "open Slack". VS Code then switches to its screen reader mode; its setting `editor.accessibilitySupport`: `off` stops that.
- In those nine languages a lone short answer such as "oui" or "tak" is often missed on Windows and Linux. Vesper then goes on waiting: click the button.
- The name can be missed, above all "Vesper" without "Hey", and on Windows and Linux with a strong accent (about one call in four with foreign computer voices): the shortcut always works. Teaching it your voice should help, but this is new and little tested. On the Mac, starting by name does not work with a Bluetooth microphone.
- Talk that is not for Vesper is ignored by the AI's judgement, so it can get that wrong.
- On Windows 10, screen recordings and shared screens always show Vesper's drawings, also with "Show drawings in recordings" off.
- One command works on one display: the one with the front window.
- At most 400 visible controls of a window are read.
- Without an Apple Development certificate, macOS asks for the permissions again after each rebuild.

## Build it yourself
The Mac version is the Swift files here and `./build.sh`. The Windows and Linux version is one Rust program in [`pc`](pc): `cd pc && cargo build --release` (on Ubuntu first `sudo apt install libasound2-dev pkg-config`), and `cargo test`.

## License
Vesper is source-available: you may use, change and share it for free, but not sell it. The exact terms are the MIT License plus the Commons Clause, in [LICENSE](LICENSE). The first published versions, up to commit a7156f5, were under the plain MIT License and stay that way.

Vesper is an independent project, not affiliated with or endorsed by OpenAI, Anthropic or Google.

## Author

Abdelrahman Wesam Gad, also known as Abdelrahman Gad or Abdelrahman Wesam, builds robots and software and does security research. He is the founder of Leonis. More: [abdelrahmangad.com/about](https://abdelrahmangad.com/about). AI agents, mainly Claude Code, write most of the code.
