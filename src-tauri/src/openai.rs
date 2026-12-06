//! Cliente para endpoints compatibles con la API de OpenAI (chat completions).
//!
//! Todo el HTTP vive acá, en Rust: la webview nunca habla con el proveedor ni
//! conoce sus credenciales. La API key sale de `INPUT_HELPER_OPENAI_API_KEY`
//! (override de desarrollo) o del llavero del SO; nunca de `settings.json` y
//! nunca se devuelve a la UI.
//!
//! Precedencia de configuración (de mayor a menor):
//!
//! 1. variables de entorno (`INPUT_HELPER_OPENAI_BASE_URL`,
//!    `INPUT_HELPER_OPENAI_MODEL`, `INPUT_HELPER_OPENAI_API_KEY`),
//! 2. ajustes persistidos (`settings.json`, sección `openai`) para URL/modelo
//!    y llavero del SO para la API key,
//! 3. defaults (`https://api.openai.com/v1`, timeout 120 s).
//!
//! No hay modelo por defecto: un endpoint compatible puede no conocer
//! `gpt-4o-mini`, así que modelo vacío es un error legible en vez de adivinar.

use std::env;
use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::{
    DEFAULT_OPENAI_BASE_URL, DEFAULT_OPENAI_TIMEOUT_SECS, MAX_TIMEOUT_SECS, MIN_TIMEOUT_SECS,
    OpenAISettings, is_http_url,
};
use crate::credentials;
use crate::provider::body_snippet;

pub const ENV_BASE_URL: &str = "INPUT_HELPER_OPENAI_BASE_URL";
pub const ENV_MODEL: &str = "INPUT_HELPER_OPENAI_MODEL";
pub const ENV_API_KEY: &str = "INPUT_HELPER_OPENAI_API_KEY";

/// Mensaje cuando el proveedor está seleccionado pero no hay credencial.
pub const MISSING_KEY_MESSAGE: &str = "Falta la API key de OpenAI-compatible: guardala en \
Ajustes (llavero del SO) o definí INPUT_HELPER_OPENAI_API_KEY.";

const MISSING_MODEL_MESSAGE: &str = "Falta el modelo de OpenAI-compatible: configuralo en \
Ajustes o definí INPUT_HELPER_OPENAI_MODEL.";

#[derive(Clone, PartialEq, Eq)]
pub struct OpenAiConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub timeout: Duration,
}

/// `Debug` manual: la API key nunca debe aparecer en logs ni en mensajes de
/// error derivados de `{:?}`.
impl fmt::Debug for OpenAiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiConfig")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"<redacted>")
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Overrides de entorno, ya parseados, para testear la resolución sin depender
/// del entorno real del proceso. Los valores vacíos se descartan.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OpenAiEnv {
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
}

/// `Debug` manual: la API key del entorno tampoco debe aparecer en logs.
impl fmt::Debug for OpenAiEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiEnv")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl OpenAiEnv {
    pub fn from_env() -> Self {
        Self {
            base_url: read_env(ENV_BASE_URL)
                .map(|value| value.trim_end_matches('/').to_string())
                .filter(|value| !value.is_empty()),
            model: read_env(ENV_MODEL),
            api_key: read_env(ENV_API_KEY),
        }
    }
}

/// API key efectiva: env > llavero. La lectura del llavero es **bloqueante**
/// (puede desbloquear KWallet), así que un comando async debe llamar a esta
/// función dentro de `spawn_blocking`.
pub fn resolve_api_key() -> Result<Option<String>, String> {
    credentials::resolve_api_key(
        OpenAiEnv::from_env().api_key.as_deref(),
        &credentials::KeyringStore,
    )
}

fn read_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Resuelve la configuración efectiva de un endpoint OpenAI-compatible.
///
/// - `base_url` y `model`: env > settings > default (modelo no tiene default).
/// - `api_key`: env > llavero (`stored_api_key`); sin ninguna, devuelve
///   [`MISSING_KEY_MESSAGE`].
/// - `timeout`: settings dentro de 5..=600, si no el default de 120 s.
pub fn resolve_openai_config(
    env: &OpenAiEnv,
    settings: &OpenAISettings,
    stored_api_key: Option<&str>,
) -> Result<OpenAiConfig, String> {
    let base_url = first_non_empty([env.base_url.as_deref(), Some(settings.base_url.as_str())])
        .unwrap_or(DEFAULT_OPENAI_BASE_URL)
        .trim_end_matches('/')
        .to_string();

    // La env no pasa por `config::validate`: se valida acá para dar un error
    // legible en vez de un "builder error" de reqwest.
    if !is_http_url(&base_url) {
        return Err(format!(
            "La base URL de OpenAI-compatible no es válida: «{base_url}». Debe empezar con \
http:// o https:// y tener un host."
        ));
    }

    let api_key = first_non_empty([env.api_key.as_deref(), stored_api_key])
        .ok_or_else(|| MISSING_KEY_MESSAGE.to_string())?
        .to_string();

    let model = first_non_empty([env.model.as_deref(), Some(settings.model.as_str())])
        .ok_or_else(|| MISSING_MODEL_MESSAGE.to_string())?
        .to_string();

    let in_range = |value: u64| (MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&value);
    let timeout_secs = Some(settings.timeout_secs)
        .filter(|value| in_range(*value))
        .unwrap_or(DEFAULT_OPENAI_TIMEOUT_SECS);

    Ok(OpenAiConfig {
        base_url,
        model,
        api_key,
        timeout: Duration::from_secs(timeout_secs),
    })
}

/// Primer valor con contenido tras recortar espacios.
fn first_non_empty<'a>(candidates: impl IntoIterator<Item = Option<&'a str>>) -> Option<&'a str> {
    candidates
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|value| !value.is_empty())
}

pub struct OpenAiClient {
    config: OpenAiConfig,
    http: reqwest::Client,
}

impl OpenAiClient {
    /// Cliente a partir del entorno + defaults (sin archivo de ajustes ni
    /// llavero). Se usa en el test de integración real de la env.
    pub fn from_env() -> Result<Self, String> {
        Self::new(resolve_openai_config(
            &OpenAiEnv::from_env(),
            &OpenAISettings::default(),
            None,
        )?)
    }

    /// Cliente con la precedencia completa: env > ajustes persistidos (URL y
    /// modelo) y, para la API key, la ya resuelta por [`resolve_api_key`]
    /// (env > llavero). La lectura del llavero queda fuera de este constructor
    /// para no bloquear el runtime async.
    pub fn from_settings(
        settings: &crate::config::AppSettings,
        api_key: Option<&str>,
    ) -> Result<Self, String> {
        let env = OpenAiEnv::from_env();
        Self::new(resolve_openai_config(&env, &settings.openai, api_key)?)
    }

    pub fn new(config: OpenAiConfig) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map_err(|err| format!("No se pudo inicializar el cliente HTTP: {err}"))?;
        Ok(Self { config, http })
    }

    pub fn config(&self) -> &OpenAiConfig {
        &self.config
    }

    /// Request sin enviar: `POST {base_url}/chat/completions` con Bearer y el
    /// cuerpo system+user sin streaming. Separado para poder testear el
    /// contrato sin red.
    fn build_request(&self, system: &str, user: &str) -> reqwest::RequestBuilder {
        let endpoint = format!("{}/chat/completions", self.config.base_url);
        self.http
            .post(endpoint)
            .bearer_auth(&self.config.api_key)
            .json(&chat_request_body(&self.config.model, system, user))
    }

    /// Envía un turno system+user y devuelve el contenido crudo del asistente.
    pub async fn chat(&self, system: &str, user: &str) -> Result<String, String> {
        let response = self
            .build_request(system, user)
            .send()
            .await
            .map_err(|err| self.map_request_error(&err))?;

        let status = response.status();
        let body = response.text().await.map_err(|err| {
            if err.is_timeout() {
                self.timeout_message()
            } else {
                format!(
                    "No se pudo leer la respuesta de OpenAI-compatible en {}: {err}",
                    self.config.base_url
                )
            }
        })?;

        if !status.is_success() {
            return Err(map_status_error(
                status.as_u16(),
                &self.config.model,
                &self.config.base_url,
                &body,
            ));
        }

        parse_chat_response(&body)
    }

    fn map_request_error(&self, err: &reqwest::Error) -> String {
        if err.is_timeout() {
            return self.timeout_message();
        }
        if err.is_connect() {
            return format!(
                "OpenAI-compatible no está disponible en {}. Verificá la URL y tu conexión.",
                self.config.base_url
            );
        }
        format!(
            "No se pudo consultar OpenAI-compatible en {}: {err}",
            self.config.base_url
        )
    }

    fn timeout_message(&self) -> String {
        format!(
            "OpenAI-compatible no respondió en {} segundos en {}. Probá con un texto más corto o con un modelo más rápido.",
            self.config.timeout.as_secs(),
            self.config.base_url
        )
    }
}

/// Cuerpo del request de chat completions. `stream: false` porque la UI espera
/// la respuesta entera.
fn chat_request_body<'a>(model: &'a str, system: &'a str, user: &'a str) -> ChatRequest<'a> {
    ChatRequest {
        model,
        messages: vec![
            ChatMessage {
                role: "system",
                content: system,
            },
            ChatMessage {
                role: "user",
                content: user,
            },
        ],
        stream: false,
    }
}

/// Traduce un estado HTTP no exitoso a un mensaje legible en español. El body
/// se recorta con [`body_snippet`] y sólo se adjunta en los casos donde suele
/// explicar el problema.
fn map_status_error(status: u16, model: &str, base_url: &str, body: &str) -> String {
    let detail = body_snippet(body);
    match status {
        401 | 403 => "API key inválida o ausente para OpenAI-compatible. Revisá la clave en \
Ajustes o INPUT_HELPER_OPENAI_API_KEY."
            .to_string(),
        404 => {
            let mut message = format!(
                "El endpoint o el modelo «{model}» no existe en {base_url}. Revisá la base URL y el nombre del modelo."
            );
            if !detail.is_empty() {
                message.push_str(&format!(" Respuesta: {detail}"));
            }
            message
        }
        429 => "Se alcanzó el límite de uso de OpenAI-compatible (HTTP 429). Esperá un momento \
y volvé a intentar."
            .to_string(),
        _ => {
            let mut message = format!(
                "OpenAI-compatible respondió con un estado HTTP inesperado ({status}) en {base_url}."
            );
            if !detail.is_empty() {
                message.push_str(&format!(" Respuesta: {detail}"));
            }
            message
        }
    }
}

/// Extrae `choices[0].message.content`. Choices vacío, mensaje ausente o
/// contenido en blanco son errores explícitos.
fn parse_chat_response(body: &str) -> Result<String, String> {
    let parsed: ChatResponse = serde_json::from_str(body)
        .map_err(|err| format!("OpenAI-compatible devolvió una respuesta JSON inválida: {err}"))?;

    let content = parsed
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message)
        .and_then(|message| message.content)
        .unwrap_or_default();

    if content.trim().is_empty() {
        return Err(
            "OpenAI-compatible devolvió una respuesta vacía. Probá de nuevo con otro texto."
                .to_string(),
        );
    }

    Ok(content)
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    stream: bool,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    message: Option<ApiMessage>,
}

#[derive(Deserialize)]
struct ApiMessage {
    #[serde(default)]
    content: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(model: &str) -> OpenAISettings {
        OpenAISettings {
            base_url: "https://settings.example/v1".to_string(),
            model: model.to_string(),
            timeout_secs: 60,
        }
    }

    fn config() -> OpenAiConfig {
        OpenAiConfig {
            base_url: "https://example.com/v1".to_string(),
            model: "gpt-4o-mini".to_string(),
            api_key: "sk-test-123".to_string(),
            timeout: Duration::from_secs(120),
        }
    }

    #[test]
    fn resolve_usa_defaults_sin_env_y_settings_vacios() {
        let settings = OpenAISettings {
            base_url: "   ".to_string(),
            model: "  gpt-4o-mini ".to_string(),
            timeout_secs: 0,
        };
        let env = OpenAiEnv {
            api_key: Some("  sk-env  ".to_string()),
            ..OpenAiEnv::default()
        };

        let resolved = resolve_openai_config(&env, &settings, None).expect("resuelve");
        assert_eq!(resolved.base_url, DEFAULT_OPENAI_BASE_URL);
        assert_eq!(resolved.model, "gpt-4o-mini");
        assert_eq!(resolved.api_key, "sk-env");
        assert_eq!(resolved.timeout.as_secs(), DEFAULT_OPENAI_TIMEOUT_SECS);
    }

    #[test]
    fn resolve_precedencia_env_sobre_settings_y_default() {
        let env = OpenAiEnv {
            base_url: Some("https://env.example/v1/".to_string()),
            model: Some("env-model".to_string()),
            api_key: Some("sk-env".to_string()),
        };
        let resolved = resolve_openai_config(&env, &settings("settings-model"), Some("sk-keyring"))
            .expect("resuelve");
        assert_eq!(resolved.base_url, "https://env.example/v1");
        assert_eq!(resolved.model, "env-model");
        // La env gana sobre la clave del llavero.
        assert_eq!(resolved.api_key, "sk-env");

        let resolved =
            resolve_openai_config(&OpenAiEnv::default(), &settings("settings-model"), None).ok();
        // Sin key no hay configuración: el resto de la precedencia se cubre con
        // key presente.
        assert!(resolved.is_none());

        let env = OpenAiEnv {
            api_key: Some("sk-env".to_string()),
            ..OpenAiEnv::default()
        };
        let resolved =
            resolve_openai_config(&env, &settings("settings-model"), None).expect("resuelve");
        assert_eq!(resolved.base_url, "https://settings.example/v1");
        assert_eq!(resolved.model, "settings-model");
        assert_eq!(resolved.timeout.as_secs(), 60);
    }

    #[test]
    fn resolve_usa_la_clave_del_llavero_sin_env() {
        let env = OpenAiEnv {
            model: Some("gpt-4o-mini".to_string()),
            ..OpenAiEnv::default()
        };
        let resolved =
            resolve_openai_config(&env, &settings("settings-model"), Some("  sk-keyring  "))
                .expect("resuelve");
        assert_eq!(resolved.api_key, "sk-keyring");
        assert_eq!(resolved.model, "gpt-4o-mini");
    }

    #[test]
    fn resolve_ignora_env_vacio_o_en_blanco() {
        let env = OpenAiEnv {
            base_url: Some("   ".to_string()),
            model: Some(String::new()),
            api_key: Some("  sk-env  ".to_string()),
        };
        let resolved =
            resolve_openai_config(&env, &settings("settings-model"), None).expect("resuelve");
        assert_eq!(resolved.base_url, "https://settings.example/v1");
        assert_eq!(resolved.model, "settings-model");
    }

    #[test]
    fn resolve_exige_api_key_con_mensaje_claro() {
        let err = resolve_openai_config(&OpenAiEnv::default(), &settings("gpt-4o-mini"), None)
            .unwrap_err();
        assert_eq!(err, MISSING_KEY_MESSAGE);
        assert!(
            err.contains("INPUT_HELPER_OPENAI_API_KEY"),
            "error inesperado: {err}"
        );
        assert!(err.contains("Ajustes"), "error inesperado: {err}");
        assert!(err.contains("llavero"), "error inesperado: {err}");
    }

    #[test]
    fn resolve_exige_modelo() {
        let env = OpenAiEnv {
            api_key: Some("sk-env".to_string()),
            ..OpenAiEnv::default()
        };
        let err = resolve_openai_config(&env, &OpenAISettings::default(), None).unwrap_err();
        assert!(err.contains("modelo"), "error inesperado: {err}");
    }

    #[test]
    fn resolve_rechaza_base_url_de_env_invalida() {
        let env = OpenAiEnv {
            base_url: Some("api.openai.com/v1".to_string()),
            model: Some("gpt-4o-mini".to_string()),
            api_key: Some("sk-env".to_string()),
        };
        let err = resolve_openai_config(&env, &OpenAISettings::default(), None).unwrap_err();
        assert!(err.contains("no es válida"), "error inesperado: {err}");
        assert!(err.contains("base URL"), "error inesperado: {err}");
        assert!(!err.contains("builder"), "error inesperado: {err}");
    }

    #[test]
    fn resolve_ignora_timeout_de_settings_fuera_de_rango() {
        for timeout in [0, MIN_TIMEOUT_SECS - 1, MAX_TIMEOUT_SECS + 1] {
            let mut settings = settings("gpt-4o-mini");
            settings.timeout_secs = timeout;
            let env = OpenAiEnv {
                api_key: Some("sk-env".to_string()),
                ..OpenAiEnv::default()
            };
            let resolved = resolve_openai_config(&env, &settings, None).expect("resuelve");
            assert_eq!(
                resolved.timeout.as_secs(),
                DEFAULT_OPENAI_TIMEOUT_SECS,
                "timeout {timeout} debía caer al default"
            );
        }
    }

    #[test]
    fn debug_redacta_la_api_key() {
        let debug = format!("{:?}", config());
        assert!(debug.contains("<redacted>"), "debug inesperado: {debug}");
        assert!(!debug.contains("sk-test-123"), "debug inesperado: {debug}");
        assert!(debug.contains("example.com"), "debug inesperado: {debug}");
    }

    #[test]
    fn debug_redacta_la_api_key_del_entorno() {
        let env = OpenAiEnv {
            base_url: Some("https://env.example/v1".to_string()),
            model: Some("env-model".to_string()),
            api_key: Some("sk-env-secreta".to_string()),
        };
        let debug = format!("{env:?}");
        assert!(debug.contains("<redacted>"), "debug inesperado: {debug}");
        assert!(
            !debug.contains("sk-env-secreta"),
            "debug inesperado: {debug}"
        );
        assert!(debug.contains("env.example"), "debug inesperado: {debug}");

        // Sin key tampoco se inventa nada.
        let empty = format!("{:?}", OpenAiEnv::default());
        assert!(!empty.contains("redacted"), "debug inesperado: {empty}");
    }

    #[test]
    fn request_tiene_modelo_mensajes_y_stream_false() {
        let body = serde_json::to_value(chat_request_body("gpt-4o-mini", "sys", "usr"))
            .expect("serializa");
        assert_eq!(body["model"], "gpt-4o-mini");
        assert_eq!(body["stream"], false);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], "sys");
        assert_eq!(body["messages"][1]["role"], "user");
        assert_eq!(body["messages"][1]["content"], "usr");
        assert!(body.get("temperature").is_none());
    }

    #[test]
    fn request_usa_bearer_y_endpoint_de_chat_completions() {
        let client = OpenAiClient::new(config()).expect("cliente");
        let request = client
            .build_request("sys", "usr")
            .build()
            .expect("request válido");

        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(
            request.url().as_str(),
            "https://example.com/v1/chat/completions"
        );
        assert_eq!(
            request
                .headers()
                .get(reqwest::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer sk-test-123")
        );
        assert_eq!(
            request
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );
    }

    #[test]
    fn parsea_respuesta_valida() {
        let raw = r#"{
            "id": "chatcmpl-1",
            "choices": [
                { "index": 0, "message": { "role": "assistant", "content": "Hola mundo" }, "finish_reason": "stop" }
            ]
        }"#;
        assert_eq!(parse_chat_response(raw).unwrap(), "Hola mundo");
    }

    #[test]
    fn choices_vacio_es_error() {
        let err = parse_chat_response(r#"{"choices":[]}"#).unwrap_err();
        assert!(err.contains("vacía"), "error inesperado: {err}");
    }

    #[test]
    fn content_vacio_o_ausente_es_error() {
        for raw in [
            r#"{"choices":[{"message":{"role":"assistant","content":"   "}}]}"#,
            r#"{"choices":[{"message":{"role":"assistant"}}]}"#,
            r#"{"choices":[{"index":0}]}"#,
        ] {
            let err = parse_chat_response(raw).unwrap_err();
            assert!(err.contains("vacía"), "error inesperado para {raw}: {err}");
        }
    }

    #[test]
    fn json_invalido_es_error() {
        let err = parse_chat_response("no es json").unwrap_err();
        assert!(err.contains("JSON inválida"), "error inesperado: {err}");
    }

    #[test]
    fn mapea_api_key_invalida() {
        for status in [401, 403] {
            let err = map_status_error(status, "gpt-4o-mini", "https://example.com/v1", "");
            assert!(
                err.contains("API key inválida o ausente"),
                "error inesperado: {err}"
            );
        }
    }

    #[test]
    fn mapea_limite_de_uso() {
        let err = map_status_error(429, "gpt-4o-mini", "https://example.com/v1", "");
        assert!(err.contains("límite de uso"), "error inesperado: {err}");
    }

    #[test]
    fn mapea_404_con_fragmento_del_body() {
        let err = map_status_error(
            404,
            "gpt-4o-mini",
            "https://example.com/v1",
            "{\n \"error\": \"model not found\"\n}",
        );
        assert!(err.contains("no existe"), "error inesperado: {err}");
        assert!(
            err.contains("gpt-4o-mini") && err.contains("https://example.com/v1"),
            "error inesperado: {err}"
        );
        assert!(err.contains("model not found"), "error inesperado: {err}");
        assert!(!err.contains('\n'), "debe ser una línea: {err}");

        let long = "x".repeat(400);
        let err = map_status_error(404, "m", "https://example.com/v1", &long);
        assert!(err.contains('…'), "fragmento recortado: {err}");
    }

    #[test]
    fn otros_estados_incluyen_codigo_y_fragmento() {
        let err = map_status_error(500, "m", "https://example.com/v1", "boom");
        assert!(
            err.contains("500") && err.contains("boom"),
            "error inesperado: {err}"
        );
    }
}
