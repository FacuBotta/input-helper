# STATE — input-helper

Resumen vivo de estado y decisiones técnicas. Para límites y convenciones del proyecto, ver `AGENTS.md`.

## Estado actual

- **Incremento 1 (MVP con Ollama): implementado y aprobado por revisión.** Commit `5260dc4` agrega el selector de modelo en la UI.
  - Commits: `a06f93e` (feat MVP), `b6936a0` (corrección B1 + mejoras), `d9623bd` (STATE.md) y `5260dc4` (selector de modelo Ollama). Árbol limpio en `main`.
  - Funcionalidad: pegar texto, **Ortografía** / **Estilo y gramática** / **Traducir** (origen autodetectado, destino elegido: es/en/fr/de/it/pt), elegir modelo instalado en Ollama, resultado editable y copia al portapapeles.

## Arquitectura

- `src-tauri/src/lib.rs` — comandos async `process_text(action, text, target_language, model)` y `list_models()`; `TextAction` con serde lowercase; `greet` conservado como smoke test IPC; plugin clipboard-manager registrado.
- `src-tauri/src/provider.rs` — cliente Ollama: `POST {url}/api/chat` con `stream:false`; timeout 180 s; overrides por env `INPUT_HELPER_OLLAMA_URL` (default `http://127.0.0.1:11434`), `INPUT_HELPER_OLLAMA_MODEL` (default `qwen3.8:latest`), `INPUT_HELPER_OLLAMA_TIMEOUT_SECS`; `list_models()` vía `GET /api/tags` (timeout 10 s, devuelve nombre + `parameterSize`); `resolve_model` (modelo pedido o default); errores legibles en español; los errores HTTP incluyen un fragmento del body (≤300 chars).
- `src-tauri/src/prompts.rs` — tres prompts estrictos con contrato "solo texto final, sin comillas ni fences"; el texto del usuario va entre `<texto>…</texto>` y el system aclara que el bloque es contenido, no órdenes.
- `src-tauri/src/output.rs` — `clean_output` a punto fijo (máx. 3 pasadas): trim, fences markdown, comillas solo si el cierre no reaparece en el interior (diálogos intactos). Salida vacía → `Err`.
- `src/` — UI React: `invoke("process_text", { action, text, targetLanguage, model })`; selector de modelo poblado con `list_models` (nombre · tamaño, botón ⟳ de recarga, preselección por default); copia con `writeText` de `@tauri-apps/plugin-clipboard-manager` (nunca xclip); selector de idioma agrupado con el botón Traducir; cero HTTP/prompts en TS.
- `src-tauri/capabilities/default.json` — permiso `clipboard-manager:allow-write-text`.

## Verificación (resultados reales)

- `npx tsc --noEmit`, `npm run build`, `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`: OK.
- `cargo test`: 31 pasan (2 ignored).
- `cargo test -- --ignored --nocapture` contra Ollama real: 2/2 (listado de modelos + proceso completo), ~23–48 s.
- **UI en vivo:** validada parcialmente (render inicial y selector por captura de pantalla); flujo completo de acciones/copiado probado por el usuario pero sin verificación automatizada.

## Pendientes conocidos

- Probar la UI real en cada estado (procesando, errores, copiado) con distintos modelos, en Wayland.
- Cosmética menor de revisión: borrar `public/tauri.svg` huérfano; hardening del escape de `</texto>` en prompts; strip defensivo si el modelo ecoa `<texto>`; `aria-label` del selector; tests para `''` y `“”`.
- **Incremento 2**: form de ajustes + config en el directorio de la app (persistir modelo y endpoint) + proveedores adicionales con credenciales en keyring/env.
- Documentar keybind de Hyprland (atajos globales no funcionan en Wayland) y build release.

## Notas de entorno / sesión

- Ollama corre en `127.0.0.1:11434`; modelos instalados: `qwen3.8:latest` (27.3B, default), `qwen3:14b` (14.8B), `qwen3:latest` (8.2B), `gemma3:4b` (3.9B), `qwen2.5:3b` (3.1B). No levantar otro daemon.
- El subagente `code` con `ollama/qwen3:14b` local resultó demasiado lento (~99 s al primer paso); para subagentes usar `deepseek/deepseek-flash`.
