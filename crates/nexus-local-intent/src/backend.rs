use crate::catalog::CommandRecipe;
use nexus_cactus_runtime::{CactusError, CactusRuntime, CompletionResponse};
use serde_json::json;
use std::time::{Duration, Instant};

pub trait IntentBackend {
    fn infer(
        &mut self,
        query: &str,
        candidates: &[&CommandRecipe],
    ) -> Result<BackendResult, String>;
}

#[derive(Clone, Debug)]
pub struct BackendResult {
    pub response: CompletionResponse,
    pub elapsed_ms: u32,
}

const RUNTIME_REDISCOVERY_COOLDOWN: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub struct CactusBackend {
    runtime: Option<CactusRuntime>,
    retry_runtime_after: Option<Instant>,
    last_unavailable_error: Option<String>,
}

impl CactusBackend {
    fn ensure_runtime(&mut self) -> Result<&mut CactusRuntime, String> {
        if self.runtime.is_none() {
            let now = Instant::now();
            if self
                .retry_runtime_after
                .is_some_and(|deadline| now < deadline)
            {
                return Err(self
                    .last_unavailable_error
                    .clone()
                    .unwrap_or_else(|| "Cactus runtime is not staged yet".to_owned()));
            }
            match CactusRuntime::discover_and_load() {
                Ok(runtime) => {
                    let paths = runtime.paths().clone();
                    tracing::info!(
                        target: "nexus::cactus",
                        library = %paths.library.display(),
                        model = %paths.model.display(),
                        "Cactus/Needle backend became available"
                    );
                    self.runtime = Some(runtime);
                    self.retry_runtime_after = None;
                    self.last_unavailable_error = None;
                }
                Err(CactusError::Unavailable(error) | CactusError::Initialization(error)) => {
                    self.retry_runtime_after = Some(now + RUNTIME_REDISCOVERY_COOLDOWN);
                    self.last_unavailable_error = Some(error.clone());
                    tracing::warn!(
                        target: "nexus::cactus",
                        %error,
                        retry_after_ms = RUNTIME_REDISCOVERY_COOLDOWN.as_millis(),
                        "Cactus/Needle backend is unavailable; Nexus will rediscover staged runtime/model artifacts without requiring an app restart"
                    );
                    return Err(error);
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        self.runtime
            .as_mut()
            .ok_or_else(|| "Cactus runtime did not initialize".to_owned())
    }
}

impl IntentBackend for CactusBackend {
    fn infer(
        &mut self,
        query: &str,
        candidates: &[&CommandRecipe],
    ) -> Result<BackendResult, String> {
        let messages = serde_json::to_string(&[json!({"role":"user", "content":query})])
            .map_err(|error| error.to_string())?;
        let mut tool_schemas = candidates
            .iter()
            .map(|recipe| recipe.tool_schema())
            .collect::<Vec<_>>();
        tool_schemas.push(no_match_tool_schema());
        let tools = serde_json::to_string(&tool_schemas).map_err(|error| error.to_string())?;
        let options = json!({
            "max_tokens": 96,
            "temperature": 0.0,
            "top_p": 0.0,
            "top_k": 0,
            "min_p": 0.0,
            "repetition_penalty": 1.0,
            "force_tools": true,
            // Nexus already supplies a bounded semantic neighborhood and always appends
            // `nexus_no_match`. Cactus Tool RAG could remove that abstention tool from its
            // internal top-k, so production keeps Tool RAG disabled until upstream exposes a
            // way to pin mandatory tools or our target-device eval proves an equivalent-safe path.
            "tool_rag_top_k": 0,
            "confidence_threshold": 0.0,
            "auto_handoff": false
        });
        let options = serde_json::to_string(&options).map_err(|error| error.to_string())?;
        let started = Instant::now();
        tracing::info!(
            target: "nexus::intent_tip",
            query_bytes = query.len(),
            candidate_tools = candidates.len(),
            tool_rag_top_k = 0,
            "starting local Cactus/Needle command-tip inference"
        );
        let response = {
            let runtime = self.ensure_runtime()?;
            let response = runtime.complete(&messages, &options, &tools);
            // Every command-tip request is intentionally single-shot and unrelated to the
            // preceding query. Clear Cactus model/session state between requests instead of
            // accumulating conversational KV/cache state.
            runtime.reset();
            response.map_err(|error| error.to_string())?
        };
        let elapsed_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        tracing::info!(
            target: "nexus::intent_tip",
            elapsed_ms,
            confidence = response.confidence,
            function_calls = response.function_calls.len(),
            "local Cactus/Needle command-tip inference completed"
        );
        Ok(BackendResult {
            response,
            elapsed_ms,
        })
    }
}

fn no_match_tool_schema() -> serde_json::Value {
    json!({
        "type": "function",
        "function": {
            "name": "nexus_no_match",
            "description": "Use when none of the available actions correctly matches the user's requested operation or when a required target value is missing.",
            "parameters": {
                "type": "object",
                "properties": {
                    "reason": {
                        "type": "string",
                        "enum": ["unsupported", "ambiguous", "missing_argument", "not_an_action"]
                    }
                },
                "required": ["reason"],
                "additionalProperties": false
            }
        }
    })
}

#[cfg(test)]
pub struct MockBackend {
    pub tool: String,
    pub arguments: serde_json::Value,
    pub confidence: f32,
}

#[cfg(test)]
impl IntentBackend for MockBackend {
    fn infer(
        &mut self,
        _query: &str,
        _candidates: &[&CommandRecipe],
    ) -> Result<BackendResult, String> {
        Ok(BackendResult {
            response: CompletionResponse {
                success: true,
                function_calls: vec![nexus_cactus_runtime::FunctionCall {
                    name: self.tool.clone(),
                    arguments: self.arguments.clone(),
                }],
                confidence: Some(self.confidence),
                ..CompletionResponse::default()
            },
            elapsed_ms: 1,
        })
    }
}
