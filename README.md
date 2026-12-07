# input-helper

Desktop text assistant for Linux/Wayland. Paste text, pick an action
(**Orthography**, **Style & Grammar**, **Translate**) and copy the result.
LLM calls run in Rust via **Ollama** at `http://127.0.0.1:11434` (default model
`gemma3:4b`); extra providers are planned. Endpoint, default model and timeout
are editable in the **⚙ Ajustes** panel and persisted to `settings.json` in the
app config dir.

Stack: Tauri 2 + React 19 + TypeScript + Vite, npm. UI in `src/`, providers and
prompts in `src-tauri/` (see `AGENTS.md` for the boundaries).

Requires Node + npm, Rust (`cargo`/`rustc`), `webkit2gtk-4.1`, `libsoup3`, and Ollama on `127.0.0.1:11434`.

## Commands

- `npm install` — install dependencies.
- `npm run dev` — Vite dev server only (port 1420).
- `npm run build` — `tsc && vite build`.
- `npm run tauri dev` — run the app; on Wayland prefix `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- `npm run tauri build` — release bundle.
- `cd src-tauri && cargo check` — Rust check.

## Status

MVP implemented and verified on this machine: paste text, run **Ortografía**,
**Estilo y gramática** or **Traducir** (target language picked in the UI), edit
the result, copy it to the clipboard, and configure the provider in the
**⚙ Ajustes** panel (Ollama URL/model/timeout, OpenAI-compatible base URL/model,
API key stored in the OS keyring, not in `settings.json`). The Hyprland
open-with-selection shortcut is described below. `greet` is kept as the IPC smoke
test. Current state, decisions and pending items live in `STATE.md`; project
boundaries and conventions in `AGENTS.md`.

## Open with the selected text (Hyprland keybind)

Global shortcuts do not work on Wayland, so the shortcut is a Hyprland bind that
relaunches the binary with `--from-selection`. The app reads the **primary
selection** with `wl-paste --primary --no-newline` (falls back to the regular
clipboard) and puts it in the input with the cursor at the end. A single
instance is enforced with `tauri-plugin-single-instance`: if the app is already
open, the existing window is shown, unminimized and focused, and the text is
loaded there — no second window.

```lua
-- ~/.config/hypr/config/windowrules.lua
hl.window_rule({
    match = { class = "^(input-helper)$" },
    float = true,
    size = { 800, 620 },
    -- Borde derecho con 24 px de margen, centrada verticalmente.
    move = { "monitor_w - window_w - 24", "(monitor_h - window_h) / 2" },
})
```

```lua
-- ~/.config/hypr/config/binds.lua
hl.bind("SUPER SHIFT + T", hl.dsp.exec_cmd("/ruta/a/input-helper --from-selection"))
```

- Bin path: in dev it is `src-tauri/target/debug/input-helper`; in release it
  is the installed bundle from `npm run tauri build` (AppImage, `.deb`, …).
- The window rule is optional: Wayland does not let an app position, size or
  float its own window, so floating and placement come from the compositor.
  In older (non-Lua) configs the same rule is
  `windowrulev2 = float, class:^(input-helper)$`,
  `windowrulev2 = size 800 620, class:^(input-helper)$` and
  `windowrulev2 = move 100%-w-24 50%-h/2, class:^(input-helper)$`.
- No text selected → the app opens (or focuses) with the input untouched; the
  `wl-paste` failure is only reported on stderr.
- Troubleshooting: if the same old text keeps appearing, some client may still
  own the primary selection (e.g. a `wl-copy --primary` left running). Check
  with `wl-paste --primary` and clear/kill that owner; the app falls back to the
  regular clipboard only when the primary selection is empty.
