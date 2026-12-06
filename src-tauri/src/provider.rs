//! Cliente de Ollama.
//!
//! Todo el HTTP de LLM vive acá, en Rust: la webview nunca habla con el
//! proveedor ni conoce sus credenciales. Configuración por variables de entorno:
//!
//! - `INPUT_HELPER_OLLAMA_URL` (default `http://127.0.0.1:11434`)
//! - `INPUT_HELPER_OLLAMA_MODEL` (default `qwen3.8:latest`)
//! - `INPUT_HELPER_OLLAMA_TIMEOUT_SECS` (default `180`)

use std::env;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const DEFAULT_URL: &str = "http://127.0.0.1:11434";
const DEFAULT_MODEL: &str = "qwen3.8:latest";
const DEFAULT_TIMEOUT_SECS: u64 = 180;
/// Listar modelos es una consulta liviana: no necesita el timeout largo de chat.
const LIST_TIMEOUT_SECS: u64 = 10;

/// Modelo instalado en Ollama, tal como lo consume la UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    pub parameter_size: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OllamaConfig {
    pub url: String,
    pub model: String,
    pub timeout: Duration,
}

impl OllamaConfig {
    pub fn from_env() -> Self {
        let url = env::var("INPUT_HELPER_OLLAMA_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_URL.to_string());

        let model = env::var("INPUT_HELPER_OLLAMA_MODEL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL.to_string());

        let timeout_secs = env::var("INPUT_HELPER_OLLAMA_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_TIMEOUT_SECS);

        Self {
            url,
            model,
            timeout: Duration::from_secs(timeout_secs),
        }
    }
}

pub struct OllamaClient {
    config: OllamaConfig,
    http: reqwest::Client,
}

/// Resuelve el modelo a usar: si la UI mandó uno no vacío se respeta (trim),
/// si no se cae al default configurado por entorno.
pub fn resolve_model(requested: Option<String>) -> String {
    requested
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OllamaConfig::from_env().model)
}

impl OllamaClient {
    pub fn from_env() -> Result<Self, String> {
        let config = OllamaConfig::from_env();
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map_err(|err| format!("No se pudo inicializar el cliente HTTP: {err}"))?;
        Ok(Self { config, http })
    }

    pub fn config(&self) -> &OllamaConfig {
        &self.config
    }

    /// Envía un turno system+user a `/api/chat` (sin streaming) usando el
    /// modelo configurado y devuelve el contenido crudo del asistente.
    pub async fn chat(&self, system: &str, user: &str) -> Result<String, String> {
        self.chat_with_model(&self.config.model, system, user).await
    }

    /// Igual que [`chat`](Self::chat) pero con un modelo explícito (el elegido
    /// en la UI).
    pub async fn chat_with_model(
        &self,
        model: &str,
        system: &str,
        user: &str,
    ) -> Result<String, String> {
        let endpoint = format!("{}/api/chat", self.config.url);

        let body = ChatRequest {
            model,
            stream: false,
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
        };

        let response = self
            .http
            .post(&endpoint)
            .json(&body)
            .send()
            .await
            .map_err(|err| self.map_request_error(&err))?;

        let status = response.status();
        if !status.is_success() {
            // El body suele explicar el motivo real (p. ej. `model … not found`).
            let body = response.text().await.unwrap_or_default();
            let detail = body_snippet(&body);
            let mut message = format!(
                "Ollama respondió con un estado HTTP inesperado ({}). Revisá que el modelo «{}» exista en {}.",
                status.as_u16(),
                model,
                self.config.url
            );
            if !detail.is_empty() {
                message.push_str(&format!(" Respuesta: {detail}"));
            }
            return Err(message);
        }

        let parsed: ChatResponse = response.json().await.map_err(|err| {
            if err.is_timeout() {
                self.timeout_message()
            } else {
                format!("Ollama devolvió una respuesta JSON inválida: {err}")
            }
        })?;

        match parsed.message {
            Some(message) if !message.content.trim().is_empty() => Ok(message.content),
            Some(_) => Err(
                "Ollama devolvió una respuesta vacía. Probá de nuevo con otro texto.".to_string(),
            ),
            None => Err("Ollama devolvió una respuesta sin mensaje de asistente.".to_string()),
        }
    }

    /// Lista los modelos instalados en Ollama (`GET /api/tags`).
    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, String> {
        let endpoint = format!("{}/api/tags", self.config.url);
        let timeout = Duration::from_secs(LIST_TIMEOUT_SECS);

        let response = self
            .http
            .get(&endpoint)
            .timeout(timeout)
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    format!(
                        "Ollama no respondió en {} segundos al listar los modelos en {}.",
                        timeout.as_secs(),
                        self.config.url
                    )
                } else {
                    self.map_request_error(&err)
                }
            })?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let detail = body_snippet(&body);
            let mut message = format!(
                "Ollama respondió con un estado HTTP inesperado ({}) al listar los modelos instalados en {}.",
                status.as_u16(),
                self.config.url
            );
            if !detail.is_empty() {
                message.push_str(&format!(" Respuesta: {detail}"));
            }
            return Err(message);
        }

        let body = response.text().await.map_err(|err| {
            if err.is_timeout() {
                format!(
                    "Ollama no respondió en {} segundos al listar los modelos en {}.",
                    timeout.as_secs(),
                    self.config.url
                )
            } else {
                format!("No se pudo leer la respuesta de Ollama al listar los modelos: {err}")
            }
        })?;

        parse_models(&body)
    }

    fn map_request_error(&self, err: &reqwest::Error) -> String {
        if err.is_timeout() {
            return self.timeout_message();
        }
        if err.is_connect() {
            return format!(
                "Ollama no está disponible en {}. Verificá que el servicio esté corriendo.",
                self.config.url
            );
        }
        format!("No se pudo consultar Ollama en {}: {err}", self.config.url)
    }

    fn timeout_message(&self) -> String {
        format!(
            "Ollama no respondió en {} segundos en {}. Probá con un texto más corto o con un modelo más liviano.",
            self.config.timeout.as_secs(),
            self.config.url
        )
    }
}

/// Recorta el body de error a un fragmento legible para diagnóstico.
fn body_snippet(body: &str) -> String {
    const MAX_CHARS: usize = 300;
    let single_line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() <= MAX_CHARS {
        single_line
    } else {
        let cut: String = single_line.chars().take(MAX_CHARS).collect();
        format!("{cut}…")
    }
}

/// Parsea el body de `/api/tags` y descarta entradas sin nombre utilizable.
fn parse_models(body: &str) -> Result<Vec<ModelInfo>, String> {
    let parsed: TagsResponse = serde_json::from_str(body)
        .map_err(|err| format!("Ollama devolvió un JSON inválido al listar los modelos: {err}"))?;

    Ok(parsed
        .models
        .into_iter()
        .filter(|model| !model.name.trim().is_empty())
        .map(|model| ModelInfo {
            name: model.name,
            parameter_size: model
                .details
                .and_then(|details| details.parameter_size)
                .map(|size| size.trim().to_string())
                .filter(|size| !size.is_empty()),
        })
        .collect())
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
    message: Option<ApiMessage>,
}

#[derive(Deserialize)]
struct ApiMessage {
    content: String,
}

#[derive(Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<TagsModel>,
}

#[derive(Deserialize)]
struct TagsModel {
    name: String,
    #[serde(default)]
    details: Option<TagsModelDetails>,
}

#[derive(Deserialize)]
struct TagsModelDetails {
    #[serde(default)]
    parameter_size: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_tiene_defaults_locales() {
        // No tocamos env vars globales: sólo verificamos que el parseo de la
        // duración tenga un valor razonable cuando la variable está ausente.
        let config = OllamaConfig {
            url: DEFAULT_URL.to_string(),
            model: DEFAULT_MODEL.to_string(),
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        };
        assert!(config.url.starts_with("http://127.0.0.1"));
        assert_eq!(config.model, "qwen3.8:latest");
        assert_eq!(config.timeout.as_secs(), 180);
    }

    #[test]
    fn deserializa_respuesta_de_ollama() {
        let raw = r#"{"model":"qwen3.8:latest","message":{"role":"assistant","content":"Hola"},"done":true}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).expect("json válido");
        assert_eq!(parsed.message.unwrap().content, "Hola");
    }

    #[test]
    fn fragmento_del_body_se_recorta() {
        assert_eq!(
            body_snippet("  model\n  \"qwen3.8\" not found  "),
            "model \"qwen3.8\" not found"
        );

        let long = "x".repeat(400);
        let snippet = body_snippet(&long);
        assert_eq!(snippet.chars().count(), 301);
        assert!(snippet.ends_with('…'));
    }

    #[test]
    fn parsea_tags_con_y_sin_details() {
        let raw = r#"{
            "models": [
                {
                    "name": "qwen3:14b",
                    "model": "qwen3:14b",
                    "modified_at": "2026-01-01T00:00:00Z",
                    "size": 9276183545,
                    "digest": "abc",
                    "details": {
                        "parent_model": "",
                        "format": "gguf",
                        "family": "qwen3",
                        "families": ["qwen3"],
                        "parameter_size": "14.8B",
                        "quantization_level": "Q4_K_M"
                    }
                },
                {
                    "name": "gemma3:4b",
                    "model": "gemma3:4b",
                    "modified_at": "2026-01-02T00:00:00Z",
                    "size": 3338801804,
                    "digest": "def"
                }
            ]
        }"#;

        let models = parse_models(raw).expect("json válido");
        assert_eq!(models.len(), 2);
        assert_eq!(
            models[0],
            ModelInfo {
                name: "qwen3:14b".to_string(),
                parameter_size: Some("14.8B".to_string()),
            }
        );
        assert_eq!(
            models[1],
            ModelInfo {
                name: "gemma3:4b".to_string(),
                parameter_size: None,
            }
        );
    }

    #[test]
    fn parsea_tags_vacio_y_descarta_nombres_vacios() {
        assert!(parse_models(r#"{"models":[]}"#).unwrap().is_empty());

        let raw = r#"{"models":[{"name":"  ","details":{"parameter_size":"1B"}},{"name":"llama3:8b"}]}"#;
        let models = parse_models(raw).expect("json válido");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "llama3:8b");
    }

    #[test]
    fn tags_invalido_devuelve_error() {
        let err = parse_models("no es json").unwrap_err();
        assert!(err.contains("JSON inválido"), "error inesperado: {err}");
    }

    #[test]
    fn model_info_se_serializa_en_camel_case() {
        let info = ModelInfo {
            name: "qwen3:14b".to_string(),
            parameter_size: Some("14.8B".to_string()),
        };
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["name"], "qwen3:14b");
        assert_eq!(json["parameterSize"], "14.8B");
        assert!(json.get("parameter_size").is_none());
    }

    #[test]
    fn resolve_model_respeta_override_y_trim() {
        assert_eq!(
            resolve_model(Some("  llama3:8b  ".to_string())),
            "llama3:8b"
        );
    }

    #[test]
    fn resolve_model_cae_al_default_sin_override() {
        let default = OllamaConfig::from_env().model;
        assert_eq!(resolve_model(None), default);
        assert_eq!(resolve_model(Some(String::new())), default);
        assert_eq!(resolve_model(Some("   ".to_string())), default);
    }
}
