//! Ajustes no secretos de la aplicación, persistidos en el directorio de
//! configuración de la app.
//!
//! El archivo es `settings.json` dentro de `app_config_dir()`. Nunca guarda
//! credenciales: las claves de proveedores viven en el keyring del SO o en el
//! entorno (ver `AGENTS.md`).
//!
//! Contrato del JSON (camelCase, para que la UI lo consuma tal cual):
//!
//! ```json
//! {
//!   "provider": "ollama",
//!   "ollama": { "url": "http://127.0.0.1:11434", "model": "gemma3:4b", "timeoutSecs": 180 },
//!   "openai": { "baseUrl": "https://api.openai.com/v1", "model": "", "timeoutSecs": 120 }
//! }
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::Manager;

pub const DEFAULT_PROVIDER: &str = "ollama";
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_OLLAMA_MODEL: &str = "gemma3:4b";
pub const DEFAULT_TIMEOUT_SECS: u64 = 180;
pub const MIN_TIMEOUT_SECS: u64 = 5;
pub const MAX_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const DEFAULT_OPENAI_TIMEOUT_SECS: u64 = 120;

const SETTINGS_FILE: &str = "settings.json";
const PROVIDERS: [&str; 2] = ["ollama", "openai"];

/// Ajustes del proveedor Ollama (no secretos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OllamaSettings {
    pub url: String,
    pub model: String,
    pub timeout_secs: u64,
}

impl Default for OllamaSettings {
    fn default() -> Self {
        Self {
            url: DEFAULT_OLLAMA_URL.to_string(),
            model: DEFAULT_OLLAMA_MODEL.to_string(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }
}

/// Ajustes del proveedor OpenAI (la API key no se guarda acá).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenAISettings {
    pub base_url: String,
    pub model: String,
    pub timeout_secs: u64,
}

impl Default for OpenAISettings {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_OPENAI_BASE_URL.to_string(),
            model: String::new(),
            timeout_secs: DEFAULT_OPENAI_TIMEOUT_SECS,
        }
    }
}

/// Ajustes completos de la app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub provider: String,
    pub ollama: OllamaSettings,
    pub openai: OpenAISettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            provider: DEFAULT_PROVIDER.to_string(),
            ollama: OllamaSettings::default(),
            openai: OpenAISettings::default(),
        }
    }
}

/// Ruta del archivo de ajustes dentro del directorio de configuración.
pub fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|err| format!("No se pudo resolver el directorio de configuración: {err}"))?;
    Ok(dir.join(SETTINGS_FILE))
}

/// Carga los ajustes guardados. Sin archivo o con JSON inválido devuelve los
/// defaults: la app arranca igual. No valida el contenido (eso ocurre al
/// guardar, en [`validate`]): un archivo editado a mano se usa tal cual y la
/// resolución de configuración normaliza lo que necesita.
pub fn load(app: &tauri::AppHandle) -> AppSettings {
    let Ok(path) = settings_path(app) else {
        return AppSettings::default();
    };
    match fs::read_to_string(&path) {
        Ok(raw) => parse_settings(&raw),
        Err(_) => AppSettings::default(),
    }
}

/// Valida y persiste los ajustes de forma atómica.
pub fn save(app: &tauri::AppHandle, settings: &AppSettings) -> Result<(), String> {
    validate(settings)?;
    let raw = serialize_settings(settings)?;
    let path = settings_path(app)?;
    write_atomic(&path, &raw)
}

/// (De)serialización pura: cualquier JSON inválido o incompleto cae a los
/// defaults campo por campo (`#[serde(default)]`).
pub fn parse_settings(raw: &str) -> AppSettings {
    serde_json::from_str(raw).unwrap_or_default()
}

pub fn serialize_settings(settings: &AppSettings) -> Result<String, String> {
    serde_json::to_string_pretty(settings)
        .map_err(|err| format!("No se pudieron serializar los ajustes: {err}"))
}

/// Reglas de validación antes de guardar. Todos los mensajes en español.
pub fn validate(settings: &AppSettings) -> Result<(), String> {
    let provider = settings.provider.trim().to_lowercase();
    if !PROVIDERS.contains(&provider.as_str()) {
        return Err(format!(
            "Proveedor inválido: «{}». Valores admitidos: {}.",
            settings.provider.trim(),
            PROVIDERS.join(", ")
        ));
    }

    validate_http_url("La URL de Ollama", &settings.ollama.url)?;

    if settings.ollama.model.trim().is_empty() {
        return Err("El modelo de Ollama no puede estar vacío.".to_string());
    }

    if !(MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&settings.ollama.timeout_secs) {
        return Err(format!(
            "El timeout de Ollama debe estar entre {MIN_TIMEOUT_SECS} y {MAX_TIMEOUT_SECS} segundos (recibido {}).",
            settings.ollama.timeout_secs
        ));
    }

    validate_http_url("La base URL de OpenAI", &settings.openai.base_url)?;

    // El proveedor OpenAI-compatible necesita modelo explícito: no hay un
    // modelo por defecto razonable que sirva para cualquier endpoint.
    if provider == "openai" {
        if settings.openai.model.trim().is_empty() {
            return Err(
                "El modelo de OpenAI-compatible no puede estar vacío: configuralo en Ajustes."
                    .to_string(),
            );
        }
        if !(MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&settings.openai.timeout_secs) {
            return Err(format!(
                "El timeout de OpenAI-compatible debe estar entre {MIN_TIMEOUT_SECS} y {MAX_TIMEOUT_SECS} segundos (recibido {}).",
                settings.openai.timeout_secs
            ));
        }
    }

    Ok(())
}

fn validate_http_url(label: &str, value: &str) -> Result<(), String> {
    if is_http_url(value) {
        Ok(())
    } else {
        Err(format!(
            "{label} no es válida: «{}». Debe empezar con http:// o https:// y tener un host.",
            value.trim()
        ))
    }
}

/// Chequeo liviano de URL http(s) sin agregar dependencias: esquema http/https,
/// host no vacío, sin espacios, sin userinfo (un token nunca va en
/// `settings.json`), sin query ni fragmento, y puerto (si lo hay) en 1..=65535.
pub fn is_http_url(value: &str) -> bool {
    let value = value.trim();
    let rest = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"));
    let Some(rest) = rest else {
        return false;
    };
    if rest.is_empty() || rest.contains(char::is_whitespace) || rest.contains('@') {
        return false;
    }
    if rest.contains('?') || rest.contains('#') {
        return false;
    }

    let authority = rest.split('/').next().unwrap_or_default();
    let (valid_host, port) = if let Some(inner) = authority.strip_prefix('[') {
        // IPv6 entre corchetes: `http://[::1]:11434`.
        let Some((host, remainder)) = inner.split_once(']') else {
            return false;
        };
        let host_ok = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '.'));
        let port = match remainder {
            "" => None,
            other => match other.strip_prefix(':') {
                Some(port) => Some(port),
                None => return false,
            },
        };
        (host_ok, port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (is_valid_host(host), Some(port)),
            None => (is_valid_host(authority), None),
        }
    };

    if !valid_host {
        return false;
    }

    match port {
        None => true,
        Some(port) => port.parse::<u16>().is_ok_and(|port| port > 0),
    }
}

/// Host "simple": letras, dígitos, guiones, puntos y guiones bajos. Excluye
/// hosts vacíos y cualquier separador raro.
fn is_valid_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// Escritura atómica: se escribe un temporal en el mismo directorio y se
/// renombra encima del archivo final, así un corte no deja JSON a medias.
fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let dir = path.parent().ok_or_else(|| {
        format!(
            "Ruta de ajustes inválida: {} no tiene directorio padre.",
            path.display()
        )
    })?;

    fs::create_dir_all(dir).map_err(|err| {
        format!(
            "No se pudo crear el directorio de configuración {}: {err}",
            dir.display()
        )
    })?;

    let mut tmp = path.to_path_buf();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(SETTINGS_FILE);
    tmp.set_file_name(format!("{file_name}.tmp"));

    if let Err(err) = fs::write(&tmp, contents) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "No se pudo escribir el archivo temporal de ajustes {}: {err}",
            tmp.display()
        ));
    }

    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!(
            "No se pudo reemplazar el archivo de ajustes {}: {err}",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_esperados() {
        let settings = AppSettings::default();
        assert_eq!(settings.provider, "ollama");
        assert_eq!(settings.ollama.url, "http://127.0.0.1:11434");
        assert_eq!(settings.ollama.model, "gemma3:4b");
        assert_eq!(settings.ollama.timeout_secs, 180);
        assert_eq!(settings.openai.base_url, "https://api.openai.com/v1");
        assert!(settings.openai.model.is_empty());
        assert_eq!(settings.openai.timeout_secs, 120);
        assert_eq!(DEFAULT_OPENAI_TIMEOUT_SECS, 120);
    }

    #[test]
    fn round_trip_serde_en_camel_case() {
        let settings = AppSettings {
            provider: "openai".to_string(),
            ollama: OllamaSettings {
                url: "http://localhost:9999".to_string(),
                model: "qwen3:14b".to_string(),
                timeout_secs: 42,
            },
            openai: OpenAISettings {
                base_url: "https://example.com/v1".to_string(),
                model: "gpt-4o-mini".to_string(),
                timeout_secs: 90,
            },
        };

        let raw = serialize_settings(&settings).expect("serializa");
        let value: serde_json::Value = serde_json::from_str(&raw).expect("json válido");
        assert_eq!(value["ollama"]["timeoutSecs"], 42);
        assert_eq!(value["openai"]["baseUrl"], "https://example.com/v1");
        assert_eq!(value["openai"]["timeoutSecs"], 90);
        assert!(value["ollama"].get("timeout_secs").is_none());
        assert!(value["openai"].get("timeout_secs").is_none());

        assert_eq!(parse_settings(&raw), settings);
    }

    #[test]
    fn json_corrupto_o_vacio_cae_a_defaults() {
        assert_eq!(parse_settings("no es json"), AppSettings::default());
        assert_eq!(parse_settings(""), AppSettings::default());
        assert_eq!(parse_settings("[1,2,3]"), AppSettings::default());
    }

    #[test]
    fn json_parcial_completa_con_defaults() {
        let settings = parse_settings(r#"{"ollama":{"model":"llama3:8b"}}"#);
        assert_eq!(settings.provider, "ollama");
        assert_eq!(settings.ollama.model, "llama3:8b");
        assert_eq!(settings.ollama.url, DEFAULT_OLLAMA_URL);
        assert_eq!(settings.ollama.timeout_secs, DEFAULT_TIMEOUT_SECS);
        assert_eq!(settings.openai.base_url, DEFAULT_OPENAI_BASE_URL);
        assert_eq!(settings.openai.timeout_secs, DEFAULT_OPENAI_TIMEOUT_SECS);
    }

    /// Un `settings.json` de la fase 2a (sin `openai.timeoutSecs`) debe cargar
    /// sin error y quedar utilizable con el nuevo default.
    #[test]
    fn settings_viejo_sin_timeout_de_openai_migra_al_default() {
        let raw = r#"{
            "provider": "openai",
            "ollama": { "url": "http://127.0.0.1:11434", "model": "gemma3:4b", "timeoutSecs": 180 },
            "openai": { "baseUrl": "https://api.openai.com/v1", "model": "gpt-4o-mini" }
        }"#;

        let settings = parse_settings(raw);
        assert_eq!(settings.provider, "openai");
        assert_eq!(settings.openai.model, "gpt-4o-mini");
        assert_eq!(settings.openai.timeout_secs, DEFAULT_OPENAI_TIMEOUT_SECS);
        assert!(validate(&settings).is_ok());
    }

    #[test]
    fn valida_defaults() {
        assert!(validate(&AppSettings::default()).is_ok());
    }

    #[test]
    fn rechaza_timeout_fuera_de_rango() {
        let mut settings = AppSettings::default();
        settings.ollama.timeout_secs = 4;
        let err = validate(&settings).unwrap_err();
        assert!(err.contains("timeout"), "error inesperado: {err}");

        settings.ollama.timeout_secs = 601;
        assert!(validate(&settings).is_err());

        settings.ollama.timeout_secs = MIN_TIMEOUT_SECS;
        assert!(validate(&settings).is_ok());
        settings.ollama.timeout_secs = MAX_TIMEOUT_SECS;
        assert!(validate(&settings).is_ok());
    }

    #[test]
    fn rechaza_urls_invalidas() {
        let mut settings = AppSettings::default();
        settings.ollama.url = "localhost:11434".to_string();
        let err = validate(&settings).unwrap_err();
        assert!(err.contains("URL de Ollama"), "error inesperado: {err}");

        settings.ollama.url = "http://".to_string();
        assert!(validate(&settings).is_err());

        settings.ollama.url = "ftp://example.com".to_string();
        assert!(validate(&settings).is_err());

        settings.ollama.url = "http://127.0.0.1:11434".to_string();
        settings.openai.base_url = "api.openai.com".to_string();
        let err = validate(&settings).unwrap_err();
        assert!(err.contains("base URL"), "error inesperado: {err}");
    }

    #[test]
    fn rechaza_modelo_vacio() {
        let mut settings = AppSettings::default();
        settings.ollama.model = "   ".to_string();
        let err = validate(&settings).unwrap_err();
        assert!(err.contains("modelo"), "error inesperado: {err}");
    }

    #[test]
    fn proveedor_openai_exige_modelo() {
        let mut settings = AppSettings {
            provider: "openai".to_string(),
            ..AppSettings::default()
        };
        let err = validate(&settings).unwrap_err();
        assert!(
            err.contains("modelo") && err.contains("OpenAI"),
            "error inesperado: {err}"
        );
        // La env no satisface `validate`: el mensaje debe mandar a Ajustes.
        assert!(err.contains("Ajustes"), "error inesperado: {err}");
        assert!(
            !err.contains("INPUT_HELPER_OPENAI_MODEL"),
            "el mensaje no debe sugerir la env: {err}"
        );

        settings.openai.model = "gpt-4o-mini".to_string();
        assert!(validate(&settings).is_ok());
    }

    #[test]
    fn proveedor_openai_valida_timeout_y_base_url() {
        let mut settings = AppSettings {
            provider: "openai".to_string(),
            ..AppSettings::default()
        };
        settings.openai.model = "gpt-4o-mini".to_string();

        settings.openai.timeout_secs = 4;
        let err = validate(&settings).unwrap_err();
        assert!(err.contains("timeout"), "error inesperado: {err}");

        settings.openai.timeout_secs = 601;
        assert!(validate(&settings).is_err());

        settings.openai.timeout_secs = MIN_TIMEOUT_SECS;
        assert!(validate(&settings).is_ok());
        settings.openai.timeout_secs = MAX_TIMEOUT_SECS;
        assert!(validate(&settings).is_ok());

        settings.openai.base_url = "api.openai.com".to_string();
        let err = validate(&settings).unwrap_err();
        assert!(err.contains("base URL"), "error inesperado: {err}");
    }

    /// Con provider=ollama los campos de OpenAI no bloquean el guardado (el
    /// modelo vacío es el default y la base URL sigue validándose).
    #[test]
    fn proveedor_ollama_no_exige_modelo_de_openai() {
        let settings = AppSettings::default();
        assert!(settings.openai.model.is_empty());
        assert!(validate(&settings).is_ok());
    }

    #[test]
    fn rechaza_proveedor_desconocido() {
        let settings = AppSettings {
            provider: "anthropic".to_string(),
            ..AppSettings::default()
        };
        let err = validate(&settings).unwrap_err();
        assert!(
            err.contains("Proveedor inválido"),
            "error inesperado: {err}"
        );

        let settings = AppSettings {
            provider: "  OpenAI  ".to_string(),
            openai: OpenAISettings {
                model: "gpt-4o-mini".to_string(),
                ..OpenAISettings::default()
            },
            ..AppSettings::default()
        };
        assert!(validate(&settings).is_ok());
    }

    #[test]
    fn is_http_url_acepta_y_rechaza() {
        assert!(is_http_url("http://127.0.0.1:11434"));
        assert!(is_http_url("https://api.openai.com/v1"));
        assert!(is_http_url("http://localhost"));
        assert!(is_http_url("http://localhost/"));
        assert!(is_http_url("http://[::1]:11434"));
        assert!(is_http_url("http://[2001:db8::1]/v1"));
        assert!(!is_http_url(""));
        assert!(!is_http_url("http://"));
        assert!(!is_http_url("http:// /v1"));
        assert!(!is_http_url("file:///tmp/x"));
        assert!(!is_http_url("api.openai.com"));
        // Query/fragmento no tienen sentido para un endpoint base.
        assert!(!is_http_url("http://127.0.0.1:11434/?x=1"));
        assert!(!is_http_url("http://127.0.0.1:11434#frag"));
    }

    #[test]
    fn is_http_url_rechaza_autoridades_invalidas() {
        // Sin host real.
        assert!(!is_http_url("http://:8080"));
        assert!(!is_http_url("http:///v1"));
        // Userinfo: un token nunca debe viajar en la URL guardada.
        assert!(!is_http_url("http://user@:80"));
        assert!(!is_http_url("http://user:pass@example.com"));
        assert!(!is_http_url("http://token@127.0.0.1:11434"));
        // Puerto fuera de rango o no numérico.
        assert!(!is_http_url("http://host:99999"));
        assert!(!is_http_url("http://host:0"));
        assert!(!is_http_url("http://host:"));
        assert!(!is_http_url("http://host:abc"));
        assert!(!is_http_url("http://[::1]:99999"));
        // Corchetes mal formados.
        assert!(!is_http_url("http://[::1"));
        assert!(!is_http_url("http://[]"));
        assert!(!is_http_url("http://[::1]extra"));
    }

    #[test]
    fn is_http_url_acepta_puertos_limite() {
        assert!(is_http_url("http://host:1"));
        assert!(is_http_url("http://host:65535"));
        assert!(!is_http_url("http://host:65536"));
    }

    /// La escritura atómica no depende del directorio de config de la app: usa
    /// un directorio temporal propio para verificar crear/reemplazar y que no
    /// quede el `.tmp` atrás.
    #[test]
    fn escritura_atomica_crea_directorio_y_reemplaza() {
        let dir = std::env::temp_dir().join(format!("input-helper-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join(SETTINGS_FILE);

        write_atomic(&path, "{\"a\":1}").expect("primera escritura");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"a\":1}");

        write_atomic(&path, "{\"b\":2}").expect("reemplazo");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"b\":2}");
        assert!(!path.with_file_name(format!("{SETTINGS_FILE}.tmp")).exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
