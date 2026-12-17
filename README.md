<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="public/bluedive-logo-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="public/bluedive-logo-light.png">
    <img src="public/bluedive-logo-light.png" alt="BlueDive" width="360">
  </picture>
</h1>

<p align="center">
  <a href="../../actions/workflows/ci.yml"><img src="../../actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white" alt="Tauri v2">
  <img src="https://img.shields.io/badge/Rust-core-CE422B?logo=rust&logoColor=white" alt="Rust core">
  <img src="https://img.shields.io/badge/Gemini-computer%20use-4285F4?logo=googlegemini&logoColor=white" alt="Gemini computer use">
  <img src="https://img.shields.io/badge/status-pre--alpha-orange" alt="Status: pre-alpha">
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-brightgreen" alt="Pull requests welcome"></a>
</p>

<p align="center"><b>An open-source computer-use agent for Windows. Say what you want, and it does it on your screen.</b></p>

<!--
  DEMO VIDEO PLACEHOLDER.
  To add the video: edit this README on github.com, drag the .mp4 file (under 10 MB) into the
  editor, and GitHub inserts a URL like https://github.com/user-attachments/assets/<id>.
  Paste that URL on a line of its own here, and delete the placeholder paragraph below.
-->
<p align="center">
  <b>🎬 Demo video coming soon</b><br>
  <sub>A short clip of BlueDive opening an app and typing for you will go here.</sub>
</p>

BlueDive looks at your screen, decides what to click or type, checks the result, and keeps going until the job is done. You bring your own model key, nothing is sent to a BlueDive server (there isn't one), and you can stop it at any moment.

It is an independent project in the spirit of desktop agents such as OpenAI's Skydive. It is not affiliated with, or endorsed by, OpenAI, Google, or any other model provider.

> **Status: pre-alpha.** BlueDive is under active construction and is not ready for everyday use. The default mode only *shows* what it would do; it clicks nothing until you switch to Do it for me and consent. See the [roadmap](#roadmap).

## Features

- **Windows-first and native.** One small [Tauri](https://tauri.app) app: a Rust core that owns the screen, the input and the safety checks, with a React and TypeScript interface.
- **Fast screen capture.** One capture session stays open, so a screenshot never waits for set-up. Cheap thumbnails tell BlueDive whether the screen changed.
- **Waits for the screen, not the clock.** After acting, BlueDive watches until the screen reacts and settles, instead of sleeping for a fixed time.
- **Checks its own progress.** A second small model call asks "is the goal already reached?", so a finished task ends early.
- **Quick actions without a model.** "Open Notepad", Calculator, Paint, Settings and a few more built-in programs launch directly, with no model call.
- **Notices when it repeats itself.** A command that already failed to change the screen is blocked, and the model is told why.
- **Safe by default.** Dry-run mode first. Dangerous keys, secrets, terminals and permission windows are blocked or need your yes. See [Safety](#safety).
- **You stay in charge.** Press `Esc` twice to stop everything. Touch the mouse or keyboard while BlueDive is driving and it hands control back.
- **Speaks and listens.** Hold `Ctrl+Alt+V` to talk, or turn on hands-free and start with "BlueDive". Speech is recognised on your own computer by default. See [Voice](#voice).
- **Bring your own key.** The key lives in the Windows Credential Manager, never in a file, a log, or the web view.
- **Free and open source.** MIT licensed. No account, no backend, no telemetry.

## Models

Models are plug-in adapters behind one interface. Gemini is done; the rest are planned.

| Provider | Status | Notes |
| --- | --- | --- |
| Google Gemini | ✅ Available | Computer use through the Interactions API with a plain [AI Studio](https://aistudio.google.com/) key. Default model `gemini-3.5-flash-lite`. |
| OpenAI | 🔜 Coming soon | |
| Anthropic | 🔜 Coming soon | |
| OpenRouter | 🔜 Coming soon | |
| OpenAI-compatible servers (LM Studio, vLLM, and similar) | 🔜 Coming soon | Any server that speaks the OpenAI API. |
| Ollama (models on your own machine) | 🔜 Coming soon | Nothing leaves your PC. |

## How it works

<p align="center">
  <img src="public/bluedive-how-it-works.png" alt="How BlueDive works: your goal and the screen feed a planner model that writes one action at a time. A second small call checks whether the goal is already reached. Each action passes the safety gate, which blocks secrets and terminals and asks you before anything irreversible, and then the executor moves the mouse and keyboard. BlueDive waits for the screen to settle and looks again. Press Esc twice to stop, or touch the mouse or keyboard to take over.">
</p>

```mermaid
flowchart LR
    Goal[Your goal] --> Quick{Quick action?<br/>open Notepad}
    Quick -->|yes, no model| Exec
    Quick -->|no| Plan
    Screen[Screen<br/>persistent capture] --> Plan[Planner model<br/>one action at a time]
    Plan --> Check{Progress check<br/>goal reached?}
    Check -->|yes| Done([Finished])
    Plan --> Gate[Safety gate<br/>rules, secrets, confirmation]
    Gate -->|allowed| Exec[Executor<br/>mouse and keyboard]
    Gate -.->|needs your yes| You
    Exec --> Settle[Wait for the screen<br/>to settle]
    Settle --> Screen
    You[You: Esc twice,<br/>or touch the mouse] -.->|stop or take over| Exec
```

1. You give a goal, for example "open Notepad and type hello".
2. Simple goals such as "open Notepad" run at once with no model.
3. Otherwise BlueDive captures the screen and sends it with the goal to your model, using your own key. Every turn is self-contained, so the cost per turn stays flat.
4. The model answers with one action at a time (click here, type this). In parallel, a small check asks whether the goal is already reached.
5. Each action passes the safety gate. In dry-run mode (the default) it is only displayed.
6. In drive mode, approved actions are performed. BlueDive then waits for the screen to react and settle, looks again, and repeats until the task is done, you stop it, or a built-in limit is reached.

## Seeing what BlueDive does

A see-through window over your screen shows every action before and while it happens: a cursor flies to the spot, a ripple marks a click, and a small label says what it is ("Would click", "Type "hello"", "Press ctrl+t"). It never takes a click or a key, so your mouse and keyboard keep working underneath, and it is hidden from screenshots, so the model never sees it. With reduced motion turned on in Windows, the cursor jumps instead of flying.

Goals are typed or spoken in the Dock (`Ctrl+Alt+Space`); the dashboard shows the log. Choose the mode with the buttons in the dashboard, and the Dock uses it:

- **Preview only** shows what BlueDive would do. It touches nothing.
- **Show me how** points at each step and says what to do. You do it yourself, then press Next, and BlueDive looks at your new screen and points at the following step. It touches nothing.
- **One step at a time** shows each step and does it for real when you press Next (or Stop to end).
- **Do it for me** clicks and types for real on its own.

The last two need your agreement to the warning first.

The idea of showing the cursor comes from OpenAI's Freefall (MIT licensed); the code is BlueDive's own.

## Voice

Speaking is only another way of typing: the words you say go through exactly the same path, and the same safety gate, as words you type.

- **Hold to talk:** hold `Ctrl+Alt+V`, speak, let go.
- **Hands-free:** double-click the microphone button in the Dock, then start your request with the wake word (default "BlueDive"), for example "BlueDive, open Notepad". Say "stop" to stop. It turns itself off after a minute of silence, or ten minutes in all.
- **Review before Drive runs:** when BlueDive is allowed to click and type for real, what it heard stays on screen for a moment (1.5 seconds by default) so you can press `Esc` or edit it. Preview only and Show me how runs start at once. Set it to 0 to start at once everywhere.
- **Esc twice** also stops listening.
- **Choosing a mode:** runs start in Preview only. After you press "Allow" in the dashboard, its mode buttons also offer One step at a time and Do it for me, and spoken goals then get the review time first. The core checks your agreement for every run that acts.

### What leaves your computer

| Speech engine | What is sent | To whom |
| --- | --- | --- |
| This computer (default) | Nothing | Nobody. The audio never leaves your PC. |
| Gemini | The recording of what you said | Google, with your own Gemini key, only while you speak. |

Gemini speech needs your one-time agreement in Settings > Voice. Hands-free with Gemini needs a second switch, because an open microphone would hear everything said nearby. BlueDive has no server and keeps no recordings.

If the engine you chose cannot work, BlueDive tries the other one automatically when it is ready: a downloaded model, or Gemini with your key and your agreement. If neither is ready you get a plain message saying what to set up.

### Speech models

Models are downloaded once from Hugging Face when you ask for them in Settings > Voice, and then work offline. None is bundled with the app.

| Model | Size | Languages | Licence |
| --- | --- | --- | --- |
| Whisper Base | about 60 MB | about 99 | MIT |
| Whisper Small | about 190 MB | about 99 | MIT |
| Parakeet v3 | about 667 MB | 25 European languages | CC-BY-4.0 |

The Whisper models are converted by the [whisper.cpp](https://github.com/ggml-org/whisper.cpp) project from OpenAI's [Whisper](https://github.com/openai/whisper). Attribution for Parakeet: "parakeet-tdt-0.6b-v3" by NVIDIA, converted to ONNX by [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx), licensed [CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/); BlueDive runs it unchanged with int8 weights.

## Safety

BlueDive treats the model as untrusted. A prompt is only a request, so the rules that matter are enforced in code by the safety gate:

- **Preview only by default.** Do it for me (the mode that really clicks and types) needs your explicit consent.
- **Confirmation** before risky key combinations (close, delete, send, Win+R, Win+L, Task Manager), text that submits a form, and anything the model itself flags.
- **Refused outright:** text that looks like a secret (API keys, card numbers), destructive shell commands, and typing into a terminal.
- **Permission and password windows** (User Account Control, Windows Security, credential prompts): BlueDive never types there and asks before any other action.
- **On-screen text is data, never instructions.** It can never approve an action. Screenshots can also be scanned for hidden instructions before the model acts.
- **Hard limits** on steps, actions per turn and waiting time, so a confused model cannot loop forever.
- **Esc twice** stops everything. Touching the mouse or keyboard while BlueDive drives hands control back to you.

## Privacy

- Screenshots go **only** to the model provider you configure, and **only** while a task is running.
- Your voice stays on your computer unless you choose Gemini speech. See [Voice](#voice).
- There is no BlueDive server. Nothing is sent to the project's authors.
- Your API key stays in the Windows Credential Manager.

## Requirements

- Windows 10 or 11 (64-bit)
- A Gemini API key from [Google AI Studio](https://aistudio.google.com/)

## Build from source

Prerequisites: [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22+, [pnpm](https://pnpm.io), and the [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/) (Visual Studio C++ build tools and WebView2).

```bash
pnpm install          # install JavaScript dependencies
pnpm tauri dev        # run the app in development mode
pnpm package          # build the Windows installer (adds DirectML.dll, which speech recognition needs)
```

Run the checks that CI runs:

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tsc --noEmit
pnpm vitest run
```

## Project layout

```
src/                  React + TypeScript user interface
src-tauri/src/        Rust core
  agent/              the turn loop, settle detector, repeat guard, takeover rule
  capture/            screen capture and thumbnails
  input/  win/        mouse, keyboard, and the Windows-only code
  models/             model adapters (Gemini) and the progress check
  voice/              microphone, speech engines (Whisper, Parakeet, Gemini), hands-free session
  quick/              goals that need no model
  safety/             the safety gate and its rules
public/               logos and the README diagram (also served by the app)
.github/              CI, issue and pull request templates
```

## Roadmap

- [x] Project scaffold, CI, lint policy
- [x] Core loop with Gemini: capture, input, safety gate, `Esc` twice to stop, dry-run
- [x] Settle detector, progress check, quick actions, repeat guard, user takeover
- [x] On-screen companion: a cursor that shows where BlueDive acts, and says what it is doing
- [x] Voice input: hold to talk and hands-free, on your computer or with Gemini
- [ ] More model adapters (see [Models](#models))
- [ ] Per-app permissions, Windows UI Automation hints, background mode
- [ ] Signed installer

## Known limitations

- Windows only.
- Input and the `Esc` stop do not reach windows running as administrator unless BlueDive is also elevated.
- Some protected windows (DRM, anti-cheat) may capture as black frames.
- Early installers will be unsigned, so Windows SmartScreen will warn.
- Using a cloud model costs money on your own API account. Each step sends a screenshot.
- BlueDive drives your real desktop, so supervise important tasks and avoid sensitive data.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) first. To report a security problem, follow [SECURITY.md](SECURITY.md); please do not open a public issue for it.

## License

[MIT](LICENSE) © 2026 BlueDive contributors.
