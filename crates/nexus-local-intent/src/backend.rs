use crate::catalog::CommandRecipe;
use nexus_cactus_runtime::{CactusError, CactusRuntime, CompletionResponse};
use serde_json::json;
use std::time::Instant;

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

#[derive(Debug, Default)]
pub struct CactusBackend {
    runtime: Option<CactusRuntime>,
    permanently_unavailable: bool,
}

impl CactusBackend {
    fn ensure_runtime(&mut self) -> Result<&mut CactusRuntime, String> {
        if self.permanently_unavailable {
            return Err("Cactus runtime is unavailable for this process".to_owned());
        }
        if self.runtime.is_none() {
            match CactusRuntime::discover_and_load() {
                Ok(runtime) => self.runtime = Some(runtime),
                Err(CactusError::Unavailable(error) | CactusError::Initialization(error)) => {
                    self.permanently_unavailable = true;
                    tracing::warn!(target: "nexus::cactus", %error, "Cactus/Needle backend is unavailable; command tips degrade to existing Nexus ergonomics");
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
        let tools = serde_json::to_string(
            &candidates
                .iter()
                .map(|recipe| recipe.tool_schema())
                .collect::<Vec<_>>(),
        )
        .map_err(|error| error.to_string())?;
        let options = json!({
            "max_tokens": 96,
            "temperature": 0.0,
            "top_p": 0.0,
            "top_k": 0,
            "force_tools": true,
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
