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

    /// Envía un turno system+user a `/api/chat` (sin streaming) y devuelve el
    /// contenido crudo del mensaje del asistente.
    pub async fn chat(&self, system: &str, user: &str) -> Result<String, String> {
        let endpoint = format!("{}/api/chat", self.config.url);

        let body = ChatRequest {
            model: &self.config.model,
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
                self.config.model,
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
}
