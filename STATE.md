# STATE — input-helper

Resumen vivo de estado y decisiones técnicas. Para límites y convenciones del proyecto, ver `AGENTS.md`.

## Estado actual

- **Incremento 1 (MVP), fase 2a (ajustes persistidos) y fase 2b (OpenAI-compatible + llavero): implementados y aprobados por revisión.**
  - Funcionalidad: pegar texto, **Ortografía** / **Estilo y gramática** / **Traducir** (origen autodetectado, destino elegido: es/en/fr/de/it/pt), elegir modelo instalado en Ollama, panel de **Ajustes** (URL, modelo default, timeout, persistidos en el directorio de config de la app), resultado editable y copia al portapapeles.
  - Commits principales: `a06f93e` (MVP), `b6936a0` (fix B1 + mejoras), `5260dc4` (selector de modelo), `4ecaa96` (settings persistidos + default `gemma3:4b`), `0cb5d26` (endurecimiento de validación y precedencia). Docs: `d9623bd`, `ade2648`. Árbol limpio en `main`, remoto `origin` (GitHub).
- **Fase 2b (proveedor OpenAI-compatible + API key en llavero) implementada:** routing por `settings.provider`, cliente chat completions, y la API key se guarda en el **llavero del SO** (keyring `sync-secret-service` + `crypto-rust`; servicio `com.facubotta.inputhelper`, cuenta `openai`). Comandos `save_api_key`/`has_api_key`/`clear_api_key`; resolución **env `INPUT_HELPER_OPENAI_API_KEY` > llavero**; la clave nunca llega a la UI ni a `settings.json`. Incluye retoques de la revisión 2b1 (mensaje de modelo, `Debug` redactado, validación de base URL de env, texto de barra OpenAI).

## Arquitectura

- `src-tauri/src/lib.rs` — comandos async `process_text(action, text, target_language, model)` y `list_models()`, ambos con `AppHandle` y settings vigentes; `get_settings`/`save_settings`; comandos async `save_api_key(key)`, `has_api_key()` y `clear_api_key()` (el llavero corre en `spawn_blocking`, la clave nunca vuelve a la UI); `TextAction` con serde lowercase; `greet` conservado como smoke test IPC; plugin clipboard-manager registrado.
- `src-tauri/src/config.rs` — `AppSettings { provider, ollama{url, model, timeoutSecs}, openai{baseUrl, model, timeoutSecs} }` (serde camelCase, defaults por struct); persistencia en `app_config_dir()/settings.json` con escritura atómica (`.tmp` + rename, limpieza del tmp en fallo); `load` tolerante (falta/corrupto → defaults); `save` con validación (URL http(s) sin userinfo/query/fragmento, host y puerto válidos, timeout 5..=600, modelo no vacío, provider ∈ {ollama, openai}); nunca guarda credenciales.
- `src-tauri/src/credentials.rs` — llavero del SO detrás del trait `CredentialStore { get, set, delete }`: `KeyringStore` (keyring 3; en Linux `sync-secret-service` + `crypto-rust`, en Windows Credential Manager `windows-native`, en macOS Keychain `apple-native`; servicio `com.facubotta.inputhelper`) y `MemoryStore` para tests; `save_api_key` recorta y rechaza vacía; `has_api_key` no expone la clave; `resolve_api_key`: **env > llavero**; errores en español (incluye "sin colección predeterminada" con acción sugerida).
- `src-tauri/src/openai.rs` — cliente chat completions: `POST {base_url}/chat/completions` con Bearer, `stream:false`; precedencia env > settings > default para URL/modelo y env > llavero para la clave (`resolve_api_key`, bloqueante: se llama en `spawn_blocking`); `is_http_url` valida también la base URL de env; sin modelo por defecto; `Debug` de `OpenAiConfig` y `OpenAiEnv` redacta `api_key`; errores HTTP legibles con fragmento del body.
- `src-tauri/src/provider.rs` — cliente Ollama: `POST {url}/api/chat` con `stream:false`; `list_models()` vía `GET /api/tags` (timeout 10 s, nombre + `parameterSize`); `resolve_ollama_config(explicit, env, settings)`: **explícito > env > settings > default** (env inválidos se ignoran); default `gemma3:4b`, URL `http://127.0.0.1:11434`, timeout 180 s; errores legibles en español; los HTTP incluyen fragmento del body (≤300 chars).
- `src-tauri/src/prompts.rs` — tres prompts estrictos ("solo texto final, sin comillas ni fences"); el texto del usuario va entre `<texto>…</texto>` y el system aclara que el bloque es contenido, no órdenes.
- `src-tauri/src/output.rs` — `clean_output` a punto fijo (máx. 3 pasadas): trim, fences markdown, comillas solo si el cierre no reaparece en el interior (diálogos intactos). Salida vacía → `Err`.
- `src/` — UI React: `invoke("process_text", { action, text, targetLanguage, model })`; layout compacto (acciones arriba del input, sin título) y **sidebar de ajustes deslizante** (`position: fixed` con scrim, cierra con ×/Escape/click, `main` inert mientras está abierto) con Proveedor, Ollama (URL, selector de modelo instalado con ⟳, timeout) y OpenAI-compatible (Base URL, modelo, timeout, API key con Guardar/Borrar vía `save_api_key`/`clear_api_key` y estado vía `has_api_key`); copia con `writeText` de `@tauri-apps/plugin-clipboard-manager` (nunca xclip); selector de idioma agrupado con Traducir; cero HTTP/prompts/credenciales en TS.
- `src-tauri/capabilities/default.json` — permiso `clipboard-manager:allow-write-text`.

## Verificación (resultados reales)

- `npx tsc --noEmit`, `npm run build`, `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`: OK.
- `cargo test`: 84 pasan (4 ignored).
- `cargo test -- --ignored --nocapture`: Ollama real 2/2; OpenAI-compatible 1 skip sin key; el test del llavero real hace **SKIP** en esta máquina porque ksecretd no tiene colección/billetera predeterminada (mensaje legible, sin falsear).
- **UI en vivo:** validada parcialmente por captura (render, selector de modelo); el panel de ajustes, el guardado/borrado de clave y el flujo guardar→recarga no se verificaron en pantalla.
- **`app_config_dir` en runtime:** compila y está cubierto con tests sobre directorio temporal; no se ejercitó vía `AppHandle` real.
- **Llavero real (KWallet):** no se pudo verificar el guardado/lectura end-to-end: no hay billetera/colección `default` creada (`ReadAlias default` → `/`, `Collections` vacío). El código la detecta y muestra una acción concreta; falta crearla en KWallet y repetir.

## Pendientes conocidos

- Probar en vivo el panel de Ajustes (guardar/cancelar, validación de timeout, forzado de selección), el guardado/borrado de la API key en el llavero y el copiado con distintos modelos.
- Crear una billetera en KWallet (o configurar el alias `default`) y correr `cargo test --test keyring_integration -- --ignored --nocapture` para validar el llavero real.
- Cosmética menor: borrar `public/tauri.svg` huérfano; hardening del escape de `</texto>` en prompts; strip defensivo si el modelo ecoa `<texto>`; tests para `''` y `“”`.
- Documentar keybind de Hyprland (atajos globales no funcionan en Wayland) y build release.
- Portabilidad: el llavero resuelve features por target (`cargo tree` confirma Linux/Windows/macOS), pero falta compilar de verdad en Windows/macOS (no hay toolchain aquí).

## Notas de entorno / sesión

- Ollama corre en `127.0.0.1:11434`; modelos instalados: `gemma3:4b` (3.9B, **default**), `qwen2.5:3b` (3.1B), `qwen3:latest` (8.2B), `qwen3:14b` (14.8B), `qwen3.8:latest` (27.3B). No levantar otro daemon.
- El usuario eligió `gemma3:4b` como mejor relación calidad/velocidad y lo dejó como default.
- Secret Service: `ksecretd` (KWallet, `org.kde.secretservicecompat`) corre en la sesión y expone `org.freedesktop.secrets`, pero **no hay colección `default`** (`~/.local/share/kwalletd` vacío, `ReadAlias default` → `/`). Guardar en el llavero falla de forma legible hasta crear/desbloquear una billetera en KWallet. Nota: se activó `ksecretd` manualmente con un ping DBus durante la verificación.
- El subagente `code`/`coder` con `ollama/qwen3:14b` local resultó demasiado lento (~99 s al primer paso); para subagentes usar `deepseek/deepseek-flash`.
