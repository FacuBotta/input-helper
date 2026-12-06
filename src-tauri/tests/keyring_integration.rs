//! Test de integración contra el llavero real del SO (Secret Service).
//!
//! Está `#[ignore]` porque depende del entorno gráfico y puede desbloquear
//! KWallet. Usa una cuenta de prueba dedicada y la borra al final. Si el
//! llavero no está disponible, se reporta como SKIP (no se falsea el
//! resultado). Se ejecuta con:
//!
//! ```sh
//! cd src-tauri && cargo test -- --ignored --nocapture
//! ```

use input_helper_lib::credentials::{CredentialStore, KeyringStore};

const TEST_ACCOUNT: &str = "input-helper-selftest";

/// Errores de entorno esperados: no hay colección predeterminada o el servicio
/// no está disponible. Cualquier otro error cuenta como fallo real del test.
fn entorno_sin_llavero(err: &str) -> bool {
    [
        "no result found",
        "colección predeterminada",
        "platform secure storage",
        "not provided by any .service files",
        "ServiceUnknown",
    ]
    .iter()
    .any(|needle| err.contains(needle))
}

#[test]
#[ignore = "usa el llavero real del SO; puede pedir desbloqueo de KWallet"]
fn llavero_real_guarda_lee_y_borra() {
    let store = KeyringStore;

    if let Err(err) = store.set(TEST_ACCOUNT, "clave-de-prueba") {
        if entorno_sin_llavero(&err) {
            eprintln!("SKIP: {err}");
            return;
        }
        panic!("falló el guardado en el llavero: {err}");
    }

    let read = store.get(TEST_ACCOUNT);
    let deleted = store.delete(TEST_ACCOUNT);

    match read {
        Ok(Some(value)) => {
            println!("llavero: lectura OK ({} caracteres)", value.len());
            assert_eq!(value, "clave-de-prueba", "el llavero devolvió otra clave");
        }
        Ok(None) => panic!("el llavero aceptó la escritura pero no devolvió la clave"),
        Err(err) if entorno_sin_llavero(&err) => {
            eprintln!("SKIP: {err}");
            return;
        }
        Err(err) => panic!("falló la lectura del llavero: {err}"),
    }

    match deleted {
        Ok(()) => println!("llavero: borrado OK"),
        Err(err) => eprintln!("ADVERTENCIA: no se pudo borrar la cuenta de prueba: {err}"),
    }
}
