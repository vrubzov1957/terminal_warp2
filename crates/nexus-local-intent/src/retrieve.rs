use crate::{
    IntentTipInvocation, IntentTipRequest,
    action_router::{
        ActionRouter, ActionScore, MIN_ACTION_SIGNAL_PROBABILITY, STRONG_ACTION_MARGIN,
        STRONG_ACTION_PROBABILITY,
    },
    catalog::{CommandRecipe, RecipeRisk},
    compatibility::{
        anchors_compatible, family_probability, runtime_possible, technical_context_bonus,
        technical_context_matches,
    },
    entities::{EntityAnchor, ParsedIntentInput},
    family_router::{FamilyRouter, FamilyScore},
    tip_gate::{TipGate, TipGateScore},
};
use std::cmp::Ordering;

const FAMILY_ROUTER_TOP_K: usize = 8;
const ACTIVE_FAMILY_COUNT: usize = 2;
const ACTION_ROUTER_TOP_K: usize = 12;
const ACTIVE_ACTION_COUNT: usize = 6;
const AUTO_MIN_PROB_READ_ONLY: f32 = 0.50;
const AUTO_MIN_PROB_NETWORK: f32 = 0.45;
const AUTO_MIN_MARGIN_READ_ONLY: f32 = 0.28;
const AUTO_MIN_MARGIN_NETWORK: f32 = 0.30;
const AUTO_MIN_PROB_LOCAL_WRITE: f32 = 0.70;
const AUTO_MIN_MARGIN_LOCAL_WRITE: f32 = 0.40;
const AUTO_MIN_PROB_PROCESS_CONTROL: f32 = 0.75;
const AUTO_MIN_MARGIN_PROCESS_CONTROL: f32 = 0.45;

#[derive(Debug)]
pub struct CandidateSelection<'a> {
    pub parsed: ParsedIntentInput,
    pub gate: Vec<TipGateScore>,
    pub families: Vec<FamilyScore>,
    pub actions: Vec<ActionScore>,
    pub candidates: Vec<&'a CommandRecipe>,
}

pub fn retrieve_candidates<'a>(
    recipes: &'a [CommandRecipe],
    request: &IntentTipRequest,
) -> CandidateSelection<'a> {
    let parsed = ParsedIntentInput::parse(&request.text);
    // Product intent is intentionally decided before the semantic routers. Most ordinary editor
    // input should stop here without paying for Action/Family routing, and—more importantly—
    // without ever reaching Cactus. Explicit invocation is broader but still honors a
    // high-confidence NoTip decision unless a typed technical entity grounds the request.
    let gate = TipGate::global().rank(&request.text, &parsed);
    let has_strong_entity = parsed.has_anchor(EntityAnchor::Integer)
        || parsed.has_anchor(EntityAnchor::HostLike)
        || parsed.has_anchor(EntityAnchor::Url)
        || parsed.has_anchor(EntityAnchor::Dimensions);
    let automatic = matches!(request.invocation, IntentTipInvocation::Automatic);
    let gate_top = gate.first();
    let gate_margin = gate_top.map_or(0.0, |top| {
        (top.probability - gate.get(1).map_or(0.0, |score| score.probability)).max(0.0)
    });
    if automatic && !TipGate::global().automatic_allows(&gate) {
        tracing::debug!(
            target: "nexus::intent_tip",
            generation = request.generation,
            gate_class = ?gate_top.map(|score| score.class),
            gate_probability = gate_top.map_or(0.0, |score| score.probability),
            gate_margin,
            "learned automatic TipGate abstained before semantic routing/Cactus"
        );
        return CandidateSelection {
            parsed,
            gate,
            families: Vec::new(),
            actions: Vec::new(),
            candidates: Vec::new(),
        };
    }
    if request.invocation.is_explicit()
        && TipGate::global().explicit_hard_rejects(&gate)
        && !has_strong_entity
    {
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            abstain_reason = "tip_gate_hard_reject",
            gate_probability = gate_top.map_or(0.0, |score| score.probability),
            gate_margin,
            "explicit command-tip request classified as high-confidence no-tip chatter"
        );
        return CandidateSelection {
            parsed,
            gate,
            families: Vec::new(),
            actions: Vec::new(),
            candidates: Vec::new(),
        };
    }

    let families = FamilyRouter::global().rank(&request.text, FAMILY_ROUTER_TOP_K);
    let actions = ActionRouter::global().rank(&request.text, ACTION_ROUTER_TOP_K);
    let active_families = families
        .iter()
        .filter(|score| score.family != "other")
        .take(ACTIVE_FAMILY_COUNT)
        .map(|score| score.family.as_str())
        .collect::<Vec<_>>();
    let active_actions = actions
        .iter()
        .filter(|score| score.action_id != "other")
        .take(ACTIVE_ACTION_COUNT)
        .map(|score| score.action_id.as_str())
        .collect::<Vec<_>>();
    let top_action = actions.first();
    let second_action_probability = actions.get(1).map_or(0.0, |score| score.probability);
    let top_action_margin = top_action.map_or(0.0, |score| {
        (score.probability - second_action_probability).max(0.0)
    });
    let top_action_is_other = top_action.is_some_and(|score| score.action_id == "other");
    let action_signal_is_weak =
        top_action.is_none_or(|score| score.probability < MIN_ACTION_SIGNAL_PROBABILITY);

    let top_recipe = top_action.and_then(|score| {
        recipes
            .iter()
            .find(|recipe| recipe.id == score.action_id)
            .map(|recipe| (score, recipe))
    });
    let mut non_other_actions = actions.iter().filter(|score| score.action_id != "other");
    let leading_non_other_action = non_other_actions.next();
    let second_non_other_probability = non_other_actions
        .next()
        .map_or(0.0, |score| score.probability);
    // When "other" wins, a clearly separated secondary action is still useful as an abstention
    // signal.  We never promote it into a command here; it can only prevent an unrelated
    // anchor-free recipe from leaking through when the recognizable intent is incomplete.
    let leading_non_other_is_distinct = leading_non_other_action.is_some_and(|score| {
        score.probability >= 0.03
            && (second_non_other_probability <= f32::EPSILON
                || score.probability >= second_non_other_probability * 2.0)
    });

    // Automatic tips are selective predictions: a wrong command is much more annoying than no
    // command. Require a strong, well-separated exact action before Cactus is even called.
    // Explicit invocation deliberately relaxes this gate and lets Needle inspect a broader bounded
    // neighborhood, while the same entity/runtime/risk validators still remain authoritative.
    if automatic {
        let auto_confident = top_recipe.is_some_and(|(score, recipe)| {
            automatic_action_confident(recipe.risk, score.probability, top_action_margin)
                && anchors_compatible(recipe, &parsed)
                && runtime_possible(recipe, request)
        });
        if !auto_confident {
            tracing::debug!(
                target: "nexus::intent_tip",
                generation = request.generation,
                action = top_action.map_or("none", |score| score.action_id.as_str()),
                probability = top_action.map_or(0.0, |score| score.probability),
                margin = top_action_margin,
                "automatic command-tip selective gate abstained before Cactus inference"
            );
            return CandidateSelection {
                parsed,
                gate,
                families,
                actions,
                candidates: Vec::new(),
            };
        }
    } else if (top_action_is_other || action_signal_is_weak)
        && !has_strong_entity
        && parsed.technical_tokens.is_empty()
    {
        // Explicit invocation is intentionally broader, but completely ungrounded conversational
        // text still should not become a random command. Technical product tokens or typed
        // entities provide a bounded rescue path without language-specific runtime rules.
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            abstain_reason = "no_technical_semantic_signal",
            action = top_action.map_or("none", |score| score.action_id.as_str()),
            probability = top_action.map_or(0.0, |score| score.probability),
            "explicit command-tip request has no technical semantic signal; abstaining"
        );
        return CandidateSelection {
            parsed,
            gate,
            families,
            actions,
            candidates: Vec::new(),
        };
    }

    // A recognizable explicit intent with a mandatory entity must fail closed when that entity
    // is absent. Without this guard an incomplete request such as "ssh connect" can leak into
    // unrelated anchor-free actions from the same broad semantic neighborhood.
    if request.invocation.is_explicit()
        && let Some((score, recipe)) = top_recipe
        && score.action_id != "other"
        && score.probability >= MIN_ACTION_SIGNAL_PROBABILITY
        && !anchors_compatible(recipe, &parsed)
    {
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            abstain_reason = "required_entity_missing",
            action = %recipe.id,
            probability = score.probability,
            "explicit command-tip intent is recognizable but missing a required technical entity; abstaining before neighborhood fallback"
        );
        return CandidateSelection {
            parsed,
            gate,
            families,
            actions,
            candidates: Vec::new(),
        };
    }

    if request.invocation.is_explicit()
        && top_action_is_other
        && leading_non_other_is_distinct
        && let Some(likely) = leading_non_other_action
        && let Some(recipe) = recipes.iter().find(|recipe| recipe.id == likely.action_id)
        && !anchors_compatible(recipe, &parsed)
    {
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            abstain_reason = "required_entity_missing",
            action = %recipe.id,
            probability = likely.probability,
            "explicit command-tip intent is recognizable but missing a required technical entity; abstaining"
        );
        return CandidateSelection {
            parsed,
            gate,
            families,
            actions,
            candidates: Vec::new(),
        };
    }

    let strong_action_lock = if automatic {
        true
    } else {
        top_action.is_some_and(|score| {
            score.action_id != "other"
                && score.probability >= STRONG_ACTION_PROBABILITY
                && top_action_margin >= STRONG_ACTION_MARGIN
        })
    };

    // If a specific learned intent is strong but its factual preconditions are not satisfied,
    // fail closed instead of substituting a nearby command. This remains true in explicit mode.
    if strong_action_lock
        && let Some(score) = top_action
        && let Some(recipe) = recipes.iter().find(|recipe| recipe.id == score.action_id)
        && (!anchors_compatible(recipe, &parsed) || !runtime_possible(recipe, request))
    {
        tracing::info!(
            target: "nexus::intent_tip",
            generation = request.generation,
            abstain_reason = "entity_or_runtime_precondition",
            action = %recipe.id,
            probability = score.probability,
            anchor_compatible = anchors_compatible(recipe, &parsed),
            runtime_possible = runtime_possible(recipe, request),
            "learned command intent is missing a required entity or runtime capability; abstaining instead of substituting another action"
        );
        return CandidateSelection {
            parsed,
            gate,
            families,
            actions,
            candidates: Vec::new(),
        };
    }

    let mut scored = Vec::new();
    for recipe in recipes {
        if !runtime_possible(recipe, request) || !anchors_compatible(recipe, &parsed) {
            continue;
        }
        let action_probability = action_probability(recipe, &actions);
        let action_rank = action_rank(recipe, &actions);
        let family_probability = family_probability(recipe, &families);
        let in_active_family = active_families.contains(&recipe.family.as_str());
        let in_active_actions = active_actions.contains(&recipe.id.as_str());
        let technical_context = technical_context_matches(recipe, &parsed);
        let typed_entity_rescue = recipe.required_anchors.iter().any(|anchor| {
            matches!(
                EntityAnchor::from_catalog(anchor),
                Some(
                    EntityAnchor::Integer
                        | EntityAnchor::HostLike
                        | EntityAnchor::Url
                        | EntityAnchor::Dimensions
                )
            )
        }) && action_rank.is_some_and(|rank| rank < 8);

        if strong_action_lock {
            if top_action.is_none_or(|score| score.action_id != recipe.id) {
                continue;
            }
        } else if !(in_active_actions
            || in_active_family && action_rank.is_some_and(|rank| rank < 10)
            || technical_context && in_active_family
            || typed_entity_rescue)
        {
            continue;
        }

        let anchor_bonus = if recipe.required_anchors.is_empty() {
            0.0
        } else {
            0.03
        };
        let score = 0.65 * action_probability
            + 0.30 * family_probability
            + 0.5 * technical_context_bonus(recipe, &parsed)
            + anchor_bonus;
        scored.push((score, action_probability, recipe.id.as_str(), recipe));
    }
    scored.sort_by(|left, right| {
        right
            .0
            .partial_cmp(&left.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| right.1.partial_cmp(&left.1).unwrap_or(Ordering::Equal))
            .then_with(|| left.2.cmp(right.2))
    });
    let candidates = scored
        .into_iter()
        .take(request.max_candidate_tools.clamp(1, 8))
        .map(|(_, _, _, recipe)| recipe)
        .collect::<Vec<_>>();
    tracing::debug!(
        target: "nexus::intent_tip",
        generation = request.generation,
        entity_kinds = ?parsed.entities.iter().map(|entity| entity.kind).collect::<Vec<_>>(),
        family_top_k = ?families
            .iter()
            .take(4)
            .map(|score| (&score.family, score.probability))
            .collect::<Vec<_>>(),
        action_top_k = ?actions
            .iter()
            .take(6)
            .map(|score| (&score.action_id, score.probability))
            .collect::<Vec<_>>(),
        gate_top = ?gate_top.map(|score| (score.class, score.probability)),
        gate_margin,
        candidate_actions = ?candidates.iter().map(|recipe| recipe.id.as_str()).collect::<Vec<_>>(),
        strong_action_lock,
        action_margin = top_action_margin,
        "hybrid learned command-tip candidate selection completed"
    );
    CandidateSelection {
        parsed,
        gate,
        families,
        actions,
        candidates,
    }
}

#[must_use]
fn automatic_action_confident(risk: RecipeRisk, probability: f32, margin: f32) -> bool {
    let (min_probability, min_margin) = match risk {
        RecipeRisk::ReadOnly => (AUTO_MIN_PROB_READ_ONLY, AUTO_MIN_MARGIN_READ_ONLY),
        RecipeRisk::NetworkRequest => (AUTO_MIN_PROB_NETWORK, AUTO_MIN_MARGIN_NETWORK),
        RecipeRisk::LocalWrite => (AUTO_MIN_PROB_LOCAL_WRITE, AUTO_MIN_MARGIN_LOCAL_WRITE),
        RecipeRisk::ProcessControl => (
            AUTO_MIN_PROB_PROCESS_CONTROL,
            AUTO_MIN_MARGIN_PROCESS_CONTROL,
        ),
    };
    probability >= min_probability && margin >= min_margin
}

#[must_use]
pub(crate) fn action_probability(recipe: &CommandRecipe, actions: &[ActionScore]) -> f32 {
    actions
        .iter()
        .find(|score| score.action_id == recipe.id)
        .map_or(0.0, |score| score.probability)
}

fn action_rank(recipe: &CommandRecipe, actions: &[ActionScore]) -> Option<usize> {
    actions
        .iter()
        .position(|score| score.action_id == recipe.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandRecipeCatalog, RepositoryContext, TargetPlatform};
    use nexus_domain::ShellFamily;
    use std::{collections::HashSet, path::PathBuf, sync::Arc};

    fn request_for(text: &'static str, available: Arc<HashSet<String>>) -> IntentTipRequest {
        IntentTipRequest {
            generation: 1,
            text: Arc::from(text),
            invocation: IntentTipInvocation::Automatic,
            remote_context: false,
            platform: TargetPlatform::MacOs,
            shell: ShellFamily::Zsh,
            cwd: Arc::new(PathBuf::from("/tmp")),
            repository_context: RepositoryContext::OutsideRepository,
            available_commands: available,
            command_availability_known: true,
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.8,
            slow_deadline_ms: 250,
            max_tip_bytes: 1024,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
        }
    }

    fn explicit_request_for(
        text: &'static str,
        available: Arc<HashSet<String>>,
    ) -> IntentTipRequest {
        let mut request = request_for(text, available);
        request.invocation = IntentTipInvocation::Explicit;
        request
    }

    fn devops_commands() -> Arc<HashSet<String>> {
        Arc::new(HashSet::from([
            "lsof".to_owned(),
            "kill".to_owned(),
            "ssh".to_owned(),
            "ping".to_owned(),
            "dig".to_owned(),
            "traceroute".to_owned(),
            "netstat".to_owned(),
            "ifconfig".to_owned(),
            "ps".to_owned(),
            "head".to_owned(),
            "docker".to_owned(),
            "du".to_owned(),
            "sort".to_owned(),
        ]))
    }

    #[test]
    fn media_query_retrieves_ffmpeg_recipe_without_scanning_everything() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let selection = retrieve_candidates(
            catalog.recipes(),
            &explicit_request_for(
                "convert demo.mov to mp4",
                Arc::new(HashSet::from(["ffmpeg".to_owned()])),
            ),
        );
        assert!(
            selection
                .candidates
                .iter()
                .any(|recipe| recipe.id == "media.video_mp4")
        );
        assert!(selection.candidates.len() <= 8);
    }

    #[test]
    fn bare_port_can_never_offer_ssh_but_keeps_port_inspection() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let selection = retrieve_candidates(
            catalog.recipes(),
            &explicit_request_for("кто занимает порт 8080", devops_commands()),
        );
        assert_eq!(
            selection
                .candidates
                .first()
                .map(|recipe| recipe.id.as_str()),
            Some("net.find_port")
        );
        assert!(
            !selection
                .candidates
                .iter()
                .any(|recipe| recipe.id == "remote.ssh_connect")
        );
    }

    #[test]
    fn russian_ping_ssh_and_trace_queries_choose_the_specific_action() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let ping = retrieve_candidates(
            catalog.recipes(),
            &explicit_request_for("пропингуй адрес 8.8.8.8", devops_commands()),
        );
        assert_eq!(
            ping.candidates.first().map(|recipe| recipe.id.as_str()),
            Some("net.ping")
        );

        let ssh = retrieve_candidates(
            catalog.recipes(),
            &explicit_request_for("подключись по ssh к 8.8.8.8", devops_commands()),
        );
        assert_eq!(
            ssh.candidates.first().map(|recipe| recipe.id.as_str()),
            Some("remote.ssh_connect")
        );

        let trace = retrieve_candidates(
            catalog.recipes(),
            &explicit_request_for("трассировка до 8.8.8.8", devops_commands()),
        );
        assert_eq!(
            trace.candidates.first().map(|recipe| recipe.id.as_str()),
            Some("net.trace_route")
        );
    }

    #[test]
    fn loading_capability_cache_does_not_suppress_a_valid_strong_intent() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut loading = request_for("подключись по ssh к 8.8.8.8", Arc::new(HashSet::new()));
        loading.invocation = IntentTipInvocation::Explicit;
        loading.command_availability_known = false;
        let selection = retrieve_candidates(catalog.recipes(), &loading);
        assert_eq!(
            selection
                .candidates
                .first()
                .map(|recipe| recipe.id.as_str()),
            Some("remote.ssh_connect")
        );

        let known_missing =
            explicit_request_for("подключись по ssh к 8.8.8.8", Arc::new(HashSet::new()));
        let selection = retrieve_candidates(catalog.recipes(), &known_missing);
        assert!(selection.candidates.is_empty());
    }

    #[test]
    fn incomplete_strong_intents_abstain_instead_of_falling_through() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        for text in ["подключись по ssh", "трассировка до"] {
            let selection = retrieve_candidates(
                catalog.recipes(),
                &explicit_request_for(text, devops_commands()),
            );
            assert!(
                selection.candidates.is_empty(),
                "{text}: {:#?}",
                selection.candidates
            );
        }
    }

    #[test]
    fn docker_process_phrases_do_not_fall_back_to_host_process_list() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        for text in ["docker процессы", "доккер процессы"] {
            let selection = retrieve_candidates(
                catalog.recipes(),
                &explicit_request_for(text, devops_commands()),
            );
            assert_eq!(
                selection
                    .candidates
                    .first()
                    .map(|recipe| recipe.id.as_str()),
                Some("docker.ps"),
                "{text}"
            );
            assert!(
                !selection
                    .candidates
                    .iter()
                    .any(|recipe| recipe.id == "proc.top")
            );
        }
    }

    #[test]
    fn strong_typed_entity_rescue_survives_router_uncertainty_without_enabling_ssh_for_a_port() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let selection = retrieve_candidates(
            catalog.recipes(),
            &explicit_request_for("xyzzy frobnicate 8080", devops_commands()),
        );
        assert!(
            selection
                .candidates
                .iter()
                .any(|recipe| recipe.id == "net.find_port")
        );
        assert!(
            !selection
                .candidates
                .iter()
                .any(|recipe| recipe.id == "remote.ssh_connect")
        );
    }

    #[test]
    fn diffuse_action_signal_abstains_instead_of_guessing_an_unrelated_devops_action() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        for text in ["cargo check", "ls foo", "make build"] {
            let selection =
                retrieve_candidates(catalog.recipes(), &request_for(text, devops_commands()));
            assert!(
                selection.candidates.is_empty(),
                "{text}: {:#?}",
                selection.candidates
            );
        }
    }

    #[test]
    fn open_ended_question_abstains_before_needle_even_with_technical_token() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let selection = retrieve_candidates(
            catalog.recipes(),
            &request_for(
                "why is docker slow",
                Arc::new(HashSet::from(["docker".to_owned()])),
            ),
        );
        assert!(selection.candidates.is_empty());
    }
    #[test]
    fn automatic_mode_abstains_on_diffuse_action_signal_but_explicit_mode_can_probe() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let available = devops_commands();
        let automatic = request_for("show me stuff", Arc::clone(&available));
        assert!(
            retrieve_candidates(catalog.recipes(), &automatic)
                .candidates
                .is_empty()
        );

        let mut explicit = request_for("docker performance", available);
        explicit.invocation = IntentTipInvocation::Explicit;
        let selection = retrieve_candidates(catalog.recipes(), &explicit);
        assert!(
            selection
                .candidates
                .iter()
                .any(|recipe| recipe.family == "docker")
        );
    }

    #[test]
    fn explicit_incomplete_ssh_still_abstains_instead_of_guessing() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let mut request = request_for("подключись по ssh", devops_commands());
        request.invocation = IntentTipInvocation::Explicit;
        assert!(
            retrieve_candidates(catalog.recipes(), &request)
                .candidates
                .is_empty()
        );
    }

    #[test]
    fn precision_first_gate_can_hide_valid_docker_intent_until_explicit_invocation() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let automatic = request_for("доккер процессы", devops_commands());
        assert!(
            retrieve_candidates(catalog.recipes(), &automatic)
                .candidates
                .is_empty()
        );

        let explicit = explicit_request_for("доккер процессы", devops_commands());
        let selection = retrieve_candidates(catalog.recipes(), &explicit);
        assert_eq!(
            selection
                .candidates
                .first()
                .map(|recipe| recipe.id.as_str()),
            Some("docker.ps")
        );
    }
}
