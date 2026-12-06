//! Test de integración contra un endpoint OpenAI-compatible real.
//!
//! Está `#[ignore]` porque depende del entorno: credencial y endpoint
//! accesibles. Sin `INPUT_HELPER_OPENAI_API_KEY` el test se saltea con un
//! mensaje (no falla). Se ejecuta con:
//!
//! ```sh
//! cd src-tauri && cargo test -- --ignored --nocapture
//! ```
//!
//! Variables: `INPUT_HELPER_OPENAI_API_KEY` (obligatoria),
//! `INPUT_HELPER_OPENAI_BASE_URL` (default `https://api.openai.com/v1`) y
//! `INPUT_HELPER_OPENAI_MODEL` (obligatoria).

use input_helper_lib::openai::OpenAiClient;
use input_helper_lib::output::clean_output;
use input_helper_lib::prompts;

#[test]
#[ignore = "requiere INPUT_HELPER_OPENAI_API_KEY y un endpoint OpenAI-compatible real"]
fn openai_real_devuelve_texto_no_vacio() {
    let client = match OpenAiClient::from_env() {
        Ok(client) => client,
        Err(err) => {
            eprintln!("SKIP: {err}");
            return;
        }
    };

    println!(
        "OpenAI-compatible: {} (modelo {}, timeout {} s)",
        client.config().base_url,
        client.config().model,
        client.config().timeout.as_secs()
    );

    let (system, user) = prompts::orthography("ola komo estas hoi");

    let result = tauri::async_runtime::block_on(client.chat(&system, &user));

    let raw = match result {
        Ok(raw) => raw,
        Err(err)
            if err.contains("no está disponible")
                || err.contains("no respondió")
                || err.contains("API key inválida") =>
        {
            // Entorno sin endpoint/credencial válida: se reporta como skip.
            eprintln!("SKIP: {err}");
            return;
        }
        Err(err) => panic!("falló la consulta a OpenAI-compatible: {err}"),
    };

    let cleaned = clean_output(&raw);
    println!("respuesta cruda: {raw:?}");
    println!("respuesta limpia: {cleaned:?}");
    assert!(
        !cleaned.trim().is_empty(),
        "OpenAI-compatible devolvió contenido vacío tras clean_output"
    );
}
