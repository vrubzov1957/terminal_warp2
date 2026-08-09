use crate::{
    CommandTip, IntentTipRequest, IntentTipResult,
    backend::{CactusBackend, IntentBackend},
    catalog::{CommandRecipeCatalog, RecipeRisk},
    eligibility::IntentTipSuppressReason,
    render::render_command,
    retrieve::retrieve_candidates,
    validate::validate_arguments,
};
use flume::{Receiver, Sender};
use std::{
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum IntentTipError {
    #[error("local intent worker is unavailable")]
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct IntentTipService {
    sender: Sender<Job>,
    catalog: CommandRecipeCatalog,
}

#[derive(Debug)]
struct Job {
    request: IntentTipRequest,
    result: Sender<IntentTipResult>,
}

impl IntentTipService {
    #[must_use]
    pub fn new() -> Self {
        let catalog = CommandRecipeCatalog::built_in().unwrap_or_else(|error| {
            panic!("built-in local command recipe catalog must be valid: {error}")
        });
        let (sender, receiver) = flume::unbounded::<Job>();
        let worker_catalog = catalog.clone();
        thread::Builder::new()
            .name("nexus-cactus-needle".to_owned())
            .spawn(move || worker_loop(receiver, worker_catalog))
            .expect("spawn bounded Cactus/Needle intent worker");
        tracing::info!(
            target: "nexus::intent_tip",
            recipes = catalog.recipes().len(),
            dependencies = catalog.dependencies().len(),
            "local command-tip service initialized; Cactus/Needle model remains lazy until an eligible request"
        );
        Self { sender, catalog }
    }

    /// Returns the process-wide command-tip service. Multiple Nexus windows share one
    /// dedicated worker and therefore one lazy Cactus/Needle model instance.
    #[must_use]
    pub fn global() -> Self {
        static GLOBAL: OnceLock<IntentTipService> = OnceLock::new();
        GLOBAL.get_or_init(Self::new).clone()
    }

    pub fn request(
        &self,
        request: IntentTipRequest,
    ) -> Result<Receiver<IntentTipResult>, IntentTipError> {
        let (result, receiver) = flume::bounded(1);
        self.sender
            .send(Job { request, result })
            .map_err(|_| IntentTipError::Unavailable)?;
        Ok(receiver)
    }

    #[must_use]
    pub fn dependencies(&self) -> std::sync::Arc<Vec<String>> {
        self.catalog.dependencies()
    }
}

impl Default for IntentTipService {
    fn default() -> Self {
        Self::global()
    }
}

fn worker_loop(receiver: Receiver<Job>, catalog: CommandRecipeCatalog) {
    let mut backend = CactusBackend::default();
    let mut consecutive_slow_or_failed = 0_u8;
    let mut suspended_until: Option<Instant> = None;
    while let Ok(mut job) = receiver.recv() {
        // The UI already cancels debounce generations. Draining here adds a second bounded layer:
        // before starting a native inference, collapse any queued superseded request to newest.
        while let Ok(newer) = receiver.try_recv() {
            let _ = job
                .result
                .try_send(IntentTipResult::NoMatch(IntentTipSuppressReason::Stale));
            job = newer;
        }
        if suspended_until.is_some_and(|deadline| Instant::now() < deadline) {
            tracing::debug!(target: "nexus::intent_tip", generation = job.request.generation, "Cactus command tips suppressed by slow/error circuit breaker");
            let _ = job
                .result
                .send(IntentTipResult::NoMatch(IntentTipSuppressReason::Slow));
            continue;
        }
        suspended_until = None;
        let started = Instant::now();
        let result = process_request(&mut backend, &catalog, &job.request);
        let elapsed = started.elapsed();
        // A missing optional runtime/model is not an inference health failure. In particular,
        // source-archive replacement can temporarily remove gitignored staged artifacts while
        // the persistent Cactus cache is still valid. Keep rediscovery responsive instead of
        // turning three "Unavailable" results into a 60-second user-visible blackout.
        let unhealthy =
            result_counts_toward_circuit_breaker(&result, elapsed, job.request.slow_deadline_ms);
        if unhealthy {
            consecutive_slow_or_failed = consecutive_slow_or_failed.saturating_add(1);
            if consecutive_slow_or_failed >= job.request.circuit_breaker_failures.max(1) {
                let cooldown =
                    Duration::from_secs(job.request.circuit_breaker_cooldown_secs.max(1));
                suspended_until = Some(Instant::now() + cooldown);
                consecutive_slow_or_failed = 0;
                tracing::warn!(
                    target: "nexus::intent_tip",
                    cooldown_secs = cooldown.as_secs(),
                    "local Cactus command-tip circuit breaker opened after repeated slow/error inference"
                );
            }
        } else {
            consecutive_slow_or_failed = 0;
        }
        let _ = job.result.send(result);
    }
    tracing::info!(target: "nexus::intent_tip", "local Cactus/Needle intent worker stopped");
}

fn result_counts_toward_circuit_breaker(
    result: &IntentTipResult,
    elapsed: Duration,
    slow_deadline_ms: u64,
) -> bool {
    if matches!(result, IntentTipResult::Unavailable) {
        return false;
    }
    elapsed > Duration::from_millis(slow_deadline_ms)
        || matches!(
            result,
            IntentTipResult::NoMatch(IntentTipSuppressReason::BackendError)
        )
}

fn process_request<B: IntentBackend>(
    backend: &mut B,
    catalog: &CommandRecipeCatalog,
    request: &IntentTipRequest,
) -> IntentTipResult {
    let candidates = retrieve_candidates(catalog.recipes(), request);
    if candidates.is_empty() {
        tracing::debug!(target: "nexus::intent_tip", generation = request.generation, "no local command recipes survived retrieval/context/dependency filters");
        return IntentTipResult::NoMatch(IntentTipSuppressReason::NoRecipeCandidates);
    }
    let candidate_names = candidates
        .iter()
        .map(|recipe| recipe.id.as_str())
        .collect::<Vec<_>>();
    tracing::info!(
        target: "nexus::intent_tip",
        generation = request.generation,
        platform = request.platform.as_str(),
        shell = request.shell.as_str(),
        candidates = ?candidate_names,
        "dispatching bounded recipe set to Cactus/Needle"
    );
    let inference = match backend.infer(&request.text, &candidates) {
        Ok(inference) => inference,
        Err(error) => {
            tracing::warn!(target: "nexus::intent_tip", %error, "Cactus/Needle inference unavailable or failed");
            return IntentTipResult::Unavailable;
        }
    };
    if u64::from(inference.elapsed_ms) > request.slow_deadline_ms {
        tracing::debug!(target: "nexus::intent_tip", elapsed_ms = inference.elapsed_ms, "discarding command tip because inference missed the UI display deadline");
        return IntentTipResult::NoMatch(IntentTipSuppressReason::Slow);
    }
    if inference.response.function_calls.len() != 1 {
        return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
    }
    let call = &inference.response.function_calls[0];
    let Some(recipe) = candidates
        .iter()
        .copied()
        .find(|recipe| recipe.tool_name == call.name)
    else {
        return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
    };
    let confidence = inference.response.confidence.unwrap_or(0.0);
    let threshold = if recipe.risk == RecipeRisk::ProcessControl {
        request
            .process_control_min_confidence
            .max(request.min_confidence)
    } else {
        request.min_confidence
    };
    if !confidence.is_finite() || confidence < threshold {
        tracing::debug!(target: "nexus::intent_tip", action = %recipe.id, confidence, threshold, "Cactus command-tip match below application confidence threshold");
        return IntentTipResult::NoMatch(IntentTipSuppressReason::LowConfidence);
    }
    let arguments_value = normalize_arguments(&call.arguments);
    let arguments = match validate_arguments(recipe, &arguments_value) {
        Ok(arguments) => arguments,
        Err(error) => {
            tracing::debug!(target: "nexus::intent_tip", action = %recipe.id, %error, "Needle arguments rejected by typed validator");
            return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
        }
    };
    let command = match render_command(recipe, request.platform, request.shell, &arguments) {
        Ok(command) if command.len() <= request.max_tip_bytes => command,
        Ok(_) => return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments),
        Err(error) => {
            tracing::debug!(target: "nexus::intent_tip", action = %recipe.id, %error, "typed command renderer rejected Needle result");
            return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
        }
    };
    tracing::info!(
        target: "nexus::intent_tip",
        generation = request.generation,
        action = %recipe.id,
        confidence,
        inference_ms = inference.elapsed_ms,
        command_bytes = command.len(),
        "Cactus/Needle command tip validated and ready for UI"
    );
    IntentTipResult::Suggestion(CommandTip {
        generation: request.generation,
        action_id: recipe.id.clone().into(),
        command: command.into(),
        confidence,
        inference_ms: inference.elapsed_ms,
    })
}

fn normalize_arguments(value: &serde_json::Value) -> serde_json::Value {
    if let Some(encoded) = value.as_str()
        && let Ok(parsed) = serde_json::from_str(encoded)
    {
        return parsed;
    }
    value.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TargetPlatform, backend::MockBackend};
    use nexus_domain::ShellFamily;
    use std::{collections::HashSet, path::PathBuf, sync::Arc};

    #[test]
    fn unavailable_backend_never_opens_slow_error_circuit_breaker() {
        assert!(!result_counts_toward_circuit_breaker(
            &IntentTipResult::Unavailable,
            Duration::from_secs(5),
            250,
        ));
        assert!(result_counts_toward_circuit_breaker(
            &IntentTipResult::NoMatch(IntentTipSuppressReason::BackendError),
            Duration::from_millis(1),
            250,
        ));
    }

    fn request(text: &str) -> IntentTipRequest {
        IntentTipRequest {
            generation: 7,
            text: Arc::from(text),
            platform: TargetPlatform::MacOs,
            shell: ShellFamily::Zsh,
            cwd: Arc::new(PathBuf::from("/tmp")),
            in_git_repo: false,
            available_commands: Arc::new(HashSet::from(["lsof".to_owned(), "kill".to_owned()])),
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.80,
            slow_deadline_ms: 250,
            max_tip_bytes: 1024,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
        }
    }

    #[test]
    fn mock_tool_call_becomes_non_executing_rendered_command() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut backend = MockBackend {
            tool: "net_close_port".to_owned(),
            arguments: serde_json::json!({"port":8080}),
            confidence: 0.93,
        };
        let result = process_request(&mut backend, &catalog, &request("закрой порт 8080"));
        let IntentTipResult::Suggestion(tip) = result else {
            panic!("expected suggestion")
        };
        assert_eq!(
            tip.command.as_ref(),
            "kill -TERM $(lsof -tiTCP:8080 -sTCP:LISTEN)"
        );
    }
}
