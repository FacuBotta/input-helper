# input-helper

Desktop text assistant for Linux/Wayland: paste text, run **Orthography**, **Style & Grammar**, or **Translate** (source language auto-detected, target chosen by the user), edit the result in the output area, copy it to the clipboard.
**Ollama** is the default backend; additional providers with stored credentials are configurable.

## Status: MVP + persisted settings + OpenAI-compatible with OS keyring + open-with-selection (Hyprland keybind), live UI checks limited to the graphical session

- Git repo on `main` (remote `origin` → GitHub FacuBotta/input-helper). Scaffolded from `create-tauri-app` (React 19 + TypeScript 6 + Vite 8, npm); `src-tauri/` is Tauri 2, cargo package `input-helper`, lib `input_helper_lib`, identifier `com.facubotta.inputhelper`.
- Increment 1 (MVP with Ollama) is **implemented**: three actions (orthography, style & grammar, translate with a user-chosen target language), strict prompts and output cleaning live in Rust, editable result area with clipboard copy, and the `process_text` command wired to Ollama through `reqwest`. `greet` is kept as the IPC smoke test even though the UI no longer uses it.
- Phase 2a (persisted settings) is **implemented**: a settings panel (Ollama URL, default model, timeout) stored in `app_config_dir()/settings.json` with atomic writes and validation; default model is now `gemma3:4b`; precedence is explicit model > env > settings > default.
- Phase 2b (OpenAI-compatible provider + credentials) is **implemented**: provider routing by `settings.provider`, a chat-completions client, and the API key stored in the **OS keyring** via `keyring` with native backends per target (`sync-secret-service` on Linux, `windows-native` on Windows, `apple-native` on macOS; service `com.facubotta.inputhelper`, account `openai`). Precedence is env `INPUT_HELPER_OPENAI_API_KEY` > keyring; the key is never exposed to the UI nor written to `settings.json`. Commands: `save_api_key`, `has_api_key`, `clear_api_key`. The real keyring path is verified on this machine (KWallet `kdewallet`).
- **Open-with-selection (Hyprland keybind) is implemented**: launching the binary with `--from-selection` reads the Wayland primary selection (`wl-paste --primary --no-newline`, falling back to the regular clipboard) in `src-tauri/src/selection.rs`, with a 2 s `wl-paste` timeout and an injectable `ClipboardSource` for tests; the text waits in a `Mutex<Option<String>>` state and the UI takes it with `take_selection_text` (listener registered first, then the pending take, so no event is lost), replacing the input and focusing the textarea. `tauri-plugin-single-instance` (registered first) makes the keybind re-show/focus the existing window instead of opening a second one; on Linux it uses a D-Bus session name `<identifier>.SingleInstance`. A second launch **without** the flag only focuses the window (input untouched). README documents the Hyprland snippet (the user's real config is never edited).
- Passing checks: `npx tsc --noEmit`, `npm run build`, `cd src-tauri && cargo check --all-targets`, `cargo test` (99 pass, 4 ignored), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, plus the `#[ignore]` real-Ollama/keyring tests (`cargo test -- --ignored`: Ollama 2/2, keyring 1/1, OpenAI-compatible 1/1).
- **Not verified:** clipboard copy as an isolated case on screen; `app_config_dir` runtime path on a fresh install; Windows/macOS builds (keyring features resolve per target but no toolchain here); the first-launch `--from-selection` path (needs a cold start; the single-instance path was verified live on the running dev app). UI checks need the graphical session.
- `.opencode/` holds versionable local OpenCode config (never credentials).

## Verified environment

- CachyOS (Arch-based, pacman). Node v26.14.0, npm 12.2.3 installed.
- Rust toolchain installed via pacman: `cargo`/`rustc` 1.100.1, `clippy` and `rustfmt` in `/usr/bin`. `webkit2gtk-4.1` 2.54.4 present (`libsoup3`, `gtk+-3.0` also present).
  - `cargo check` and `npm run tauri dev` work now, but never report a Rust change as verified without running `cargo check`.
- Ollama is already running at http://127.0.0.1:11434 with `gemma3:4b` (3.9B, default), `qwen2.5:3b`, `qwen3:latest`, `qwen3:14b` and `qwen3.8:latest` pulled. Reuse it; do not start a second daemon or pull models without asking.
- Session is Wayland (`XDG_SESSION_TYPE=wayland`, `WAYLAND_DISPLAY=wayland-1`) under Hyprland (`HYPRLAND_INSTANCE_SIGNATURE` set). `wl-copy`/`wl-paste` are installed; `xclip` is not — clipboard code must use wl-clipboard or the Tauri clipboard plugin, never xclip.
- Frontend-only checks: `npx tsc --noEmit` and `npm run build` (no Rust needed).

## Boundaries

- `src/` is UI only: layout, input/output areas, action buttons, target-language selector, copy action, editable output state, settings form. No prompt strings, no raw HTTP.
- `src-tauri/` owns providers, request timeouts and error mapping, prompt templates, and credentials.
- All LLM HTTP lives in Rust (reqwest), not `fetch` from the webview: calling Ollama from the webview needs `OLLAMA_ORIGINS` CORS configuration and would expose provider keys to the frontend.
- Secrets: never hardcode API keys or tokens. Non-secret settings go in the app config dir; credentials come from the OS keyring or environment.
- Output contract: every prompt must return bare target text. Strip conversational filler, surrounding quotes, and markdown fences in Rust before returning to the UI.

## Wayland / Hyprland gotchas

- Global shortcuts are unsupported on Wayland: `tauri-plugin-global-shortcut` / global-hotkey do not work there (tauri-apps/global-hotkey#28, tauri-apps/plugins-workspace#3267). In-app only option is the XDG GlobalShortcuts portal (ashpd); practical default is a Hyprland keybind documented for the user.
- The documented keybind (`bind = ..., exec, .../input-helper --from-selection`) relies on `tauri-plugin-single-instance`: on Linux it takes the D-Bus session name `com.facubotta.inputhelper.SingleInstance`, so the relaunch just forwards argv to the running instance and exits 0. Check with `busctl --user list | grep SingleInstance`; with D-Bus unavailable the plugin logs a warning and the app starts normally (a second window may appear). Selection reads happen through `wl-paste`, which must be in `$PATH` (see `wl-clipboard`).
- Apps cannot position their own windows: use Hyprland window rules instead of `set_position`.
- Blank window workaround: `WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run tauri dev`.
- `npm run tauri dev` needs the live graphical session, so there is no headless UI verification. Report UI behavior as untested rather than done.
- Scaffold trap: `create-tauri-app --force` **deletes** existing files in the target directory (it wiped `AGENTS.md` and `.opencode/` once). Always scaffold in `/tmp/opencode` and `cp -a` the result into the repo.
- To confirm the window exists without seeing the screen: `hyprctl -j clients | grep -o '"title": *"[^"]*"'` must list `Input Helper`.
- Vite dev server binds `[::1]:1420`; `npm run tauri dev` leaves `vite`, `tauri dev` and `target/debug/input-helper` running — kill all three when done.

## Commands

- `npm install` — dependencies; `package-lock.json` is versioned.
- `npm run dev` — Vite dev server only, port 1420 (no Rust needed).
- `npm run build` — `tsc && vite build`, emits `dist/`.
- `npm run tauri dev` — full app; needs the live Wayland session (prefix `WEBKIT_DISABLE_DMABUF_RENDERER=1` if the window is blank).
- `npm run tauri build` — release bundle.
- `cd src-tauri && cargo check` / `cargo test`; single test: `cargo test <name>`.
- `npx tsc --noEmit` — typecheck only. Single frontend test (after adding a runner, e.g. vitest): `npx vitest run <file>`.

## Working rules

- Plan before changing architecture or adding dependencies; inspect the tree first. Keep changes scoped; no drive-by refactors.
- `git init` and commits by agents are allowed. Ignore `node_modules`, `dist`, `src-tauri/target`.
- State assumptions and missing setup explicitly (Ollama daemon availability, Wayland/Hyprland behaviors, whether Rust was actually compiled).
