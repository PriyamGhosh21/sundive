<p align="center">
  <img src="assets/banner.png" alt="Sundive, a Dynamic Island for Windows: tell your PC what to do. It works the apps and asks first." width="100%">
</p>

<h1 align="center"> A Ultimate Dynamic Island for Windows PC ☀️ Sundive ·</h1>

<p align="center"><b>A Dynamic Island that can use your PC for you, built natively in Rust. Say or type a task, a model you choose works the mouse and keyboard, and steps it marks as sending, buying or deleting wait for your <code>Allow</code>.</b></p>

<p align="center">
  <img src="https://img.shields.io/badge/Language-Rust-dea584" alt="Language: Rust">
  <img src="https://img.shields.io/badge/Platform-Windows_10%20%7C%2011-0078d4" alt="Platform: Windows 10 and 11">
  <img src="https://img.shields.io/badge/Screen_control-Freefall-ff8c3b" alt="Screen control: Freefall">
  <img src="https://img.shields.io/badge/Voice-whisper.cpp_on_your_PC-7b61ff" alt="Voice: whisper.cpp on your PC">
  <a href="https://github.com/PriyamGhosh21/sundive/releases"><img src="https://img.shields.io/badge/Download-3.0_MB-2ea44f" alt="Download: 3.0 MB"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-8a63d2" alt="License: MIT"></a>
</p>

> I wanted to tell my PC what to do without opening another window. So I built an island at the top of the screen: I press `Ctrl+Alt+V`, say the task, and watch it get done. It also holds my coding agents' permission prompts and my focus timer, and it idles at 13 MB of private memory.

<div align="center">

| **13 MB** | **3.0 MB** | **0** | **99** |
|:---:|:---:|:---:|:---:|
| private memory, idle<br><sub>102 MB working set</sub> | download<br><sub>unzip and run</sub> | web views while idle<br><sub>the island is Direct2D</sub> | tests passing<br><sub>18 more are skipped by default</sub> |

</div>

<p align="center">
  <a href="#-see-it-happen">🔴 Demo</a> ·
  <a href="#-what-it-does">What It Does</a> ·
  <a href="#-see-it-happen">See It Happen</a> ·
  <a href="#-architecture">Architecture</a> ·
  <a href="#-what-i-measured">Measured</a> ·
  <a href="#-getting-started">Getting Started</a> ·
  <a href="#%EF%B8%8F-limits">Limits</a> ·
  <a href="#-faq">FAQ</a>
</p>

---

## 🤔 What It Does

Small jobs on a PC take many clicks: work out a number, open mail, type it in, send it. With Sundive you say the job once. It opens the apps it needs and works them, using [Freefall](https://github.com/walidboulanouar/freefall)'s screen capture, input and safety rules built into the island.

- **Speak:** press `Ctrl+Alt+V` and say what you want. Your speech is turned into text on your PC ([one-time setup](#saying-the-task)).
- **Or type:** write the task on the **Ask AI** card and press **Do it**.
- **Bring your own model:** your Claude or Antigravity login, Ollama on your PC, NVIDIA NIM, or an API key.
- **You stay in charge:** any click or key press stops it, and steps marked as sending, buying, deleting or publishing wait for your **Allow**. A model can miss one, so watch it work.
- **Coding agents:** Claude Code and Codex sessions each get a capsule. Allow or deny their permission prompts from the island.
- **To-do list:** type a task, or press the mic on the To-do card and say several ("join the meeting at 5, then build the app at 6"). Each becomes its own task with its time, and you are reminded when it comes due. The words are split by rules on your PC; tick **AI** to have your chosen model read them instead, for trickier sentences. Dictating needs the [voice setup](#saying-the-task), and voice and rules are English only.
- **Meeting mode:** records your microphone and the PC's sound, writes it down on your PC, then your model gives a summary, key findings, decisions and action items. Turn on **Answer questions** and it also suggests an answer in the island when someone asks one. The audio is not kept; the transcript and notes are saved in Sundive's data folder. The island is left out of screen shares and recordings while this is going on. Tell the others you are recording: many places require it.
- **Focus timer:** drag the sun to set 1 to 180 minutes. The closed island keeps counting.

[How to set it up](#screen-control-do-it) · [What is sent and what is kept off limits](#safety)

## 🎬 See It Happen

<p align="center"><img src="assets/demo/sundive-devto.gif" alt="The Sundive island listening to a task, opening Calculator and Mail, asking before it sends, showing coding agents and running a focus timer" width="900"></p>
<p align="center"><sub>An illustration: the island comes from the app's own drawing code, the apps under it are drawn and the data is made up. It is not a recording of a live task.</sub></p>

### Answer your coding agents without leaving your work

<p align="center"><img src="assets/demo/agents.gif" alt="Two agent capsules, then a permission card asking to run a command" width="860"></p>

### A focus timer you can see

<p align="center"><img src="assets/demo/timer.gif" alt="Starting, pausing and stopping a focus session" width="860"></p>

### Everything else, one scroll away

<p align="center"><img src="assets/demo/cards.gif" alt="Moving through the island's cards" width="860"></p>

<sub>These three clips are recorded from the app with sample data.</sub>

## 🏗 Architecture

```mermaid
flowchart TB
    you([You]) -->|click, type| island["Island<br>layered Win32 window, Direct2D"]
    you -->|Ctrl+Alt+V| voice["whisper.cpp<br>speech to text on your PC"]
    voice --> pilot
    island -->|Do it| pilot["Screen control loop<br>built on Freefall"]
    pilot -->|screenshot and task| model["The model you choose<br>Claude, Antigravity, Ollama, NIM or an API"]
    model -->|next step| pilot
    pilot -->|sensitive step| island
    pilot -->|mouse and keyboard| apps["Your Windows apps"]
    agents["Claude Code and Codex hooks"] -->|127.0.0.1| island
    mcp["MCP clients<br>timer, cards, media only"] --> island
```

## 📏 What I Measured

| What | Result | How |
|---|---|---|
| Private memory, idle | 13.4 MB | 0.1.0 release build, one reading on my own PC |
| Total working set, idle | 102.4 MB | same reading, includes pages shared with other programs |
| Child processes, idle | none | no web view is running until the dashboard or music player opens |
| Download | 3.0 MB zip | `Sundive-0.3.0-win-x64.zip` |
| Tests | 99 pass, 18 skipped by default | `cargo test` |

## 🚀 Getting Started

1. Get `Sundive-<version>-win-x64.zip` from the [Releases](https://github.com/PriyamGhosh21/sundive/releases) page.
2. Unzip it, move the `Sundive` folder somewhere you will keep it, and double-click `sundive.exe`.
3. The program is not code-signed. If Windows says it protected your PC, click **More info**, then **Run anyway**.

Nothing else needs installing to start it.

### Screen control ("Do it")

Type a task on the **Ask AI** card and press **Do it**: a model you choose sees your screen and works the mouse and
keyboard until the task is done. Set it up in **Settings > Screen Control**: Claude, OpenAI, OpenRouter, Gemini, Ollama,
LM Studio or any chat-completions address (HTTPS, or a model on this PC). Your API key goes into Windows Credential
Manager and is only sent to the address it was saved for. A model can click the wrong thing, so start with simple
tasks and watch it work.

#### Ollama and NVIDIA NIM

**Ollama (this PC)** keeps everything on the computer. Leave **Model** empty and Sundive uses the first installed
model that can see pictures. It talks to Ollama's own chat API, with thinking off and room for a whole screen.
Small models such as `qwen3-vl:2b` are quick on short replies but often click the wrong place; use a larger model
or a hosted service for anything that matters.

**NVIDIA NIM** runs models on NVIDIA's servers, so screenshots go to NVIDIA. Pick it in Settings, create a key at
[build.nvidia.com](https://build.nvidia.com), and save it there. It starts with `nvidia/nemotron-3.5-super-vl-120b-a12b`, an early-access model. For a NIM
container on this PC, set the address to `http://localhost:8000/v1` and leave **Model** empty.

#### Saying the task

Press **Ctrl+Alt+V**, or the mic button on the Ask AI card, and say what you want done. Sundive stops listening
when you pause (or press the key again), shows what it heard, and runs it with **Do it**. Steps that send, delete
or buy still wait for your click.

A sound wave in the bar shows the microphone is open. When a spoken task finishes, it asks **What next?** and
listens again, so you can keep going hands-free. It stops when you say "stop" or "that's all", stay quiet for 8
seconds, or click **Stop**. It does not listen again if the task failed, or while something is playing, since the
speakers would be heard as your next instruction.

The words are written out on this PC by [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (MIT), so no
audio is sent anywhere. The microphone is open only while listening, and the recording is deleted once it has
been written out. It understands English. It needs `whisper-cli.exe`, its DLLs and `ggml-base.en.bin` in
`%APPDATA%\Sundive\speech`.

It also talks back: "Yes?" when you call it, what it is about to do, and "Done. Anything else?" at the end. Pick
the voice, or turn this off with **Spoken replies**, in Settings. Voices built into Windows work as they are.

For a natural voice, put [Piper](https://github.com/rhasspy/piper/releases/tag/2023.11.14-2)
(`piper_windows_amd64.zip`) in `%APPDATA%\Sundive\speech\piper`, and a voice's `.onnx` and `.onnx.json` files
from [piper-voices v1.0.0](https://huggingface.co/rhasspy/piper-voices/tree/v1.0.0/en) in `speech\voices`. Voices
from the newer `main` branch do not work with that release. Piper stays loaded (about 100 MB) while you talk and
is closed after a minute of quiet.

A plain "open calculator" or "launch Chrome" is done straight through the Start menu, without asking any model. The
last task, with the model's replies and what was done, is kept in `%APPDATA%\Sundive\last-task.log` so a
failure can be looked into; it stays on this PC and is replaced by the next task.

#### Using your Claude or Antigravity login

No API key is needed for either. Pick **Claude (your login)** or **Antigravity (your login)** in Settings, after
installing the maker's tool and signing in to it once:

```powershell
winget install Anthropic.ClaudeCode
claude auth login
```

```powershell
winget install Google.AntigravityCLI
agy login
```

Sundive runs that tool for each step and reads its reply; it never reads or stores the login. Claude Code is
started with all of its tools off. The Antigravity CLI has no such switch, so it runs in an empty folder with its
sandbox on and is stopped if it reaches for anything but the screenshot. Google may review what goes through
Antigravity, screenshots included, unless you opt out in its settings. In testing, a step took about 10 seconds and
25,000 tokens of quota, and each step is saved as a conversation in Antigravity.

#### Safety

- **Stopping:** any click or key press of yours stops it, as do **Stop** on the card and **Stop task** on a question.
- **Asking first:** steps the model marks as sending, buying, deleting or publishing, and risky key combinations (close,
  quit, send, Run, delete for good), wait for **Allow** on the island. A model can fail to mark a step, so watch it work.
- **Kept off:** Sundive itself, terminals, password managers, password boxes, Claude's window and Windows security
  prompts. Dangerous shell commands are refused. Password manager windows are blacked out of screenshots.
- **What is sent:** each step sends a screenshot of the display in use, with everything else visible on it.
- **Starting:** the **Do it** button, the mic button and **Allow** accept only a real click or key press, and no command or MCP tool starts a task. The `Ctrl+Alt+V` shortcut does not have that check yet, so another program that sends the combination could start it listening.

The screen capture, input, command grammar and safety rules are from
[Freefall](https://github.com/walidboulanouar/freefall) (MIT); the instructions to the model are adapted from
[Opensky](https://github.com/saadkamal/opensky) (MIT). See `vendor/NOTICE.md`.

### Answering agents from the island

Connect once, then start a new agent session:

```powershell
.\target\release\sundive.exe connect claude
.\target\release\sundive.exe connect codex
```

This adds hooks to `~/.claude/settings.json` or `~/.codex/hooks.json` (a backup is written first), and `disconnect` removes them.
Codex also asks you to trust new hooks under `/hooks`.

- A card appears only when the agent asks for permission or, for Claude Code, asks a question.
- **Allow** and **Deny** go back to the agent. **In terminal** hands the prompt back to it; answering there clears the card.
- A shell command too long to show in full has no **Allow** button.
- Only a click or key press from a real device answers. Software-sent input is ignored, and no command can grant approval.
- If Sundive is not running, the hooks say nothing and the agent asks as usual.

Antigravity and Cursor are not supported: Antigravity's hooks cannot tell a blocked call from any other, and Cursor's were not checked.

### Ask AI and outside control

The **Ask AI** card passes what you type to a command you choose in **Settings > AI Assistants**, such as `claude -p` or
`codex exec -`, and shows the reply. `{task}` in the command is replaced by the request; otherwise it is sent as input.
The command runs without a shell, with your account, and is stopped after ten minutes.

To let an AI tool control Sundive over the Model Context Protocol:

```powershell
claude mcp add sundive -- "C:\path\to\sundive.exe" mcp
```

It can read status, start, pause and finish focus sessions, open a card, show a message, set the volume and control playback.
It cannot answer permission prompts, read the clipboard, run programs or change settings.

### CLI & agent hooks

```powershell
sundive agent start --name claude --message "Running tests"
sundive agent waiting --name claude --message "Needs approval"
sundive agent done --name claude --message "Build succeeded"
sundive agent end --name claude
sundive focus start --minutes 50 --task "Deep work"
sundive focus toggle
sundive focus stop
sundive status
sundive toggle
sundive open
```

Add `--hook` when a Claude Code hook runs the command: the session id and folder name are read from the JSON on
standard input, so each session gets its own capsule. Scripts can pass `--session ID --project NAME` instead.

### AI usage limits

Claude Code in a terminal can report its limits through its status line. In `~/.claude/settings.json`:

```json
{ "statusLine": { "type": "command", "command": "\"C:/path/to/sundive.exe\" usage --statusline" } }
```

Status lines are a terminal feature and have not been confirmed in the desktop app, so expect token counts only there. Other tools and scripts can report a percentage:

```powershell
sundive usage --name Codex --window 5-hour --percent 82
```

A card appears when a limit first passes 80% and again at 95%.

## ⚠️ Limits

- **Not code-signed.** A PC with Smart App Control on blocks unsigned programs and offers no way past.
- **Tried only on Windows 11.** It is built for Windows 10 version 1809 and newer, but I have not run it there.
- **Screenshots leave your PC** with any model that isn't local: each step sends the display in use, with everything on it.
- **Models make mistakes.** A model can click the wrong thing or fail to mark a sensitive step. Small local ones such as `qwen3-vl:2b` often click the wrong place.
- **`Ctrl+Alt+V` is not protected** against software-sent input yet. The Allow, Do it and mic buttons are.
- **Voice is English only** and needs a one-time whisper.cpp setup.
- **Agent approvals cover Claude Code and Codex.** Antigravity and Cursor are not supported.
- **Keyboard light** is for some HP laptops and is untested.

## ❓ FAQ

**Can an AI press Allow by itself?**
The button ignores input that Windows does not report as coming from a physical device, so clicks sent by software don't count.

**Do I need an API key?**
No. You can use your Claude or Antigravity login, or a vision model in Ollama.

**Is my voice sent anywhere?**
No. whisper.cpp writes it out on your PC, and the recording is deleted afterwards. The task text then goes to the model you chose.

**Is my time tracking uploaded?**
No. It stays in a file in `%APPDATA%`.

## 📚 Reference

<details>
<summary><b>All features</b></summary>

- **Native island**: a layered Win32 window drawn with Direct2D. Web views exist only while the dashboard or the music player is open.
- **Dynamic Island or floating pill**: drag the closed bar to move it (the Dynamic Island slides along the top edge). Size, width and opacity are adjustable; works across several displays.
- **Sun timer**: drag the sun along the arc to set 1 to 180 minutes (in the full menu, scrolling over it works too). During a session this changes the time left.
- **Cards**: the opened island shows one card at a time: Timer, My card, Clock, Controls, Calendar, Clipboard, Music, Weather, System, AI agents, Ask AI and Size & shape (Dynamic Island or pill, size, width, opacity and the switches below). Scroll the wheel to move between them, or click one of the dots down the right side. Press the pencil to build **My card** from your own blocks (Clock, Weather, Controls, Music, Today, Focus, Clipboard, System, AI agents, Files), and to choose which cards appear and in what order. Press the house button above the dots to make the current one the home card it opens to. The closed bar sums that card up, unless playing music or a running session has it (a paused song leaves the bar after about two seconds, and its controls stay in the opened island). With My card as the home card, the bar shows its weather and clock, plus the number of files on the shelf. You can also put a small animated pixel picture (a scuttling crab, cat, sun, rocket or heart) in the bar from the card editor or the dashboard; it holds still when Windows animations are off; the clipboard summary shows a count, never the text.
- **Peek on hover** (on by default): rest the pointer on the closed bar to open it; it closes when you move away.
- **Auto-hide** and **Black top bar** (both off by default): shrink the closed bar to a sliver until the pointer comes near, or put a black strip across the top of the screen that other windows stay below.
- **Agent approvals**: answer Claude Code and Codex permission prompts, and Claude Code questions, from the island (see below).
- **Screen control**: "Do it" lets a model you choose carry out a task on screen (see below).
- **Calendar card**: today and its events beside a month grid. Takes private `.ics` links, iCloud public calendar links (`webcal://`) and files.
- **Quick controls** (Controls card): Wi-Fi, Bluetooth, sound, microphone, keep awake, Liquid Glass, keyboard light, screenshot and volume.
- **Full menu** with pages: Home, Timer, Music, Calendar, Clipboard, Files, Pointer, AI agents and System.
- **Your own Home page**: press the pencil to add, remove and reorder its widgets (Music, Weather, Today, Focus, Clock, Clipboard, Controls, System, AI agents, Files). **Open the island here** makes a click on the closed bar go straight to it.
- **Clipboard page**: copied text and pictures, sorted into text, links, images, colours and code, with search, pinning, and copying back in another form (upper or lower case, one line, or Hex, RGB and HSL for colours).
- **Files shelf**: drop files or folders on the island, or choose them. Open them, show them in their folder, copy them, or drag them out; dragging copies or links, never moves.
- **Pointer page** (off by default): swap Windows' mouse pointers for Sundive's, in three styles, your colour and outline, 24 to 64 px. Your own pointers come back when you turn it off or quit; if Sundive is ended abruptly, they come back when it next starts or when you sign out.
- **Cards from the bar**: charger and low battery, fully charged, Caps Lock, Windows notifications and usage limits. Each can be switched off.
- **AI usage**: Claude tokens used in the last 5 hours, plus limit percentages from tools that report them, on the Agents page.
- **Liquid Glass** (off by default): the desktop behind the island is blurred, with a glass rim.
- **Keyboard light** (HP laptops, untested): a button on the System page. Windows asks for approval each time, because HP's firmware only answers an administrator.
- **YouTube Music**: type a song in the box on the Music card and press Enter to search and play the top result in a player window, or use the button beside it to browse. Closing the window leaves music playing; the ✕ on the card closes the player. The island's title, play, skip and volume controls work through Windows' media controls.
- **Motion**: the island springs between sizes, cards fade and rise into place, and the sun, rings and sliders sweep to their values. All of it is off when Windows' animation effects are off.
- **Live activities**: music keeps the bar; every agent session and the timer get their own capsule.
- **Automatic, private time tracking**: foreground app, project name for editors, and browser domain only. Pauses when idle.
- **Drift nudges, focus sounds, dashboard** with planner, achievements, site rules and CSV export.

</details>

<details>
<summary><b>Requirements</b></summary>

**To run it** (the release build has the C runtime built in):

- Windows 10 version 1809 or newer, or Windows 11, 64-bit. Built and tried only on Windows 11.
- [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) for the dashboard and music player. Windows 11 and most Windows 10 PCs have it.

**Only for the feature named:**

| Feature | Needs |
|---|---|
| Voice control | A microphone, whisper.cpp with `ggml-base.en.bin` (see [Saying the task](#saying-the-task)) and the [Visual C++ Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe) |
| Natural spoken voice | Piper, a voice file and the Visual C++ Redistributable; Windows voices work without it |
| Do it | One of: Claude Code or Antigravity CLI signed in, Ollama with a vision model, or an API key |
| Agent approvals | Claude Code or Codex, then `sundive connect claude` or `sundive connect codex` |
| YouTube Music, weather, calendar | Internet; a city for weather, an `.ics` link or file for the calendar |
| Keyboard light | Some HP laptops, and approval each time |

**To build it:** [Rust](https://rustup.rs) 1.88 or newer and Visual Studio Build Tools with the C++ workload and a Windows SDK.

</details>

<details>
<summary><b>Shortcuts</b></summary>

- `Ctrl+Alt+D`: open or close the island from anywhere
- `Ctrl+Alt+V`: say a task
- `Tab`, `Enter`, `Space`: move between controls and press them
- Left and right arrows: adjust the focused sun arc or slider
- Up and down arrows, or Page Up and Page Down: change card
- `Esc`: close the open strip, then the island

</details>

<details>
<summary><b>Local data and network</b></summary>

History and settings stay in `%APPDATA%\Sundive\data.json`. An install from when the app was called Day Glass keeps using `%APPDATA%\DayGlassWin`, speech files and music sign-in included. Export or delete them in **Settings › Privacy & Local Data**.

- Clipboard history holds up to 30 copies (6 of them pictures) and 10 pinned ones, in memory only: all of it, pins included, is gone when Sundive quits. It skips items that password managers mark private, and can be turned off.
- The Files shelf saves the paths of up to 24 files in `data.json`, not their contents.
- Pointers are changed for your signed-in session only; no Windows pointer setting is written.
- Weather is off until a city is entered; that name is sent to open-meteo.com.
- Calendar is off until an `.ics` address or file is entered. The address is stored in `data.json`.
- Notification cards read new Windows notifications (app, title, text) and hold them only while the card is up.
- Token counts read the usage numbers and times in `~/.claude/projects`; message text is not kept.
- Caps Lock is read as on or off. Keys and clicks are watched only while a screen-control task runs, to stop it.
- A permission card shows the command or edit in memory only; nothing about it is saved.
- Ask AI sends your request to the program you chose, which may send it on to its own service.
- The music player is music.youtube.com itself; what you search and play goes to Google as in a browser. A sign-in, if you make one, is kept in `%APPDATA%\Sundive\player`.
- Screen control sends screenshots and your task to the model service you chose, only while a task runs. With Antigravity, the screenshot sits in a temporary folder while the tool reads it, then is deleted.
- Nothing else leaves the PC. The CLI talks to the app over `127.0.0.1:47831`.

</details>

<details>
<summary><b>Build and run from source</b></summary>

```powershell
cargo test
cargo build --release
.\target\release\sundive.exe
```

To make the download for a release (PowerShell 7):

```powershell
.\packaging\package.ps1
```

To try that download on a clean Windows in Windows Sandbox:

```powershell
.\packaging\sandbox-test.ps1
```

</details>

## Credits and licence

Sundive is [MIT licensed](LICENSE). The screen control builds on [Freefall](https://github.com/walidboulanouar/freefall)
and [Opensky](https://github.com/saadkamal/opensky) (both MIT); see [vendor/NOTICE.md](vendor/NOTICE.md). I built it with Claude Code as my pair programmer.
