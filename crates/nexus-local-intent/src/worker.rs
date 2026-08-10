use crate::{
    CommandTip, IntentTipRequest, IntentTipResult,
    backend::{CactusBackend, IntentBackend},
    catalog::CommandRecipeCatalog,
    compatibility::validate_semantic_consistency,
    confidence::{ConfidenceFeatures, IntentConfidenceCalibrator},
    eligibility::IntentTipSuppressReason,
    render::render_command,
    retrieve::retrieve_candidates,
    validate::validate_arguments,
};
use flume::{Receiver, Sender};
use std::{
    sync::{Arc, Mutex, OnceLock},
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
    wake_sender: Sender<()>,
    latest_job: Arc<Mutex<Option<Job>>>,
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
        // Parse these release artifacts before spawning the worker so corrupt router/calibrator
        // assets fail development/release validation immediately rather than on the first keypress.
        let _ = crate::family_router::FamilyRouter::global();
        let _ = crate::action_router::ActionRouter::global();
        let _ = crate::tip_gate::TipGate::global();
        let _ = IntentConfidenceCalibrator::global();
        // One wake token plus one replaceable latest-job slot implements the architectural
        // invariant "one inference in flight + one latest pending request" without blocking the
        // GPUI input path or allowing an unbounded queue to accumulate while Cactus is busy.
        let (wake_sender, wake_receiver) = flume::bounded::<()>(1);
        let latest_job = Arc::new(Mutex::new(None));
        let worker_latest_job = Arc::clone(&latest_job);
        let worker_catalog = catalog.clone();
        thread::Builder::new()
            .name("nexus-cactus-needle".to_owned())
            .spawn(move || worker_loop(&wake_receiver, &worker_latest_job, &worker_catalog))
            .expect("spawn bounded Cactus/Needle intent worker");
        tracing::info!(
            target: "nexus::intent_tip",
            recipes = catalog.recipes().len(),
            dependencies = catalog.dependencies().len(),
            semantic_router = "tip-gate-v1 + family-router-v1 + canonicalized-action-router-v1",
            "local command-tip service initialized; Cactus/Needle model remains lazy until an eligible request"
        );
        Self {
            wake_sender,
            latest_job,
            catalog,
        }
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
        let job = Job { request, result };
        let stale = {
            let mut slot = lock_latest_job(&self.latest_job);
            slot.replace(job)
        };
        if let Some(stale) = stale {
            let _ = stale
                .result
                .try_send(IntentTipResult::NoMatch(IntentTipSuppressReason::Stale));
        }
        match self.wake_sender.try_send(()) {
            Ok(()) | Err(flume::TrySendError::Full(())) => Ok(receiver),
            Err(flume::TrySendError::Disconnected(())) => {
                let _ = lock_latest_job(&self.latest_job).take();
                Err(IntentTipError::Unavailable)
            }
        }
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

fn worker_loop(
    wake_receiver: &Receiver<()>,
    latest_job: &Mutex<Option<Job>>,
    catalog: &CommandRecipeCatalog,
) {
    let mut backend = CactusBackend::default();
    let mut consecutive_slow_or_failed = 0_u8;
    let mut suspended_until: Option<Instant> = None;
    while wake_receiver.recv().is_ok() {
        let Some(job) = lock_latest_job(latest_job).take() else {
            continue;
        };
        if suspended_until.is_some_and(|deadline| Instant::now() < deadline) {
            tracing::debug!(target: "nexus::intent_tip", generation = job.request.generation, "Cactus command tips suppressed by slow/error circuit breaker");
            let _ = job
                .result
                .send(IntentTipResult::NoMatch(IntentTipSuppressReason::Slow));
            continue;
        }
        suspended_until = None;
        let started = Instant::now();
        let result = process_request(&mut backend, catalog, &job.request);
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

fn lock_latest_job(slot: &Mutex<Option<Job>>) -> std::sync::MutexGuard<'_, Option<Job>> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    tracing::debug!(
        target: "nexus::intent_tip",
        generation = request.generation,
        invocation = ?request.invocation,
        request_text = %request.text,
        request_bytes = request.text.len(),
        platform = request.platform.as_str(),
        shell = request.shell.as_str(),
        cwd = %request.cwd.display(),
        remote_context = request.remote_context,
        command_availability_known = request.command_availability_known,
        available_commands = request.available_commands.len(),
        "Cactus command-tip request entered local semantic routing"
    );
    let selection = retrieve_candidates(catalog.recipes(), request);
    if selection.candidates.is_empty() {
        let gate_top = selection.gate.first();
        let family_top = selection.families.first();
        let action_top = selection.actions.first();
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            invocation = ?request.invocation,
            platform = request.platform.as_str(),
            shell = request.shell.as_str(),
            gate_class = ?gate_top.map(|score| score.class),
            gate_probability = gate_top.map_or(0.0, |score| score.probability),
            top_family = family_top.map_or("<none>", |score| score.family.as_str()),
            top_family_probability = family_top.map_or(0.0, |score| score.probability),
            top_action = action_top.map_or("<none>", |score| score.action_id.as_str()),
            top_action_probability = action_top.map_or(0.0, |score| score.probability),
            technical_tokens = selection.parsed.technical_tokens.len(),
            "no local command recipes survived learned routing/entity/context filters"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::NoRecipeCandidates);
    }
    let candidate_names = selection
        .candidates
        .iter()
        .map(|recipe| recipe.id.as_str())
        .collect::<Vec<_>>();
    let gate_top = selection.gate.first();
    let gate_margin = gate_top.map_or(0.0, |top| {
        (top.probability - selection.gate.get(1).map_or(0.0, |score| score.probability)).max(0.0)
    });
    tracing::info!(
        target: "nexus::intent_tip",
        generation = request.generation,
        platform = request.platform.as_str(),
        shell = request.shell.as_str(),
        invocation = ?request.invocation,
        gate_class = ?gate_top.map(|score| score.class),
        gate_probability = gate_top.map_or(0.0, |score| score.probability),
        gate_margin,
        candidates = ?candidate_names,
        "dispatching semantic action neighborhood to Cactus/Needle"
    );
    let inference = match backend.infer(&request.text, &selection.candidates) {
        Ok(inference) => inference,
        Err(error) => {
            tracing::warn!(target: "nexus::intent_tip", %error, "Cactus/Needle inference unavailable or failed");
            return IntentTipResult::Unavailable;
        }
    };
    if u64::from(inference.elapsed_ms) > request.slow_deadline_ms {
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            invocation = ?request.invocation,
            elapsed_ms = inference.elapsed_ms,
            deadline_ms = request.slow_deadline_ms,
            function_calls = inference.response.function_calls.len(),
            first_tool = inference
                .response
                .function_calls
                .first()
                .map_or("<none>", |call| call.name.as_str()),
            needle_confidence = inference.response.confidence,
            "discarding otherwise-completed local Cactus result because it missed the UI display deadline"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::Slow);
    }
    if inference.response.function_calls.len() != 1 {
        tracing::debug!(
            target: "nexus::intent_tip",
            generation = request.generation,
            function_calls = inference.response.function_calls.len(),
            "Needle response rejected because exactly one function call is required"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
    }
    let call = &inference.response.function_calls[0];
    tracing::debug!(
        target: "nexus::intent_tip",
        generation = request.generation,
        tool = %call.name,
        arguments = ?call.arguments,
        needle_confidence = inference.response.confidence,
        "Needle selected function call before Nexus validation"
    );
    if call.name == "nexus_no_match" {
        tracing::debug!(
            target: "nexus::intent_tip",
            generation = request.generation,
            reason = ?call.arguments.get("reason"),
            "Needle explicitly abstained from the current semantic action neighborhood"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::ModelNoMatch);
    }
    let Some(recipe) = selection
        .candidates
        .iter()
        .copied()
        .find(|recipe| recipe.model_tool_name() == call.name)
    else {
        tracing::debug!(
            target: "nexus::intent_tip",
            tool = %call.name,
            "Needle returned a tool outside the bounded semantic candidate set"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
    };
    let needle_confidence = inference.response.confidence.unwrap_or(0.0);
    if !needle_confidence.is_finite() {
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
    let evidence = match validate_semantic_consistency(
        recipe,
        &arguments_value,
        &arguments,
        &selection.parsed,
        &selection.families,
        &selection.actions,
    ) {
        Ok(evidence) => evidence,
        Err(error) => {
            tracing::debug!(
                target: "nexus::intent_tip",
                action = %recipe.id,
                %error,
                "Needle result rejected by semantic/entity grounding validator"
            );
            return IntentTipResult::NoMatch(IntentTipSuppressReason::SemanticMismatch);
        }
    };
    let calibrator = IntentConfidenceCalibrator::global();
    let calibrated_confidence = calibrator.score(ConfidenceFeatures {
        router_probability: evidence.router_probability,
        router_margin: evidence.router_margin,
        family_agreement: evidence.family_agreement,
        required_slot_coverage: evidence.required_slot_coverage,
        grounding_ratio: evidence.grounding_ratio,
        needle_confidence,
    });
    let threshold = calibrator.threshold(
        recipe.risk,
        request.min_confidence,
        request.process_control_min_confidence,
    );
    if !calibrated_confidence.is_finite() || calibrated_confidence < threshold {
        tracing::debug!(
            target: "nexus::intent_tip",
            action = %recipe.id,
            needle_confidence,
            calibrated_confidence,
            threshold,
            router_probability = evidence.router_probability,
            router_margin = evidence.router_margin,
            grounding_ratio = evidence.grounding_ratio,
            "semantic command-tip decision below application calibrated precision threshold"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::LowConfidence);
    }
    let command = match render_command(recipe, request.platform, request.shell, &arguments) {
        Ok(command) if command.len() <= request.max_tip_bytes => command,
        Ok(_) => return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments),
        Err(error) => {
            tracing::debug!(target: "nexus::intent_tip", action = %recipe.id, %error, "typed command renderer rejected Needle result");
            return IntentTipResult::NoMatch(IntentTipSuppressReason::InvalidArguments);
        }
    };
    if command
        .split_ascii_whitespace()
        .eq(request.text.trim().split_ascii_whitespace())
    {
        tracing::debug!(
            target: "nexus::intent_tip",
            action = %recipe.id,
            "suppressing command tip because the draft is already the rendered shell command"
        );
        return IntentTipResult::NoMatch(IntentTipSuppressReason::KnownCommand);
    }
    tracing::info!(
        target: "nexus::intent_tip",
        generation = request.generation,
        action = %recipe.id,
        needle_confidence,
        calibrated_confidence,
        inference_ms = inference.elapsed_ms,
        command_bytes = command.len(),
        "Cactus/Needle semantic command tip validated and ready for UI"
    );
    IntentTipResult::Suggestion(CommandTip {
        generation: request.generation,
        action_id: recipe.id.clone().into(),
        command: command.into(),
        confidence: calibrated_confidence,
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
    use crate::{IntentTipInvocation, RepositoryContext, TargetPlatform, backend::MockBackend};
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
            invocation: IntentTipInvocation::Automatic,
            remote_context: false,
            platform: TargetPlatform::MacOs,
            shell: ShellFamily::Zsh,
            cwd: Arc::new(PathBuf::from("/tmp")),
            repository_context: RepositoryContext::OutsideRepository,
            available_commands: Arc::new(HashSet::from([
                "lsof".to_owned(),
                "kill".to_owned(),
                "ssh".to_owned(),
                "docker".to_owned(),
                "git".to_owned(),
            ])),
            command_availability_known: true,
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.80,
            slow_deadline_ms: 250,
            max_tip_bytes: 1024,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
        }
    }

    fn explicit_request(text: &str) -> IntentTipRequest {
        let mut request = request(text);
        request.invocation = IntentTipInvocation::Explicit;
        request
    }

    #[test]
    fn mock_tool_call_becomes_non_executing_rendered_command() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut backend = MockBackend {
            tool: "net_stop_listener_on_port".to_owned(),
            arguments: serde_json::json!({"port":8080}),
            confidence: 1.0,
        };
        let result = process_request(
            &mut backend,
            &catalog,
            &explicit_request("закрой порт 8080"),
        );
        let IntentTipResult::Suggestion(tip) = result else {
            panic!("expected suggestion")
        };
        assert_eq!(
            tip.command.as_ref(),
            "kill -TERM $(lsof -tiTCP:8080 -sTCP:LISTEN)"
        );
    }

    #[test]
    fn already_rendered_shell_command_is_not_recommended_again() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut backend = MockBackend {
            tool: "git_show_diff".to_owned(),
            arguments: serde_json::json!({}),
            confidence: 1.0,
        };
        let mut request = request("git diff");
        request.repository_context = RepositoryContext::InsideRepository;
        let result = process_request(&mut backend, &catalog, &request);
        assert!(
            !matches!(result, IntentTipResult::Suggestion(_)),
            "an already-rendered shell command must never become a command tip: {result:?}"
        );
    }

    #[test]
    fn no_match_tool_is_a_normal_abstention() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut backend = MockBackend {
            tool: "nexus_no_match".to_owned(),
            arguments: serde_json::json!({"reason":"unsupported"}),
            confidence: 1.0,
        };
        let result = process_request(
            &mut backend,
            &catalog,
            &explicit_request("закрой порт 8080"),
        );
        assert_eq!(
            result,
            IntentTipResult::NoMatch(IntentTipSuppressReason::ModelNoMatch)
        );
    }

    #[test]
    fn bare_port_query_cannot_be_rendered_as_ssh_even_if_backend_tries() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut backend = MockBackend {
            tool: "remote_open_ssh_session".to_owned(),
            arguments: serde_json::json!({"host":"8080"}),
            confidence: 1.0,
        };
        let result = process_request(&mut backend, &catalog, &request("кто занимает порт 8080"));
        assert!(
            !matches!(result, IntentTipResult::Suggestion(_)),
            "a bare port must never be rendered as an SSH command: {result:?}"
        );
    }
}
