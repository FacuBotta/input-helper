// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
// Públicos para que el test de integración (`tests/ollama_integration.rs`)
// pueda ejercitar el cliente real. La UI sólo usa `process_text`,
// `list_models`, `get_settings` y `save_settings`.
pub mod config;
pub mod output;
pub mod prompts;
pub mod provider;

use serde::Deserialize;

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

/// Punto único de entrada del backend de texto: arma el prompt, consulta a
/// Ollama y devuelve el resultado normalizado.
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

    // El modelo explícito (elegido en la UI) gana sobre env y ajustes guardados.
    let settings = config::load(&app);
    let client = provider::OllamaClient::from_settings(model.as_deref(), &settings)?;
    let raw = client.chat(&system, &user).await?;

    let cleaned = output::clean_output(&raw);
    if cleaned.trim().is_empty() {
        return Err("La respuesta del modelo quedó vacía.".to_string());
    }

    Ok(cleaned)
}

/// Lista los modelos instalados en Ollama para poblar el selector de la UI.
#[tauri::command]
async fn list_models(app: tauri::AppHandle) -> Result<Vec<provider::ModelInfo>, String> {
    let settings = config::load(&app);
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            process_text,
            list_models,
            get_settings,
            save_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
