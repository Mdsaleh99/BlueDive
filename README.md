# BlueDive

**An open-source, Windows-first computer-use agent.** You type (later: speak) what you want. BlueDive looks at your screen, decides what to click or type, and does it for you, with a safety gate and a hard stop you control.

> **Status: pre-alpha.** BlueDive is under active construction and is not ready for everyday use. The default mode only *shows* what it would do; it does not click anything until you explicitly switch modes and consent. See the [roadmap](#roadmap).

## Why BlueDive

- **Free and open source** (MIT). No account, no backend, no telemetry.
- **Bring your own key (BYOK).** Your API key is stored in the Windows Credential Manager. It is never written to a file, a log, or the web view.
- **Safe by default.** Dry-run mode first. Dangerous actions need confirmation. Press `Esc` twice at any time to stop everything.
- **Native and small.** One [Tauri](https://tauri.app) app with a Rust core and a React/TypeScript interface.
- **Swappable models.** Models are plug-in adapters behind one interface. The first adapter is Google Gemini computer use (AI Studio key).

BlueDive is an independent project. It is not affiliated with, or endorsed by, OpenAI, Google, or any other model provider.

## How it works

```
 your goal ─► screenshot ─► model (Gemini) ─► actions ─► safety gate ─► click / type ─► repeat
                                                              │
                                              Esc-Esc stops everything, any time
```

1. You give a goal, for example "open Notepad and type hello".
2. BlueDive captures your screen and sends it, with the goal, to the model you chose, using your own key.
3. The model replies with actions (click here, type this).
4. Every action passes the safety gate. In dry-run mode (the default) it is only displayed.
5. In drive mode, approved actions are performed, then the loop repeats until the task is done, you stop it, or a built-in limit is reached.

## Privacy

- Screenshots are sent **only** to the model provider you configure, and **only** while a task is running.
- There is no BlueDive server. Nothing is sent to the project's authors.
- On-screen text is treated as untrusted data and can never approve an action.

## Requirements

- Windows 10 or 11 (64-bit)
- A Gemini API key from [Google AI Studio](https://aistudio.google.com/)

## Build from source

Prerequisites: [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22+, [pnpm](https://pnpm.io), and the [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/) (Visual Studio C++ build tools and WebView2).

```bash
pnpm install          # install JavaScript dependencies
pnpm tauri dev        # run the app in development mode
pnpm tauri build      # build the Windows installer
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
src-tauri/src/        Rust core (capture, input, safety, agent loop, model adapters)
docs/                 Design plan and implementation plans
.github/              CI, issue and pull request templates
```

## Roadmap

- [x] Project scaffold, CI, lint policy
- [ ] Core loop with Gemini (capture, input, safety gate, Esc-Esc stop, dry-run)
- [ ] Per-app permissions, UI Automation, background mode
- [ ] More model adapters, benchmark tool
- [ ] Voice input (push-to-talk, local speech-to-text)
- [ ] Signed installer

The full design is in [`docs/plan.txt`](docs/plan.txt).

## Known limitations

- Windows only.
- Input and the `Esc` stop do not reach windows running as administrator unless BlueDive is also elevated.
- Some protected windows (DRM, anti-cheat) may capture as black frames.
- Early installers will be unsigned, so Windows SmartScreen will warn.
- Using a cloud model costs money on your own API account. Each step sends a screenshot.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) first. To report a security problem, follow [SECURITY.md](SECURITY.md); please do not open a public issue for it.

## License

[MIT](LICENSE) © 2026 BlueDive contributors.
