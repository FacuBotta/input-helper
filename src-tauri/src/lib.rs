// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
// Públicos para que los tests de integración (`tests/*.rs`) puedan ejercitar
// el cliente real. La UI sólo usa `process_text`, `list_models`,
// `get_settings`, `save_settings`, `save_api_key`, `has_api_key`,
// `clear_api_key` y `take_selection_text`.
pub mod config;
pub mod credentials;
pub mod openai;
pub mod output;
pub mod prompts;
pub mod provider;
pub mod selection;

use serde::Deserialize;
use tauri::{Emitter, Manager};

/// Argumento del keybind de Hyprland: al arrancar con él se carga en el input
/// la selección actual de Wayland.
const FROM_SELECTION_FLAG: &str = "--from-selection";

/// Proveedor efectivo según `settings.provider`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    Ollama,
    OpenAi,
}

/// Routing puro de proveedor: normaliza mayúsculas/espacios y rechaza valores
/// desconocidos (un `settings.json` editado a mano no explota con un panic).
pub fn provider_kind(provider: &str) -> Result<ProviderKind, String> {
    match provider.trim().to_lowercase().as_str() {
        "ollama" => Ok(ProviderKind::Ollama),
        "openai" => Ok(ProviderKind::OpenAi),
        other => Err(format!(
            "Proveedor inválido en los ajustes: «{other}». Valores admitidos: ollama, openai."
        )),
    }
}

/// Acciones que la UI puede pedir. La UI envía `"orthography"`, `"style"` o
/// `"translate"`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAction {
    Orthography,
    Style,
    Translate,
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

/// Punto único de entrada del backend de texto: arma el prompt, consulta el
/// proveedor configurado (Ollama u OpenAI-compatible) y devuelve el resultado
/// normalizado.
#[tauri::command]
async fn process_text(
    app: tauri::AppHandle,
    action: TextAction,
    text: String,
    target_language: Option<String>,
    model: Option<String>,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("El texto de entrada está vacío.".to_string());
    }

    let (system, user) = prompts::build(&action, &text, target_language.as_deref())?;

    let settings = config::load(&app);
    // `model` es la selección de la UI y sólo aplica a Ollama: el modelo del
    // endpoint OpenAI-compatible sale de env > settings.
    let raw = match provider_kind(&settings.provider)? {
        ProviderKind::Ollama => {
            // El modelo explícito (elegido en la UI) gana sobre env y ajustes.
            let client = provider::OllamaClient::from_settings(model.as_deref(), &settings)?;
            client.chat(&system, &user).await?
        }
        ProviderKind::OpenAi => {
            // La lectura del llavero puede bloquear (p. ej. KWallet pide
            // desbloqueo): se resuelve fuera del hilo del runtime async y el
            // cliente recibe la key ya resuelta (env > llavero).
            let api_key = tauri::async_runtime::spawn_blocking(openai::resolve_api_key)
                .await
                .map_err(|err| format!("Error interno al resolver la API key: {err}"))??;
            let client = openai::OpenAiClient::from_settings(&settings, api_key.as_deref())?;
            client.chat(&system, &user).await?
        }
    };

    let cleaned = output::clean_output(&raw);
    if cleaned.trim().is_empty() {
        return Err("La respuesta del modelo quedó vacía.".to_string());
    }

    Ok(cleaned)
}

/// Lista los modelos instalados en Ollama para poblar el selector de la UI.
/// Con provider=openai devuelve un error claro: el endpoint compatible no
/// expone un catálogo equivalente y la UI no llama a este comando en ese modo.
#[tauri::command]
async fn list_models(app: tauri::AppHandle) -> Result<Vec<provider::ModelInfo>, String> {
    let settings = config::load(&app);
    if provider_kind(&settings.provider)? != ProviderKind::Ollama {
        return Err("El listado de modelos solo está disponible con Ollama.".to_string());
    }
    let client = provider::OllamaClient::from_settings(None, &settings)?;
    client.list_models().await
}

/// Devuelve los ajustes guardados (o los defaults si no hay archivo válido).
#[tauri::command]
fn get_settings(app: tauri::AppHandle) -> Result<config::AppSettings, String> {
    Ok(config::load(&app))
}

/// Valida y persiste los ajustes. La UI recibe un error legible si algo no
/// cumple las reglas (URL, timeout, modelo vacío, proveedor desconocido).
#[tauri::command]
fn save_settings(app: tauri::AppHandle, settings: config::AppSettings) -> Result<(), String> {
    config::save(&app, &settings)
}

/// Guarda la API key de OpenAI-compatible en el llavero del SO (recortada; una
/// clave vacía se rechaza sin tocar el llavero). La clave nunca vuelve a la UI.
#[tauri::command]
async fn save_api_key(key: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        credentials::save_api_key(&credentials::KeyringStore, &key)
    })
    .await
    .map_err(|err| format!("Error interno al guardar la API key: {err}"))?
}

/// Indica si hay una API key en el llavero sin revelarla.
#[tauri::command]
async fn has_api_key() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(|| credentials::has_api_key(&credentials::KeyringStore))
        .await
        .map_err(|err| format!("Error interno al consultar la API key: {err}"))?
}

/// Borra la API key del llavero del SO (idempotente).
#[tauri::command]
async fn clear_api_key() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| credentials::clear_api_key(&credentials::KeyringStore))
        .await
        .map_err(|err| format!("Error interno al borrar la API key: {err}"))?
}

/// Devuelve y limpia el texto leído de la selección (si hay). La UI lo invoca al
/// montar y cada vez que recibe `selection-received`.
#[tauri::command]
fn take_selection_text(state: tauri::State<'_, selection::SelectionState>) -> Option<String> {
    state.take()
}

/// Trae la ventana principal al frente (desminimiza, muestra y enfoca). En
/// Wayland el tamaño/posición los decide el compositor: ver reglas de Hyprland
/// en el README.
fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Guarda el texto pendiente y avisa a la UI. Sin texto no hay evento: el input
/// conserva lo que tenía.
fn publish_selection(app: &tauri::AppHandle, text: Option<String>) {
    let Some(text) = text else {
        return;
    };
    app.state::<selection::SelectionState>().set(text);
    if let Err(err) = app.emit(selection::SELECTION_EVENT, ()) {
        eprintln!(
            "input-helper: no se pudo emitir {}: {err}",
            selection::SELECTION_EVENT
        );
    }
}

/// Lee la selección actual y la deja pendiente para la UI.
fn deliver_selection(app: &tauri::AppHandle) {
    publish_selection(app, selection::read_selection());
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Debe ser el primer plugin: si ya hay una instancia, ésta recibe el
        // evento (y sus argumentos) y el segundo proceso termina sin abrir
        // otra ventana.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            // La lectura puede bloquear (espera al compositor) y el foco debe
            // ocurrir después: se hace fuera del hilo principal.
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let text = selection::read_selection();
                focus_main_window(&app);
                publish_selection(&app, text);
            });
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(selection::SelectionState::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            process_text,
            list_models,
            get_settings,
            save_settings,
            save_api_key,
            has_api_key,
            clear_api_key,
            take_selection_text
        ])
        .setup(|app| {
            // Primer arranque con el keybind: la selección queda pendiente para
            // que la UI la tome al montar.
            if std::env::args().any(|arg| arg == FROM_SELECTION_FLAG) {
                deliver_selection(app.handle());
                focus_main_window(app.handle());
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_kind_mapea_ollama_y_openai() {
        assert_eq!(provider_kind("ollama").unwrap(), ProviderKind::Ollama);
        assert_eq!(provider_kind("openai").unwrap(), ProviderKind::OpenAi);
    }

    #[test]
    fn provider_kind_normaliza_espacios_y_mayusculas() {
        assert_eq!(provider_kind("  Ollama  ").unwrap(), ProviderKind::Ollama);
        assert_eq!(provider_kind("OpenAI").unwrap(), ProviderKind::OpenAi);
    }

    #[test]
    fn provider_kind_rechaza_desconocidos() {
        for provider in ["", "anthropic", "open-ai"] {
            let err = provider_kind(provider).unwrap_err();
            assert!(
                err.contains("Proveedor inválido"),
                "error inesperado: {err}"
            );
        }
    }
}
