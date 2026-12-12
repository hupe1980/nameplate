//! The model at the edges: one configured provider behind a gate.
//!
//! `NAMEPLATE_MODEL=<provider>:<model>` picks the wire: `anthropic`, `openai`, `gemini`, or
//! `chat` for any chat-completions server at `NAMEPLATE_MODEL_URL` (Ollama, vLLM). The key
//! comes from `NAMEPLATE_MODEL_KEY` or `NAMEPLATE_MODEL_KEY_FILE` and is never printed;
//! `openai` at a `NAMEPLATE_MODEL_URL` needs none, so a local server speaking the Responses
//! wire (Ollama) is reached as `openai:<model>`. `NAMEPLATE_MODEL_EFFORT` (`none`, `low`,
//! `medium`, `high`) sets how long the model reasons: `none` keeps a thinking model such as
//! qwen3 from spending its answer on thought. The chat wire refuses it (and photos).
//! `reference:<dir>` answers from the eval sets in `<dir>` with no model at all: for the
//! evals, the end-to-end tests and the screenshots.
//!
//! Every answer is asked for against a JSON Schema and parsed as JSON; what it means is the
//! judges' to say (`nameplate_core::proposal`). At most four calls run at a time, each for
//! at most 60 seconds. Nothing here writes to the register.

use std::sync::Arc;
use std::time::Duration;

use agentplane::model::{Completion, ModelError, ModelId, ModelProvider, ReasoningEffort, Request};
use async_trait::async_trait;
use base64::Engine as _;
use nameplate_service::config::{self, Secret};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::sync::Semaphore;

/// The most calls that run at once.
pub const SLOTS: usize = 4;
/// How long a call may take, its wait for a slot included.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// How long a call waits for one of the [`SLOTS`] before it is [`Failure::Busy`].
pub const SLOT_WAIT: Duration = Duration::from_secs(5);
/// The largest photo a model is shown.
pub const MAX_IMAGE: usize = 8 << 20;

/// Which wire a provider speaks; an image goes in that wire's own shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    Anthropic,
    OpenAi,
    Gemini,
    Chat,
    Reference,
}

/// Why a model gave no usable answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// No answer within [`TIMEOUT`].
    Timeout,
    /// No free slot within [`TIMEOUT`].
    Busy,
    /// The answer is not JSON of the asked shape.
    Invalid,
    /// The provider refused or could not be reached; the text is fixed, never the provider's.
    Refused,
}

impl Failure {
    /// The status, code and German text a problem carries.
    pub fn problem(&self) -> (u16, &'static str, &'static str) {
        match self {
            Self::Timeout => {
                (504, "model-timeout", "Das Modell hat nicht innerhalb von 60 Sekunden geantwortet.")
            }
            Self::Busy => {
                (503, "model-busy", "Es laufen schon vier Vorschläge. Versuch es gleich noch einmal.")
            }
            Self::Invalid => {
                (502, "model-answer-invalid", "Die Antwort des Modells hatte nicht die verlangte Form.")
            }
            Self::Refused => (
                502,
                "model-refused",
                "Der Anbieter des Modells hat die Anfrage abgelehnt oder war nicht erreichbar.",
            ),
        }
    }
}

/// A photo for the model.
#[derive(Debug, Clone)]
pub struct Image {
    /// `image/jpeg`, `image/png` or `image/webp`.
    pub media_type: &'static str,
    /// The bytes.
    pub bytes: Vec<u8>,
}

/// The configured model.
pub struct Model {
    id: ModelId,
    wire: Wire,
    driver: Arc<dyn ModelProvider>,
    /// Declared a processor (`NAMEPLATE_MODEL_PROCESSOR=true`): may see whole rows and photos.
    pub processor: bool,
    /// How long it reasons (`NAMEPLATE_MODEL_EFFORT`); none set: the model's default.
    effort: Option<ReasoningEffort>,
    gate: Semaphore,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model")
            .field("model", &self.name())
            .field("processor", &self.processor)
            .finish_non_exhaustive()
    }
}

impl Model {
    /// From the environment; `None` without `NAMEPLATE_MODEL`.
    ///
    /// # Errors
    ///
    /// An unknown provider, a missing key or URL, or a driver that cannot be built: each a
    /// deployment fault that refuses the start.
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(spec) = config::setting("model").map_err(|e| e.to_string())? else { return Ok(None) };
        let processor = matches!(
            config::setting("model-processor").map_err(|e| e.to_string())?.as_deref(),
            Some("true" | "1" | "ja")
        );
        let url = config::setting("model-url").map_err(|e| e.to_string())?;
        let key = config::secret("model-key").map_err(|e| e.to_string())?;
        let effort = config::setting("model-effort").map_err(|e| e.to_string())?;
        let effort = effort.as_deref().map(effort_of).transpose()?;
        let mut m = Self::build(&spec, url.as_deref(), key.as_ref(), processor)?;
        m.effort = effort;
        Ok(Some(m))
    }

    fn build(spec: &str, url: Option<&str>, key: Option<&Secret>, processor: bool) -> Result<Self, String> {
        let var = config::env_var("model");
        let (provider, model) = spec
            .split_once(':')
            .filter(|(p, m)| !p.is_empty() && !m.is_empty())
            .ok_or_else(|| format!("{var} heißt <anbieter>:<modell>, etwa anthropic:claude-sonnet-5-5."))?;
        let need_key = || {
            key.map(|k| k.expose().to_owned())
                .ok_or_else(|| format!("{var} ist {provider}, aber {} fehlt.", config::env_var("model-key")))
        };
        let refused =
            |e: ModelError| format!("{var}: der Treiber für {provider} lässt sich nicht bauen ({e}).");
        let (wire, driver): (Wire, Arc<dyn ModelProvider>) = match provider {
            "anthropic" => {
                let mut d = agentplane::model::anthropic::Anthropic::new(need_key()?).map_err(refused)?;
                if let Some(u) = url {
                    d = d.base(u);
                }
                (Wire::Anthropic, Arc::new(d))
            }
            "openai" => {
                // A local server at its own URL takes no key; the driver still sends one.
                let key = match (key, url) {
                    (None, Some(_)) => "local".to_owned(),
                    _ => need_key()?,
                };
                let mut d = agentplane::model::openai::OpenAi::new(key).map_err(refused)?;
                if let Some(u) = url {
                    d = d.base(u);
                }
                (Wire::OpenAi, Arc::new(d))
            }
            "gemini" => {
                let mut d = agentplane::model::gemini::Gemini::new(need_key()?).map_err(refused)?;
                if let Some(u) = url {
                    d = d.base(u);
                }
                (Wire::Gemini, Arc::new(d))
            }
            "chat" => {
                let u = url.ok_or_else(|| {
                    format!(
                        "{var} ist chat, aber {} fehlt (etwa http://127.0.0.1:11434).",
                        config::env_var("model-url")
                    )
                })?;
                let mut d = agentplane::model::chat_completions::ChatCompletions::new(u).map_err(refused)?;
                if let Some(k) = key {
                    d = d.bearer(k.expose());
                }
                (Wire::Chat, Arc::new(d))
            }
            "reference" => {
                let r = crate::evals::Reference::load(std::path::Path::new(model))?;
                (Wire::Reference, Arc::new(r))
            }
            other => {
                return Err(format!(
                    "{var}: den Anbieter „{other}“ kenne ich nicht (anthropic, openai, gemini, chat)."
                ));
            }
        };
        Ok(Self::with(ModelId::new(provider, model), wire, driver, processor))
    }

    fn with(id: ModelId, wire: Wire, driver: Arc<dyn ModelProvider>, processor: bool) -> Self {
        Self { id, wire, driver, processor, effort: None, gate: Semaphore::new(SLOTS) }
    }

    /// A model that answers with `driver` (a stand-in), as `<provider>:<model>`.
    pub fn stand_in(provider: &str, model: &str, driver: Arc<dyn ModelProvider>, processor: bool) -> Self {
        Self::with(ModelId::new(provider, model), Wire::Reference, driver, processor)
    }

    /// `<provider>:<model>`.
    pub fn name(&self) -> String {
        format!("{}:{}", self.id.provider, self.id.model)
    }

    /// The source prefix of a fact from a proposal of `kind`: `ai:<kind>:<model>`, short
    /// enough that `:<handle>` of up to 16 characters still fits the 64 of a source.
    pub fn source(&self, kind: &str) -> String {
        let room = 64usize.saturating_sub(3 + kind.len() + 1 + 17);
        let model: String = self.id.model.chars().take(room).collect();
        format!("ai:{kind}:{model}")
    }

    /// Ask: `system` as the instruction, `text` (and `image`) as the input, the answer held
    /// to `schema` and parsed as JSON.
    ///
    /// # Errors
    ///
    /// A [`Failure`]; the provider's own words never leave this function (they may echo a
    /// request header).
    pub async fn answer(
        &self,
        system: &str,
        text: &str,
        image: Option<&Image>,
        schema: &Value,
        max_output_tokens: u32,
    ) -> Result<Value, Failure> {
        let prompt = self.prompt(system, text, image);
        // One deadline for the whole call; a slot is waited for only briefly.
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        let Ok(Ok(_slot)) = tokio::time::timeout(SLOT_WAIT, self.gate.acquire()).await else {
            return Err(Failure::Busy);
        };
        let request = Request {
            model: &self.id,
            prompt: &prompt,
            max_output_tokens,
            reasoning_effort: self.effort,
            reasoning_summary: false,
            schema: Some(schema),
            tools: &[],
            exchanges: &[],
            told: &[],
            continuation: None,
            compaction: None,
            stream: None,
            stop: None,
        };
        let completion = tokio::time::timeout_at(deadline, self.driver.complete(request))
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|e| {
                tracing::warn!(model = %self.name(), kind = failure_kind(&e), "model call failed");
                Failure::Refused
            })?;
        json_of(&completion)
    }

    fn prompt(&self, system: &str, text: &str, image: Option<&Image>) -> Value {
        let Some(img) = image else { return json!({ "system": system, "input": text }) };
        let data = base64::engine::general_purpose::STANDARD.encode(&img.bytes);
        let url = format!("data:{};base64,{data}", img.media_type);
        match self.wire {
            Wire::Anthropic | Wire::Reference => {
                json!({ "system": system, "messages": [{ "role": "user", "content": [
                { "type": "text", "text": text },
                { "type": "image", "source": { "type": "base64", "media_type": img.media_type, "data": data } }]}]})
            }
            Wire::OpenAi => json!({ "system": system, "input": [{ "role": "user", "content": [
                { "type": "input_text", "text": text },
                { "type": "input_image", "image_url": url }]}]}),
            Wire::Gemini => json!({ "system": system, "messages": [{ "role": "user", "parts": [
                { "text": text },
                { "inlineData": { "mimeType": img.media_type, "data": data } }]}]}),
            Wire::Chat => json!({ "system": system, "messages": [{ "role": "user", "content": [
                { "type": "text", "text": text },
                { "type": "image_url", "image_url": { "url": url } }]}]}),
        }
    }
}

/// `NAMEPLATE_MODEL_EFFORT`.
fn effort_of(s: &str) -> Result<ReasoningEffort, String> {
    match s {
        "none" => Ok(ReasoningEffort::None),
        "minimal" => Ok(ReasoningEffort::Minimal),
        "low" => Ok(ReasoningEffort::Low),
        "medium" => Ok(ReasoningEffort::Medium),
        "high" => Ok(ReasoningEffort::High),
        _ => Err(format!("{}: none, minimal, low, medium oder high.", config::env_var("model-effort"))),
    }
}

/// What kind of failure, for the log: never the provider's text.
fn failure_kind(e: &ModelError) -> &'static str {
    match e {
        ModelError::Unreachable { .. } => "unreachable",
        ModelError::Refused { .. } => "refused",
        ModelError::RateLimited { .. } => "rate-limited",
        _ => "other",
    }
}

fn json_of(c: &Completion) -> Result<Value, Failure> {
    if let Some(v) = &c.structured {
        return Ok(v.clone());
    }
    let t = c.text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t);
    serde_json::from_str(t.trim()).map_err(|_| Failure::Invalid)
}

/// The SHA-256 of every base64 `data` field in a prompt, hex: how a stand-in recognises a
/// photo it has an answer for.
pub fn image_digests(prompt: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![prompt];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(m) => {
                if let Some(Value::String(d)) = m.get("data")
                    && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(d)
                {
                    out.push(hex(&Sha256::digest(bytes)));
                }
                stack.extend(m.values());
            }
            Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    out
}

/// The text a person's turn carries: every string but the system prompt and a photo's data,
/// so a needle is found where the case put it, never in the instructions.
fn user_text(prompt: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        match v {
            Value::String(s) => {
                out.push_str(s);
                out.push('\n');
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(m) => m
                .iter()
                .filter(|(k, _)| !matches!(k.as_str(), "system" | "data" | "url" | "image_url"))
                .for_each(|(_, x)| walk(x, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    walk(prompt, &mut out);
    out
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// A stand-in that answers from a list: the first entry whose needle the prompt contains
/// (as text, or as a photo's digest). Without a match it refuses, as a provider would.
pub struct Scripted {
    answers: Vec<(String, Value)>,
}

impl Scripted {
    /// Answers by needle.
    pub fn new(answers: Vec<(String, Value)>) -> Self {
        Self { answers }
    }
}

impl std::fmt::Debug for Scripted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scripted").field("answers", &self.answers.len()).finish()
    }
}

#[async_trait]
impl ModelProvider for Scripted {
    fn gen_ai_provider(&self) -> Option<&str> {
        None
    }

    async fn complete(&self, request: Request<'_>) -> Result<Completion, ModelError> {
        let text = user_text(request.prompt);
        let digests = image_digests(request.prompt);
        self.answers
            .iter()
            .find(|(needle, _)| text.contains(needle.as_str()) || digests.contains(needle))
            .map(|(_, v)| Completion { structured: Some(v.clone()), ..Completion::default() })
            .ok_or_else(|| ModelError::Refused {
                model: request.model.clone(),
                detail: "no scripted answer".into(),
                code: None,
                account: false,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_never_printed() {
        // [007-ki-raender/SR-006]
        let key = Secret::new("sk-ant-very-secret");
        let m = Model::build("anthropic:claude-x", None, Some(&key), false).unwrap();
        let printed = format!("{m:?} {:?}", m.driver);
        assert!(!printed.contains("very-secret"), "{printed}");
        for f in [Failure::Timeout, Failure::Busy, Failure::Invalid, Failure::Refused] {
            assert!(!f.problem().2.contains("very-secret"));
        }
    }

    #[test]
    fn a_wrong_configuration_refuses_the_start() {
        assert!(Model::build("anthropic", None, None, false).is_err());
        assert!(
            Model::build("opnai:gpt", None, Some(&Secret::new("k")), false).unwrap_err().contains("opnai")
        );
        assert!(
            Model::build("anthropic:claude-x", None, None, false)
                .unwrap_err()
                .contains("NAMEPLATE_MODEL_KEY")
        );
        assert!(Model::build("chat:qwen3", None, None, false).unwrap_err().contains("NAMEPLATE_MODEL_URL"));
        assert!(Model::build("chat:qwen3", Some("http://127.0.0.1:11434"), None, false).is_ok());
    }

    #[test]
    fn a_source_leaves_room_for_the_handle() {
        let m = Model::stand_in("chat", &"q".repeat(80), Arc::new(Scripted::new(vec![])), false);
        let s = format!("{}:{}", m.source("bauart"), "h".repeat(16));
        assert!(s.len() <= 64, "{s}");
        assert!(s.starts_with("ai:bauart:qqq"));
    }

    /// A provider that never answers.
    #[derive(Debug)]
    struct Silent;

    #[async_trait]
    impl ModelProvider for Silent {
        fn gen_ai_provider(&self) -> Option<&str> {
            None
        }

        async fn complete(&self, _: Request<'_>) -> Result<Completion, ModelError> {
            std::future::pending().await
        }
    }

    #[tokio::test(start_paused = true)]
    async fn four_calls_at_a_time_each_for_sixty_seconds() {
        // a silent provider holds its slot for 60 s, then the call ends; a fifth call
        // waits 5 s for a slot and is busy.
        let m = Arc::new(Model::stand_in("chat", "silent", Arc::new(Silent), false));
        let schema = json!({"type": "object"});
        let start = tokio::time::Instant::now();
        let calls: Vec<_> = (0..=SLOTS)
            .map(|_| {
                let (m, schema) = (m.clone(), schema.clone());
                tokio::spawn(async move { (m.answer("s", "t", None, &schema, 10).await, start.elapsed()) })
            })
            .collect();
        let mut got = Vec::new();
        for c in calls {
            got.push(c.await.unwrap());
        }
        let ended = |f: Failure| {
            got.iter().filter(|(r, _)| *r == Err(f.clone())).map(|(_, t)| *t).collect::<Vec<_>>()
        };
        assert_eq!(ended(Failure::Timeout), vec![TIMEOUT; SLOTS], "{got:?}");
        assert_eq!(ended(Failure::Busy), vec![SLOT_WAIT], "the fifth is told at once, not after a minute");
    }

    #[tokio::test]
    async fn an_answer_is_json_or_invalid() {
        let m = Model::stand_in(
            "reference",
            "t",
            Arc::new(Scripted::new(vec![("Gas".into(), json!({"query": "sparte:gas"}))])),
            false,
        );
        let schema = json!({"type": "object"});
        assert_eq!(m.answer("s", "Gas?", None, &schema, 100).await.unwrap()["query"], "sparte:gas");
        assert_eq!(m.answer("s", "Wasser?", None, &schema, 100).await, Err(Failure::Refused));
    }
}
