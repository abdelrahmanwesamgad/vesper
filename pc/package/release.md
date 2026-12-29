| Your computer | Download |
|---|---|
| Windows 10 or 11 | [Vesper-Setup.exe](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/Vesper-Setup.exe) |
| Ubuntu, Debian, Mint | [vesper_amd64.deb](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/vesper_amd64.deb) |
| Other Linux | [vesper-linux-x64.tar.gz](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/vesper-linux-x64.tar.gz), unpack it and run `./install.sh` |

**New in 0.4.27**
- The files carry a signed record of where they were built. Check one with `gh attestation verify Vesper-Setup.exe -R abdelrahmanwesamgad/vesper`. The program itself is the same as 0.4.26.

**New in 0.4.26**
- Windows and Linux: Vesper says that an app is open only when its window is still in front a moment later. Before, a window that closed again at once could count as open.

**New in 0.4.25**: your AI agents can use Vesper
- AI agents and other programs on your computer can give Vesper a task or ask what is on the screen: `vesper do`, `vesper screen`, `vesper status`, `vesper stop`, or over MCP with `vesper mcp`.
- It is off until you switch it on. Only your own user can reach it.
- Vesper asks you about more of an agent's steps than of your own, also with "Never ask before risky steps" on. Nothing is typed into a password field.
- Stop or a click on the avatar ends the agent's task.
- On Linux with Wayland no program can tell for sure that no menu is open. So there Vesper asks you before an agent types in a window that the task did not open itself. Your yes ends with the task, when another window comes to the front, or after five minutes without a step.
- It does not protect against everything: read [what it cannot do](https://github.com/abdelrahmanwesamgad/vesper#let-your-ai-agents-use-vesper) first.

**Fixed on Windows**: with the Start menu open, Vesper's text field could close right after it opened, and the rest of what you typed went to the window behind it.

**Fixed on Linux**: on some desktops, with only one window open, Vesper could say that an app was open before its window was there.

**Switch it on**: right-click the avatar (on a Mac: then **Settings…**) and turn on **Let other programs control Vesper**. Setup for your agent is in the [README](https://github.com/abdelrahmanwesamgad/vesper#let-your-ai-agents-use-vesper).

**Already have Vesper on Windows?** Run [Vesper-Setup.exe](https://github.com/abdelrahmanwesamgad/vesper/releases/latest/download/Vesper-Setup.exe) once more to get the `vesper` command, then open a new terminal. The update inside Vesper replaces only the program.

**On Linux**: works with Wayland in GNOME (tested on Ubuntu 24.04 and 26.04) and in KDE Plasma (26.04). Other desktops with Wayland were not tested, so take an Xorg session if yours has one; do that on Ubuntu 22.04 and Debian 12 too. With Xorg it is tested in GNOME, KDE Plasma, Cinnamon, MATE and Xfce.

Vesper is free and its code is public; nobody may sell it ([license](https://github.com/abdelrahmanwesamgad/vesper/blob/main/LICENSE)).

**New in 0.4.24**
- Linux with Wayland, the usual session of Ubuntu and Fedora: Vesper now also knows there when VS Code, Slack or another such app was already open and hides its window, and says what to do.

**New in 0.4.23**
- Linux: when Slack or another Flatpak app was already open and hides its window, Vesper knows why and says what to do: quit it completely once (many such apps stay in the tray when you close their window) and let Vesper open it.

**New in 0.4.22**
- Linux: VS Code, Slack and other apps made with Electron, also from Snap and Flatpak, show their windows to Vesper when Vesper opens them. They hide them otherwise: close such an app once and let Vesper open it.
  VS Code then takes Vesper for a screen reader and adapts its editor. If you do not want that, set `editor.accessibilitySupport` to `off` in VS Code: its buttons stay readable.
- Windows in other languages: Vesper knows the names of the common harmless settings pages in Arabic, German, Spanish, French, Italian, Dutch, Polish, Portuguese, Russian, Turkish and Ukrainian, and asks less often there.

**New in 0.4.21**
- Linux: Chrome, Edge, Chromium, Brave, Vivaldi and Opera show their pages to Vesper when Vesper opens them ("open Chrome", or a link when it is your default browser). They hide them otherwise: close such a browser once and let Vesper open it.
- Browsers: on the pages with your saved passwords and cards, on the browser's own privacy pages, and on the websites of password managers, Vesper asks before every step. A browser that hides its address from Vesper is judged by the title of its window.

**New in 0.4.20**
- In apps that keep passwords (1Password, Bitwarden, KeePass, Apple's Passwords ...) Vesper asks before every step: a click on "Copy" copies a password there.

**New in 0.4.19**
- Windows in other languages: Windows Security ("Windows-Sicherheit" and so on) is known as settings, so Vesper asks before every step there, and the Run box is known by its field instead of its title.

**New in 0.4.18**
- Windows: the old Control Panel (user accounts, passwords, firewall ...) and its small windows are known as settings, in every language of Windows: Vesper asks before every step there. Before, it took them for the File Explorer.

**New in 0.4.17**
- Linux: the settings of Budgie, and the windows of MATE and LXQt for users, passwords, startup, screen lock and default apps, are known as settings: Vesper asks before every step there.

**New in 0.4.16**
- Linux Mint and Xfce: Vesper asks before every step in Cinnamon's settings (privacy, users) and in Xfce's session, default apps, screen lock and settings editor windows. Before, it did not know them as settings.
- Linux: Vesper no longer asks before every step on harmless pages of GNOME's settings (displays, sound, keyboard ...) when the desktop is in Arabic, Dutch, French, German, Italian, Polish, Portuguese, Russian, Spanish, Turkish or Ukrainian. On Ubuntu 22.04 it still asks on every page.
- Linux: the same for KDE's settings, in every language of KDE. In English the pages for the display, energy, fonts, icons and themes no longer ask either.

**New in 0.4.15**
- Linux: Vesper asks before every step on the sensitive pages of GNOME's settings (users, privacy, online accounts). Before, it could not tell which page was open and did not ask. On Ubuntu 22.04 it asks on every page.
- Vesper no longer asks before every step on harmless pages of the system settings (display, sound, keyboard ...) when Windows is in Arabic, Dutch, French, German, Italian, Polish, Portuguese, Russian, Spanish, Turkish or Ukrainian. On the Mac this works in every language of macOS.

**New in 0.4.14**
- A lone short yes or no is understood more often in Dutch, French, German, Italian, Polish, Russian and Ukrainian.
- Windows 10: Vesper knows which page of the settings is open there too, so it no longer asks before every step on harmless pages such as "Display".

**New in 0.4.13**
- Answers of two parts count: "yes, do it", "ja, doe maar", "sì, fallo", "да, давай", "no, stop". Before, only one of them alone did.
- Windows and Linux: "yes, but wait" is no yes any more. A spoken yes counts when you stop after it, half a second at most.
- Vesper asks before Return sends a message in more chat programs: Line, WeChat, Beeper, Threema, Phone Link, GNOME Chats, Fractal and others.

**Also new in 0.4.13**, for computers that are not in English
- Vesper asks before it runs a command in a terminal whose name is translated, like "Терминал" or "Terminale", and in the Windows box "Run", and before steps in the system settings ("Einstellungen", "Réglages"). Before, it knew these programs only by their English names. On the Mac it also asks before Return sends in Messages, whatever that app is called in your language.

**Also new in 0.4.13**, for everybody on Windows
- Vesper asks before every step on the pages "Privacy & security", "Accounts", "Windows Update" and "Recovery" of the settings. Before, it could not tell which page was open. Where the page cannot be read, it asks too.

**New in 0.4.12**
- Vesper also asks before menu commands like "Teilen", "Importer…", "Installa" or "Закрыть все" when your programs are in Arabic, Dutch, French, German, Italian, Polish, Portuguese, Russian, Spanish, Turkish or Ukrainian. Before, it knew many of these only in English. If your computer is in another language, it asks before every menu command.

**New in 0.4.11**
- Four more spellings that speech recognition gives for Dutch, Polish and Ukrainian commands, and a pause in the middle of a command ("search - on Google …") no longer hides it.
- More ways to say no to a question, in all twelve languages: "no thanks", "nope", "rather not", "don't do it".
- The question before risky buttons, checked with 140,000 labels of real apps in twelve languages: Turkish buttons in capitals ("SATIN AL", buy) and "Unsubscribe" in several languages ask now, and harmless ones like the German "Widerrufen" (undo) no longer do.
- The same check with 74,000 labels of Chrome: the polite Turkish forms ("silin", delete; "onaylayın", confirm), more Russian, Dutch and Arabic words for delete, confirm, send and reset, and "block" in Polish, Russian and Ukrainian ask now too.

**New in 0.4.10**
- Vesper asks before many more buttons, in all twelve languages: "Call", "Accept", "Sign", "Start free trial", "Upgrade", "Invite", "Block", "Leave group", "Close account", "Book now", and order buttons in French, Spanish, Italian, Turkish and Arabic that it did not know.
- Dutch, Polish and Ukrainian: better texts, more ways to say the short commands, and more buttons that pay, send or delete ask first. Words that people also say without giving permission ("jasne", "дозвольте") no longer count as yes.
- Dutch, Polish and Ukrainian: a few short commands are understood that speech recognition writes with a wrong letter.

**New in 0.4.9**: Dutch, Polish and Ukrainian
- Menus, messages, questions and the short commands that work without the AI: "open de notities", "otwórz muzykę", "нова вкладка". Buttons that delete, send or pay are known in these languages too, so Vesper asks first.
- On Windows and Linux you can speak them: choose yours in the menu "I speak". It is the same speech model as for German or French, so nobody downloads it twice. Short commands in Ukrainian are often misheard; whole sentences are not.
- A spoken "Ja", "Sí" or "Sì" answers Vesper's question also when it is written another way: "Yeah", "Si".

**New in 0.4.8**: more works at once, without the AI, in Arabic, German, Spanish, French, Italian, Portuguese, Russian and Turkish
- Apps with the small words people say too: "Öffne die Notizen", "ouvre le calendrier", "открой музыку", "Takvimi aç". On a computer in Arabic, Vesper now finds apps by their Arabic names.
- Folders and pages of the settings: "abre la carpeta de descargas", "ouvre les réglages du son".
- Going somewhere: "geh zu YouTube", "vuelve a Chrome", "افتح يوتيوب".
- Searches: "busca recetas en Google", "cerca ricette su Google".
- Windows: "Fenster nach links", "fenêtre à droite".
- About 40 more ways to say the short commands, and wrong ones removed: in Turkish, "sesi aç" and "küçült" can mean two things, so the AI decides.

**New in 0.4.7**
- Turkish: "İptal" answers Vesper's question with no, and short commands that begin with "İ" work.
- "Open my notes" opens the app at once, without the AI, like "open notes"; so do "go back to Chrome" and "could you go and open Chrome".

**New in 0.4.6**
- Very short commands in Arabic, German, Spanish, French, Italian, Portuguese and Russian are understood more often: Vesper listens to the end of your sentence before once more, so it knows which language it hears. That second of sound stays in memory only.
- It acts sooner after you stop talking.
- Short commands work at once, without the AI, in Arabic, German, Spanish, French, Italian, Portuguese, Russian and Turkish too: "Kopieren", "nouvel onglet", "deshacer", "Öffne Chrome".
- "Stop" while Vesper works is understood in these languages too: "Stopp", "arrête", "basta".

**New in 0.4.4**, for people with more than one keyboard layout
- Linux without Wayland: shortcuts are the right ones while the second layout is on. Before, "select all" could become "quit" on a French one, and "undo" could become "redo" on a German one.
- Linux with KDE: typing "^" or "`" on a German, Spanish or Portuguese keyboard no longer changes your layout.
- Windows: a single sign as a key, like "/" for the search in many pages, works on every keyboard.

**New in 0.4.3**
- Linux with GNOME: every sign comes out right on every keyboard. Before, "<" and ">" became "z" and "x" on a British, French, Spanish, Italian, Portuguese or Brazilian one, "$" became "'" on a French one, and "^" and "`" were missing on a German, Spanish, Portuguese or Brazilian one.

**New in 0.4.2**
- Linux with GNOME: capitals and ":" also come out right again if the permission ended in the middle of a capital letter more than once.

**New in 0.4.1**
- "Hey Vesper" is heard more often, in every language. Before, it could be missed after a quiet moment.
- Linux with GNOME: if the permission ended in the middle of a capital letter, ":" became ";" and "|" became "\\" from then on. Not any more.
- Linux: a text typed right after another one could be missing, and Vesper could say that accessibility is not installed although it is.

**New in 0.4.0**
- Speak Arabic, German, Spanish, French, Italian, Portuguese, Russian, Dutch, Polish or Ukrainian to Vesper: choose your language in the menu "I speak". It then downloads one more speech model, once: about 140 MB for Arabic, about 670 MB for the others together. The sound of your voice stays on your computer; the words go to the AI you chose, as before. "Hey Vesper" is the same in every language; if it misses the name, use Ctrl+Alt+Space.
- You can answer a question with yes or no in that language.

Windows may say that it does not know this app: "More info", then "Run anyway". The first time it listens it downloads the speech model, about 175 MB. `Vesper.exe` is the program without an installer; it brings no `vesper` command for terminals. The Mac version is in the [README](https://github.com/abdelrahmanwesamgad/vesper#readme).
