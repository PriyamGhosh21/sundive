<p align="center">
  <img src="assets/sundive.png" alt="Sundive logo: a sun diving from the Dynamic Island" width="96">
</p>

<h1 align="center">Sundive for Windows</h1>

<p align="center"><b>Tell your PC what to do, from a Dynamic Island at the top of the screen.</b><br>
AI control of your PC, voice, coding-agent approvals and a focus timer. Native Rust, local-first, open source.</p>

## AI control of your PC, powered by Freefall

Say it or type it. Sundive opens the apps it needs and works them: a model you choose looks at your screen and uses the mouse and keyboard until the task is done, with [Freefall](https://github.com/walidboulanouar/freefall)'s screen capture, input and safety rules built into the island.

<p align="center"><img src="assets/demo/hero.gif" alt="A Windows laptop with Sundive: told to work out some hours and email the total, it opens Calculator and does the sum, opens Mail and writes the email, asks before sending, then a focus timer is started" width="900"></p>
<p align="center"><sub>An illustration: the island as the app draws it, with sample data, on a drawn laptop with drawn apps. It is not a recording of a live task.</sub></p>

- **Speak:** press `Ctrl+Alt+V` and say what you want. Your speech is turned into text on your PC ([one-time setup](#saying-the-task)).
- **Or type:** write the task on the **Ask AI** card and press **Do it**.
- **Bring your own model:** your Claude or Antigravity login, Ollama on your PC, NVIDIA NIM, or an API key.
- **You stay in charge:** any click or key press stops it, and steps marked as sending, buying or deleting wait for your **Allow**. A model can miss one, so watch it work.

[How to set it up](#screen-control-do-it) · [What is sent and what is kept off limits](#safety)

## Answer your coding agents without leaving your work

Claude Code and Codex sessions each get a capsule beside the island. When one asks permission, **Allow** or **Deny** it right there.

<p align="center"><img src="assets/demo/agents.gif" alt="Two agent capsules, then a permission card asking to run a command" width="860"></p>

## A focus timer you can see

Drag the sun along its arc to set the time. The closed island keeps counting while you work.

<p align="center"><img src="assets/demo/timer.gif" alt="Starting, pausing and stopping a focus session" width="860"></p>

## Everything else, one scroll away

Clock, calendar, weather, system load, Ask AI, size and shape, clipboard, music and more.

<p align="center"><img src="assets/demo/cards.gif" alt="Moving through the island's cards" width="860"></p>

<sub>The three clips above are recorded from the app with sample data.</sub>

## Download

1. Get `Sundive-<version>-win-x64.zip` from this repository's **Releases** page.
2. Unzip it, move the `Sundive` folder somewhere you will keep it, and double-click `sundive.exe`.
3. The program is not code-signed. If Windows says it protected your PC, click **More info**, then **Run anyway**. A PC with Smart App Control on blocks unsigned programs and offers no way past.

Nothing else needs installing to start it.

## All features

- **Native island**: a layered Win32 window drawn with Direct2D. Web views exist only while the dashboard or the music player is open.
- **Dynamic Island or floating pill**: drag the closed bar to move it (the Dynamic Island slides along the top edge). Size, width and opacity are adjustable; works across several displays.
- **Sun timer**: drag the sun along the arc to set 1 to 180 minutes (in the full menu, scrolling over it works too). During a session this changes the time left.
- **Cards**: the opened island shows one card at a time: Timer, Clock, Controls, Calendar, Clipboard, Music, Weather, System, AI agents, Ask AI and Size & shape (Dynamic Island or pill, size, width, opacity and the switches below). Scroll the wheel to move between them, or click one of the dots down the right side. Press the house button above the dots to make the current one the home card it opens to. The closed bar sums that card up, unless music or a running session has it; the clipboard summary shows a count, never the text.
- **Peek on hover** (on by default): rest the pointer on the closed bar to open it; it closes when you move away.
- **Auto-hide** and **Black top bar** (both off by default): shrink the closed bar to a sliver until the pointer comes near, or put a black strip across the top of the screen that other windows stay below.
- **Agent approvals**: answer Claude Code and Codex permission prompts, and Claude Code questions, from the island (see below).
- **Screen control**: "Do it" lets a model you choose carry out a task on screen (see below).
- **Calendar card**: today and its events beside a month grid. Takes private `.ics` links, iCloud public calendar links (`webcal://`) and files.
- **Quick controls** (Controls card): Wi-Fi, Bluetooth, sound, microphone, keep awake, Liquid Glass, keyboard light, screenshot and volume.
- **Full menu** with pages: Home, Timer, Music, Calendar, Clipboard, Agents and System.
- **Cards from the bar**: charger and low battery, fully charged, Caps Lock, Windows notifications and usage limits. Each can be switched off.
- **AI usage**: Claude tokens used in the last 5 hours, plus limit percentages from tools that report them, on the Agents page.
- **Liquid Glass** (off by default): the desktop behind the island is blurred, with a glass rim.
- **Keyboard light** (HP laptops, untested): a button on the System page. Windows asks for approval each time, because HP's firmware only answers an administrator.
- **YouTube Music**: type a song in the box on the Music card and press Enter to search and play the top result in a player window, or use the button beside it to browse. Closing the window leaves music playing; the ✕ on the card closes the player. The island's title, play, skip and volume controls work through Windows' media controls.
- **Motion**: the island springs between sizes, cards fade and rise into place, and the sun, rings and sliders sweep to their values. All of it is off when Windows' animation effects are off.
- **Live activities**: music keeps the bar; every agent session and the timer get their own capsule.
- **Automatic, private time tracking**: foreground app, project name for editors, and browser domain only. Pauses when idle.
- **Drift nudges, focus sounds, dashboard** with planner, achievements, site rules and CSV export.

## Requirements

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

## Screen control ("Do it")

Type a task on the **Ask AI** card and press **Do it**: a model you choose sees your screen and works the mouse and
keyboard until the task is done. Set it up in **Settings > Screen Control**: Claude, OpenAI, OpenRouter, Gemini, Ollama,
LM Studio or any chat-completions address (HTTPS, or a model on this PC). Your API key goes into Windows Credential
Manager and is only sent to the address it was saved for. A model can click the wrong thing, so start with simple
tasks and watch it work.

### Ollama and NVIDIA NIM

**Ollama (this PC)** keeps everything on the computer. Leave **Model** empty and Sundive uses the first installed
model that can see pictures. It talks to Ollama's own chat API, with thinking off and room for a whole screen.
Small models such as `qwen3-vl:2b` are quick on short replies but often click the wrong place; use a larger model
or a hosted service for anything that matters.

**NVIDIA NIM** runs models on NVIDIA's servers, so screenshots go to NVIDIA. Pick it in Settings, create a key at
[build.nvidia.com](https://build.nvidia.com), and save it there. It starts with `nvidia/nemotron-3.5-super-vl-120b-a12b`, an early-access model. For a NIM
container on this PC, set the address to `http://localhost:8000/v1` and leave **Model** empty.

### Saying the task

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

### Using your Claude or Antigravity login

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

### Safety

- **Stopping:** any click or key press of yours stops it, as do **Stop** on the card and **Stop task** on a question.
- **Asking first:** steps the model marks as sending, buying, deleting or publishing, and risky key combinations (close,
  quit, send, Run, delete for good), wait for **Allow** on the island. A model can fail to mark a step, so watch it work.
- **Kept off:** Sundive itself, terminals, password managers, password boxes, Claude's window and Windows security
  prompts. Dangerous shell commands are refused. Password manager windows are blacked out of screenshots.
- **What is sent:** each step sends a screenshot of the display in use, with everything else visible on it.
- **Starting:** only a real click or key press on the island starts it. No command, MCP tool or web page can.

The screen capture, input, command grammar and safety rules are from
[Freefall](https://github.com/walidboulanouar/freefall) (MIT); the instructions to the model are adapted from
[Opensky](https://github.com/saadkamal/opensky) (MIT). See `vendor/NOTICE.md`.

## Answering agents from the island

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

## Ask AI and outside control

The **Ask AI** card passes what you type to a command you choose in **Settings > AI Assistants**, such as `claude -p` or
`codex exec -`, and shows the reply. `{task}` in the command is replaced by the request; otherwise it is sent as input.
The command runs without a shell, with your account, and is stopped after ten minutes.

To let an AI tool control Sundive over the Model Context Protocol:

```powershell
claude mcp add sundive -- "C:\path\to\sundive.exe" mcp
```

It can read status, start, pause and finish focus sessions, open a card, show a message, set the volume and control playback.
It cannot answer permission prompts, read the clipboard, run programs or change settings.

## Shortcuts

- `Ctrl+Alt+D`: open or close the island from anywhere
- `Ctrl+Alt+V`: say a task
- `Tab`, `Enter`, `Space`: move between controls and press them
- Left and right arrows: adjust the focused sun arc or slider
- Up and down arrows, or Page Up and Page Down: change card
- `Esc`: close the open strip, then the island

## CLI & agent hooks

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

## AI usage limits

Claude Code in a terminal can report its limits through its status line. In `~/.claude/settings.json`:

```json
{ "statusLine": { "type": "command", "command": "\"C:/path/to/sundive.exe\" usage --statusline" } }
```

Status lines are a terminal feature and have not been confirmed in the desktop app, so expect token counts only there. Other tools and scripts can report a percentage:

```powershell
sundive usage --name Codex --window 5-hour --percent 82
```

A card appears when a limit first passes 80% and again at 95%.

## Local data and network

History and settings stay in `%APPDATA%\Sundive\data.json`. An install from when the app was called Day Glass keeps using `%APPDATA%\DayGlassWin`, speech files and music sign-in included. Export or delete them in **Settings › Privacy & Local Data**.

- Clipboard history holds the last 8 texts in memory only, skips items that password managers mark private, and can be turned off.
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

## Build & Run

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

## Credits and licence

Sundive is [MIT licensed](LICENSE). The screen control builds on [Freefall](https://github.com/walidboulanouar/freefall)
and [Opensky](https://github.com/saadkamal/opensky) (both MIT); see [vendor/NOTICE.md](vendor/NOTICE.md).
