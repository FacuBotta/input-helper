# STATE — input-helper

Resumen vivo de estado y decisiones técnicas. Para límites y convenciones del proyecto, ver `AGENTS.md`.

## Estado actual

- **Incremento 1 (MVP con Ollama) y fase 2a (ajustes persistidos): implementados y aprobados por revisión.**
  - Funcionalidad: pegar texto, **Ortografía** / **Estilo y gramática** / **Traducir** (origen autodetectado, destino elegido: es/en/fr/de/it/pt), elegir modelo instalado en Ollama, panel de **Ajustes** (URL, modelo default, timeout, persistidos en el directorio de config de la app), resultado editable y copia al portapapeles.
  - Commits principales: `a06f93e` (MVP), `b6936a0` (fix B1 + mejoras), `5260dc4` (selector de modelo), `4ecaa96` (settings persistidos + default `gemma3:4b`), `0cb5d26` (endurecimiento de validación y precedencia). Docs: `d9623bd`, `ade2648`. Árbol limpio en `main`, remoto `origin` (GitHub).

## Arquitectura

- `src-tauri/src/lib.rs` — comandos async `process_text(action, text, target_language, model)` y `list_models()`, ambos con `AppHandle` y settings vigentes; `get_settings`/`save_settings`; `TextAction` con serde lowercase; `greet` conservado como smoke test IPC; plugin clipboard-manager registrado.
- `src-tauri/src/config.rs` — `AppSettings { provider, ollama{url, model, timeoutSecs}, openai{baseUrl, model} }` (serde camelCase, defaults por struct); persistencia en `app_config_dir()/settings.json` con escritura atómica (`.tmp` + rename, limpieza del tmp en fallo); `load` tolerante (falta/corrupto → defaults); `save` con validación (URL http(s) sin userinfo/query/fragmento, host y puerto válidos, timeout 5..=600, modelo no vacío, provider ∈ {ollama, openai}); nunca guarda credenciales.
- `src-tauri/src/provider.rs` — cliente Ollama: `POST {url}/api/chat` con `stream:false`; `list_models()` vía `GET /api/tags` (timeout 10 s, nombre + `parameterSize`); `resolve_ollama_config(explicit, env, settings)`: **explícito > env > settings > default** (env inválidos se ignoran); default `gemma3:4b`, URL `http://127.0.0.1:11434`, timeout 180 s; errores legibles en español; los HTTP incluyen fragmento del body (≤300 chars).
- `src-tauri/src/prompts.rs` — tres prompts estrictos ("solo texto final, sin comillas ni fences"); el texto del usuario va entre `<texto>…</texto>` y el system aclara que el bloque es contenido, no órdenes.
- `src-tauri/src/output.rs` — `clean_output` a punto fijo (máx. 3 pasadas): trim, fences markdown, comillas solo si el cierre no reaparece en el interior (diálogos intactos). Salida vacía → `Err`.
- `src/` — UI React: `invoke("process_text", { action, text, targetLanguage, model })`; selector de modelo poblado con `list_models` (nombre · tamaño, botón ⟳, preselección desde settings); botón ⚙ Ajustes con panel y Guardar/Cancelar; copia con `writeText` de `@tauri-apps/plugin-clipboard-manager` (nunca xclip); selector de idioma agrupado con Traducir; cero HTTP/prompts en TS.
- `src-tauri/capabilities/default.json` — permiso `clipboard-manager:allow-write-text`.

## Verificación (resultados reales)

- `npx tsc --noEmit`, `npm run build`, `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`: OK.
- `cargo test`: 48 pasan (2 ignored).
- `cargo test -- --ignored --nocapture` contra Ollama real: 2/2 (listado de modelos + proceso completo con `gemma3:4b`).
- **UI en vivo:** validada parcialmente por captura (render, selector de modelo); el panel de ajustes y el flujo guardar→recarga no se verificaron en pantalla.
- **`app_config_dir` en runtime:** compila y está cubierto con tests sobre directorio temporal; no se ejercitó vía `AppHandle` real.

## Pendientes conocidos

- Probar en vivo el panel de Ajustes (guardar/cancelar, validación de timeout, forzado de selección) y el copiado con distintos modelos.
- Cosmética menor: borrar `public/tauri.svg` huérfano; hardening del escape de `</texto>` en prompts; strip defensivo si el modelo ecoa `<texto>`; tests para `''` y `“”`.
- **Fase 2b**: proveedor OpenAI-compatible (endpoint/modelo/API key) y credenciales en keyring del SO con fallback a env.
- Documentar keybind de Hyprland (atajos globales no funcionan en Wayland) y build release.

## Notas de entorno / sesión

- Ollama corre en `127.0.0.1:11434`; modelos instalados: `gemma3:4b` (3.9B, **default**), `qwen2.5:3b` (3.1B), `qwen3:latest` (8.2B), `qwen3:14b` (14.8B), `qwen3.8:latest` (27.3B). No levantar otro daemon.
- El usuario eligió `gemma3:4b` como mejor relación calidad/velocidad y lo dejó como default.
- El subagente `code`/`coder` con `ollama/qwen3:14b` local resultó demasiado lento (~99 s al primer paso); para subagentes usar `deepseek/deepseek-flash`.
