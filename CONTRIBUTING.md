# Contributing to BlueDive

Thank you for helping. This guide explains how to propose changes so they can be reviewed and merged quickly. By taking part you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Ways to help

- **Report a bug** or **suggest a feature** using the issue templates.
- **Improve the docs**: fix a typo, clarify a step, add an example.
- **Fix an issue**: look for issues labelled `good first issue` or `help wanted`.
- **Test on your setup**: different DPI scaling, multiple monitors, and unusual apps find real bugs.

Security problems are **not** reported as public issues. See [SECURITY.md](SECURITY.md).

## Before you start

For anything larger than a small fix, open an issue first and describe what you want to change. This avoids duplicated work and lets us agree on the design early.

## Development setup

1. Install the prerequisites listed in the [README](README.md#build-from-source).
2. Fork the repository and clone your fork.
3. Create a branch: `git switch -c my-change`.
4. Run `pnpm install`, then `pnpm tauri dev`.

## Code standards

- **Readable first.** Prefer clear names and small, focused files over clever code. Each module has one responsibility.
- **Comment the why.** Every public item gets a doc comment (`///` in Rust, TSDoc in TypeScript). Explain intent, not the obvious. Contributors read this code from all over the world, so write in simple, plain English.
- **Use maintained packages** (official Tauri plugins, the `windows` crate, `tokio`, and so on) instead of re-implementing what a library already does well.
- **No `unsafe` outside `src-tauri/src/win/`.** Every OS call lives there so it can be reviewed in one place.
- **No leaks or runaway loops.** Every loop needs a cancellation point and a step limit. Channels are bounded. Background tasks are owned and cancelled with their run. OS resources are released in `Drop`.
- **Never log or display secrets.** API keys must not appear in logs, errors, events or the UI.
- **Safety is not optional.** Do not weaken the safety gate or the `Esc`-twice stop. Changes there need extra tests and a clear explanation.

## Tests

We practise test-driven development: write a failing test, make it pass, then clean up.

- Rust: `cargo test --manifest-path src-tauri/Cargo.toml`
- Frontend: `pnpm vitest run`
- Tests that need a real API key or a real desktop are marked `#[ignore]` and are never run in CI.

## Before you open a pull request

All of these must pass (CI runs them too):

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tsc --noEmit
pnpm vitest run
```

## Commit messages and pull requests

- Use short, imperative messages with a prefix: `feat:`, `fix:`, `docs:`, `test:`, `chore:`, `refactor:`.
- Keep pull requests focused: one change, with tests, and docs updated if behaviour changed.
- Fill in the pull request template. Link the issue it closes.
- Be patient and kind in review. Reviewers are volunteers.

## Licensing of contributions

BlueDive is licensed under the [MIT License](LICENSE). By submitting a contribution you confirm that you wrote it (or have the right to submit it) and that it may be distributed under that license. Do not paste code you do not have the right to share. If you add a dependency, make sure its license is compatible; `cargo deny check` verifies this.
