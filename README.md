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

The app UI is not implemented yet; the content is the Tauri template with its
`greet` demo kept as an IPC smoke test.
