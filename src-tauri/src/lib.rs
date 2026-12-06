// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
// Públicos para que el test de integración (`tests/ollama_integration.rs`)
// pueda ejercitar el cliente real. La UI sólo usa el comando `process_text`.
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
    action: TextAction,
    text: String,
    target_language: Option<String>,
    model: Option<String>,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("El texto de entrada está vacío.".to_string());
    }

    let (system, user) = prompts::build(&action, &text, target_language.as_deref())?;

    let model = provider::resolve_model(model);
    let client = provider::OllamaClient::from_env()?;
    let raw = client.chat_with_model(&model, &system, &user).await?;

    let cleaned = output::clean_output(&raw);
    if cleaned.trim().is_empty() {
        return Err("La respuesta del modelo quedó vacía.".to_string());
    }

    Ok(cleaned)
}

/// Lista los modelos instalados en Ollama para poblar el selector de la UI.
#[tauri::command]
async fn list_models() -> Result<Vec<provider::ModelInfo>, String> {
    let client = provider::OllamaClient::from_env()?;
    client.list_models().await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![greet, process_text, list_models])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
