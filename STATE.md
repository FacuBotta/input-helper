# STATE — input-helper

Resumen vivo de estado y decisiones técnicas. Para límites y convenciones del proyecto, ver `AGENTS.md`.

## Estado actual

- **Incremento atajo de Hyprland (abrir con la selección): implementado y validado en vivo.**
  - `--from-selection` lee la selección primaria de Wayland (`wl-paste --primary --no-newline`, con fallback al portapapeles) y la carga en el input; `tauri-plugin-single-instance` evita una segunda ventana y enfoca la existente con el texto nuevo. Snippet de Hyprland documentado en el README (el config del usuario no se toca).
- **Incremento 1 (MVP), fase 2a (ajustes persistidos) y fase 2b (OpenAI-compatible + llavero): implementados y aprobados por revisión.**
  - Funcionalidad: pegar texto, **Ortografía** / **Estilo y gramática** / **Traducir** (origen autodetectado, destino elegido: es/en/fr/de/it/pt), elegir modelo instalado en Ollama, panel de **Ajustes** (URL, modelo default, timeout, persistidos en el directorio de config de la app), resultado editable y copia al portapapeles.
  - Commits principales: `a06f93e` (MVP), `b6936a0` (fix B1 + mejoras), `5260dc4` (selector de modelo), `4ecaa96` (settings persistidos + default `gemma3:4b`), `0cb5d26` (endurecimiento de validación y precedencia). Docs: `d9623bd`, `ade2648`. Árbol limpio en `main`, remoto `origin` (GitHub).
- **Fase 2b (proveedor OpenAI-compatible + API key en llavero) implementada:** routing por `settings.provider`, cliente chat completions, y la API key se guarda en el **llavero del SO** (keyring `sync-secret-service` + `crypto-rust`; servicio `com.facubotta.inputhelper`, cuenta `openai`). Comandos `save_api_key`/`has_api_key`/`clear_api_key`; resolución **env `INPUT_HELPER_OPENAI_API_KEY` > llavero**; la clave nunca llega a la UI ni a `settings.json`. Incluye retoques de la revisión 2b1 (mensaje de modelo, `Debug` redactado, validación de base URL de env, texto de barra OpenAI).

## Arquitectura

- `src-tauri/src/selection.rs` — atajo de Hyprland: `read_selection()` ejecuta `wl-paste --primary --no-newline` y cae a `wl-paste --no-newline`; `pick_selection` (puro, testeado) elige primaria vs portapapeles y descarta texto vacío; `SelectionState` envuelve `Mutex<Option<String>>` con `set`/`take` (tolera mutex envenenado); constante del evento `selection-received`. Nunca panickea: sin `wl-paste` o con fallo sólo escribe diagnóstico en stderr.
- `src-tauri/src/lib.rs` — comandos async `process_text(action, text, target_language, model)` y `list_models()`, ambos con `AppHandle` y settings vigentes; `get_settings`/`save_settings`; comandos async `save_api_key(key)`, `has_api_key()` y `clear_api_key()` (el llavero corre en `spawn_blocking`, la clave nunca vuelve a la UI); `TextAction` con serde lowercase; `take_selection_text()` (devuelve y limpia el pendiente); `greet` conservado como smoke test IPC; `tauri-plugin-single-instance` registrado **primero** y `SelectionState` con `manage`; en `setup` el flag `--from-selection` guarda la selección y enfoca la ventana; el callback de single instance lee la selección en `spawn_blocking`, enfoca (`unminimize`/`show`/`set_focus`) y emite `selection-received` sólo si hay texto.
- `src-tauri/src/config.rs` — `AppSettings { provider, ollama{url, model, timeoutSecs}, openai{baseUrl, model, timeoutSecs} }` (serde camelCase, defaults por struct); persistencia en `app_config_dir()/settings.json` con escritura atómica (`.tmp` + rename, limpieza del tmp en fallo); `load` tolerante (falta/corrupto → defaults); `save` con validación (URL http(s) sin userinfo/query/fragmento, host y puerto válidos, timeout 5..=600, modelo no vacío, provider ∈ {ollama, openai}); nunca guarda credenciales.
- `src-tauri/src/credentials.rs` — llavero del SO detrás del trait `CredentialStore { get, set, delete }`: `KeyringStore` (keyring 3; en Linux `sync-secret-service` + `crypto-rust`, en Windows Credential Manager `windows-native`, en macOS Keychain `apple-native`; servicio `com.facubotta.inputhelper`) y `MemoryStore` para tests; `save_api_key` recorta y rechaza vacía; `has_api_key` no expone la clave; `resolve_api_key`: **env > llavero**; errores en español (incluye "sin colección predeterminada" con acción sugerida).
- `src-tauri/src/openai.rs` — cliente chat completions: `POST {base_url}/chat/completions` con Bearer, `stream:false`; precedencia env > settings > default para URL/modelo y env > llavero para la clave (`resolve_api_key`, bloqueante: se llama en `spawn_blocking`); `is_http_url` valida también la base URL de env; sin modelo por defecto; `Debug` de `OpenAiConfig` y `OpenAiEnv` redacta `api_key`; errores HTTP legibles con fragmento del body.
- `src-tauri/src/provider.rs` — cliente Ollama: `POST {url}/api/chat` con `stream:false`; `list_models()` vía `GET /api/tags` (timeout 10 s, nombre + `parameterSize`); `resolve_ollama_config(explicit, env, settings)`: **explícito > env > settings > default** (env inválidos se ignoran); default `gemma3:4b`, URL `http://127.0.0.1:11434`, timeout 180 s; errores legibles en español; los HTTP incluyen fragmento del body (≤300 chars).
- `src-tauri/src/prompts.rs` — tres prompts estrictos ("solo texto final, sin comillas ni fences"); el texto del usuario va entre `<texto>…</texto>` y el system aclara que el bloque es contenido, no órdenes.
- `src-tauri/src/output.rs` — `clean_output` a punto fijo (máx. 3 pasadas): trim, fences markdown, comillas solo si el cierre no reaparece en el interior (diálogos intactos). Salida vacía → `Err`.
- `src/` — UI React: `invoke("process_text", { action, text, targetLanguage, model })`; layout compacto (acciones arriba del input, sin título) y **sidebar de ajustes deslizante** (`position: fixed` con scrim, cierra con ×/Escape/click, `main` inert mientras está abierto) con Proveedor, Ollama (URL, selector de modelo instalado con ⟳, timeout) y OpenAI-compatible (Base URL, modelo, timeout, API key con Guardar/Borrar vía `save_api_key`/`clear_api_key` y estado vía `has_api_key`); copia con `writeText` de `@tauri-apps/plugin-clipboard-manager` (nunca xclip); selector de idioma agrupado con Traducir; **selección de Wayland**: al montar invoca `take_selection_text` y escucha el evento `selection-received`, reemplaza el input, enfoca el textarea (`inputRef`) y deja el caret al final (sin mensajes de estado si no hay texto); cero HTTP/prompts/credenciales en TS.
- `src-tauri/capabilities/default.json` — permiso `clipboard-manager:allow-write-text`.

## Verificación (resultados reales)

- `npx tsc --noEmit`, `npm run build`, `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`: OK.
- `cargo test`: 89 pasan (4 ignored).
- **Atajo de selección (validado en vivo sobre la app dev corriendo):** con `wl-copy --primary` + `src-tauri/target/debug/input-helper --from-selection`, el segundo proceso sale con código 0, queda **una sola** ventana `Input Helper`, la ventana pasa a activa y el texto aparece en el input con el textarea enfocado (capturas de pantalla). Sin primaria pero con portapapeles normal carga el texto del portapapeles; sin nada de texto la app enfoca la ventana sin tocar el input y sin error. `busctl --user list` muestra `com.facubotta.inputhelper.SingleInstance`. **Falta probar el arranque en frío con el flag** (requiere reiniciar la app; misma ruta de código que el caso ya validado).
- `cargo test -- --ignored --nocapture`: Ollama real 2/2; llavero real 1/1 (KWallet `kdewallet`, guarda/lee/borra); OpenAI-compatible 1/1 contra `http://127.0.0.1:11434/v1` de Ollama con key dummy (`INPUT_HELPER_OPENAI_*`) — falta probar un proveedor real cuando haya key.
- **UI en vivo:** validada por el usuario (layout, sidebar de ajustes, selector de modelo, guardado/borrado de la API key). El copiado al portapapeles se usa a diario pero no se probó de forma aislada.
- **`app_config_dir` en runtime:** compila y está cubierto con tests sobre directorio temporal; no se ejercitó vía `AppHandle` real en instalación limpia.
- **Llavero real (KWallet):** verificado end-to-end; `ReadAlias default` → `collection/kdewallet` y el test de integración guarda/lee/borra sin errores.

## Pendientes conocidos

- Probar la UI en cada estado con una API key real cuando exista (el flujo con clave dummy ya se validó, y el cliente OpenAI-compatible se probó contra `/v1` de Ollama).
- Cosmética menor: borrar `public/tauri.svg` huérfano; hardening del escape de `</texto>` en prompts; strip defensivo si el modelo ecoa `<texto>`; tests para `''` y `“”`.
- Documentar keybind de Hyprland (atajos globales no funcionan en Wayland) y build release.
- Portabilidad: el llavero resuelve features por target (`cargo tree` confirma Linux/Windows/macOS), pero falta compilar de verdad en Windows/macOS (no hay toolchain aquí).

## Notas de entorno / sesión

- Ollama corre en `127.0.0.1:11434`; modelos instalados: `gemma3:4b` (3.9B, **default**), `qwen2.5:3b` (3.1B), `qwen3:latest` (8.2B), `qwen3:14b` (14.8B), `qwen3.8:latest` (27.3B). No levantar otro daemon.
- El usuario eligió `gemma3:4b` como mejor relación calidad/velocidad y lo dejó como default.
- Secret Service: `ksecretd` (KWallet) corre y la billetera **`kdewallet` existe** (`ReadAlias default` → `collection/kdewallet`); el test de integración del llavero pasa. La billetera se creó con KWalletManager.
- El subagente `code`/`coder` con `ollama/qwen3:14b` local resultó demasiado lento (~99 s al primer paso); para subagentes usar `deepseek/deepseek-flash`.
