//! Test de integración contra un Ollama real.
//!
//! Está `#[ignore]` porque depende del entorno (daemon corriendo y modelo
//! descargado). Se ejecuta con:
//!
//! ```sh
//! cd src-tauri && cargo test -- --ignored
//! ```

use input_helper_lib::output::clean_output;
use input_helper_lib::prompts;
use input_helper_lib::provider::OllamaClient;

#[test]
#[ignore = "requiere Ollama real en INPUT_HELPER_OLLAMA_URL con el modelo configurado"]
fn ollama_real_devuelve_texto_no_vacio() {
    let client = OllamaClient::from_env().expect("no se pudo crear el cliente de Ollama");
    println!(
        "Ollama: {} (modelo {}, timeout {} s)",
        client.config().url,
        client.config().model,
        client.config().timeout.as_secs()
    );

    let (system, user) = prompts::orthography("ola komo estas hoi");

    let result = tauri::async_runtime::block_on(client.chat(&system, &user));

    let raw = match result {
        Ok(raw) => raw,
        Err(err) if err.contains("no está disponible") => {
            // El daemon no está arriba: no maquillamos el resultado, se reporta como skip.
            eprintln!("SKIP: {err}");
            return;
        }
        Err(err) => panic!("falló la consulta a Ollama: {err}"),
    };

    let cleaned = clean_output(&raw);
    println!("respuesta cruda: {raw:?}");
    println!("respuesta limpia: {cleaned:?}");
    assert!(
        !cleaned.trim().is_empty(),
        "Ollama devolvió contenido vacío tras clean_output"
    );
}

#[test]
#[ignore = "requiere Ollama real en INPUT_HELPER_OLLAMA_URL con modelos instalados"]
fn ollama_real_lista_modelos() {
    let client = OllamaClient::from_env().expect("no se pudo crear el cliente de Ollama");
    println!(
        "Ollama: {} (timeout de listado 10 s)",
        client.config().url
    );

    let result = tauri::async_runtime::block_on(client.list_models());

    let models = match result {
        Ok(models) => models,
        Err(err) if err.contains("no está disponible") => {
            eprintln!("SKIP: {err}");
            return;
        }
        Err(err) => panic!("falló el listado de modelos de Ollama: {err}"),
    };

    println!("modelos instalados: {models:#?}");
    assert!(
        !models.is_empty(),
        "Ollama no devolvió ningún modelo instalado en /api/tags"
    );
}
