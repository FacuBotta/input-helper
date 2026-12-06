//! Credenciales del SO: la API key de OpenAI-compatible vive en el llavero
//! del SO (Secret Service; en esta máquina KWallet vía `ksecretd`), nunca en
//! `settings.json` ni en la UI.
//!
//! La resolución de la clave efectiva es: env `INPUT_HELPER_OPENAI_API_KEY`
//! (override de desarrollo) > llavero. Sin ninguna de las dos hay un error
//! legible.
//!
//! El acceso al llavero está detrás del trait [`CredentialStore`] para poder
//! testear la lógica (validación, precedencia, borrado) con un almacén en
//! memoria sin tocar el SO.

use std::collections::HashMap;
use std::sync::Mutex;

use keyring::Entry;

/// Servicio (nombre de la aplicación) en el llavero del SO.
pub const SERVICE: &str = "com.facubotta.inputhelper";
/// Cuenta de la API key del proveedor OpenAI-compatible.
pub const OPENAI_ACCOUNT: &str = "openai";

/// Almacén de credenciales abstracto. Los errores son mensajes legibles en
/// español, listos para mostrarse en la UI.
pub trait CredentialStore {
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, key: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// Implementación real sobre el llavero del SO (Secret Service en Linux).
pub struct KeyringStore;

impl KeyringStore {
    fn entry(account: &str) -> Result<Entry, String> {
        Entry::new(SERVICE, account)
            .map_err(|err| format!("No se pudo acceder al llavero del SO: {err}"))
    }
}

/// `dbus-secret-service` devuelve `NoResult` cuando no hay colección con el
/// alias consultado (por ejemplo, KWallet todavía sin billetera creada).
fn is_missing_collection(detail: &str) -> bool {
    detail.contains("no result found")
}

/// Mensaje legible para fallos del llavero. El caso "sin colección
/// predeterminada" se explica con una acción concreta.
fn storage_error(action: &str, detail: &str) -> String {
    if is_missing_collection(detail) {
        return format!(
            "No se pudo {action}: el llavero del SO no tiene una colección predeterminada. \
Abrí KWallet, creá o desbloqueá una billetera y volvé a intentar."
        );
    }
    format!("No se pudo {action}: {detail}")
}

impl CredentialStore for KeyringStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        match Self::entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            // Sin colección predeterminada no hay clave posible: se trata como
            // "no configurada" en vez de romper la consulta de estado.
            Err(err) if is_missing_collection(&err.to_string()) => Ok(None),
            Err(err) => Err(format!(
                "No se pudo leer la API key del llavero del SO: {err}"
            )),
        }
    }

    fn set(&self, account: &str, key: &str) -> Result<(), String> {
        Self::entry(account)?.set_password(key).map_err(|err| {
            storage_error("guardar la API key en el llavero del SO", &err.to_string())
        })
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match Self::entry(account)?.delete_credential() {
            // Borrar algo que no está (o un llavero sin colección) es un éxito
            // idempotente.
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) if is_missing_collection(&err.to_string()) => Ok(()),
            Err(err) => Err(format!(
                "No se pudo borrar la API key del llavero del SO: {err}"
            )),
        }
    }
}

/// Almacén en memoria para tests: mismo contrato que el llavero real sin
/// depender del entorno gráfico.
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<String, String>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, String>>, String> {
        self.entries
            .lock()
            .map_err(|_| "El almacén de credenciales de prueba quedó bloqueado.".to_string())
    }
}

impl CredentialStore for MemoryStore {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self.lock()?.get(account).cloned())
    }

    fn set(&self, account: &str, key: &str) -> Result<(), String> {
        self.lock()?.insert(account.to_string(), key.to_string());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        self.lock()?.remove(account);
        Ok(())
    }
}

/// Guarda la API key (recortada) en la cuenta de OpenAI-compatible. Una clave
/// vacía o en blanco se rechaza antes de tocar el llavero.
pub fn save_api_key(store: &dyn CredentialStore, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("La API key no puede estar vacía.".to_string());
    }
    store.set(OPENAI_ACCOUNT, key)
}

/// Devuelve la API key guardada, si hay. Un valor vacío en el llavero cuenta
/// como ausente (nunca se devuelve una clave en blanco).
pub fn read_api_key(store: &dyn CredentialStore) -> Result<Option<String>, String> {
    let stored = store.get(OPENAI_ACCOUNT)?;
    Ok(stored
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty()))
}

/// Indica si hay una clave configurada sin exponerla.
pub fn has_api_key(store: &dyn CredentialStore) -> Result<bool, String> {
    Ok(read_api_key(store)?.is_some())
}

/// Borra la API key del llavero. Si no había nada, es un éxito idempotente.
pub fn clear_api_key(store: &dyn CredentialStore) -> Result<(), String> {
    store.delete(OPENAI_ACCOUNT)
}

/// Clave efectiva: la env gana como override de desarrollo; si no hay env se
/// consulta el llavero.
pub fn resolve_api_key(
    env_key: Option<&str>,
    store: &dyn CredentialStore,
) -> Result<Option<String>, String> {
    if let Some(key) = env_key.map(str::trim).filter(|key| !key.is_empty()) {
        return Ok(Some(key.to_string()));
    }
    read_api_key(store)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_guarda_lee_y_borra() {
        let store = MemoryStore::new();
        assert_eq!(store.get(OPENAI_ACCOUNT).unwrap(), None);

        store.set(OPENAI_ACCOUNT, "sk-123").unwrap();
        assert_eq!(
            store.get(OPENAI_ACCOUNT).unwrap().as_deref(),
            Some("sk-123")
        );

        store.delete(OPENAI_ACCOUNT).unwrap();
        assert_eq!(store.get(OPENAI_ACCOUNT).unwrap(), None);
        // Borrar de nuevo no falla.
        store.delete(OPENAI_ACCOUNT).unwrap();
    }

    #[test]
    fn save_recorta_la_clave() {
        let store = MemoryStore::new();
        save_api_key(&store, "  sk-abc  ").expect("guarda");
        assert_eq!(
            store.get(OPENAI_ACCOUNT).unwrap().as_deref(),
            Some("sk-abc")
        );
    }

    #[test]
    fn save_rechaza_clave_vacia_o_en_blanco() {
        let store = MemoryStore::new();
        for key in ["", "   ", "\n\t"] {
            let err = save_api_key(&store, key).unwrap_err();
            assert!(err.contains("vacía"), "error inesperado: {err}");
            assert_eq!(store.get(OPENAI_ACCOUNT).unwrap(), None);
        }
    }

    #[test]
    fn has_api_key_refleja_el_estado_sin_exponer_la_clave() {
        let store = MemoryStore::new();
        assert!(!has_api_key(&store).unwrap());

        save_api_key(&store, "sk-secreta").unwrap();
        assert!(has_api_key(&store).unwrap());

        clear_api_key(&store).unwrap();
        assert!(!has_api_key(&store).unwrap());
    }

    #[test]
    fn read_ignora_valor_vacio_en_el_llavero() {
        let store = MemoryStore::new();
        store.set(OPENAI_ACCOUNT, "   ").unwrap();
        assert_eq!(read_api_key(&store).unwrap(), None);
        assert!(!has_api_key(&store).unwrap());
    }

    #[test]
    fn env_gana_sobre_llavero() {
        let store = MemoryStore::new();
        save_api_key(&store, "sk-keyring").unwrap();

        let key = resolve_api_key(Some("  sk-env  "), &store).unwrap();
        assert_eq!(key.as_deref(), Some("sk-env"));
        // La clave del llavero no se tocó.
        assert_eq!(
            store.get(OPENAI_ACCOUNT).unwrap().as_deref(),
            Some("sk-keyring")
        );
    }

    #[test]
    fn sin_env_usa_llavero() {
        let store = MemoryStore::new();
        save_api_key(&store, "sk-keyring").unwrap();

        assert_eq!(
            resolve_api_key(None, &store).unwrap().as_deref(),
            Some("sk-keyring")
        );
    }

    #[test]
    fn env_vacia_cae_al_llavero() {
        let store = MemoryStore::new();
        save_api_key(&store, "sk-keyring").unwrap();

        for env in [Some(""), Some("   ")] {
            assert_eq!(
                resolve_api_key(env, &store).unwrap().as_deref(),
                Some("sk-keyring"),
                "env {env:?} debía ignorarse"
            );
        }
    }

    #[test]
    fn sin_env_ni_llavero_no_hay_clave() {
        let store = MemoryStore::new();
        assert_eq!(resolve_api_key(None, &store).unwrap(), None);
        assert_eq!(resolve_api_key(Some("  "), &store).unwrap(), None);
    }
}
