use crate::{
    IntentTipRequest,
    catalog::CommandRecipe,
    compatibility::{
        anchors_compatible, family_probability, runtime_possible, technical_context_bonus,
        technical_context_matches,
    },
    entities::{EntityAnchor, ParsedIntentInput},
    family_router::{FamilyRouter, FamilyScore},
};
use std::cmp::Ordering;

const FAMILY_ROUTER_TOP_K: usize = 8;
const ACTIVE_FAMILY_COUNT: usize = 2;
const OTHER_ABSTAIN_PROBABILITY: f32 = 0.55;

#[derive(Debug)]
pub struct CandidateSelection<'a> {
    pub parsed: ParsedIntentInput,
    pub families: Vec<FamilyScore>,
    pub candidates: Vec<&'a CommandRecipe>,
}

pub fn retrieve_candidates<'a>(
    recipes: &'a [CommandRecipe],
    request: &IntentTipRequest,
) -> CandidateSelection<'a> {
    let parsed = ParsedIntentInput::parse(&request.text);
    let families = FamilyRouter::global().rank(&request.text, FAMILY_ROUTER_TOP_K);
    let active_families = families
        .iter()
        .filter(|score| score.family != "other")
        .take(ACTIVE_FAMILY_COUNT)
        .map(|score| score.family.as_str())
        .collect::<Vec<_>>();
    let top_is_other = families.first().is_some_and(|score| {
        score.family == "other" && score.probability >= OTHER_ABSTAIN_PROBABILITY
    });
    let has_strong_entity_rescue = parsed.has_anchor(EntityAnchor::Integer)
        || parsed.has_anchor(EntityAnchor::HostLike)
        || parsed.has_anchor(EntityAnchor::Url)
        || parsed.has_anchor(EntityAnchor::Dimensions);
    let has_technical_context = !parsed.technical_tokens.is_empty();

    // "other" is an application abstention signal, not an authority boundary. A multilingual
    // router can miss an otherwise unambiguous DevOps request, while language-neutral entities
    // (IP/host/port/URL/dimensions) and technical product tokens remain trustworthy facts. Keep
    // those narrow rescue paths alive and let the semantic validator/calibrator decide whether a
    // visible tip is safe. This avoids reintroducing per-language keyword rules.
    if top_is_other && !has_strong_entity_rescue {
        tracing::debug!(
            target: "nexus::intent_tip",
            generation = request.generation,
            top_family = "other",
            probability = families.first().map_or(0.0, |score| score.probability),
            technical_context = has_technical_context,
            "learned intent router abstained before Cactus inference"
        );
        return CandidateSelection {
            parsed,
            families,
            candidates: Vec::new(),
        };
    }

    let mut scored = Vec::new();
    for recipe in recipes {
        if !runtime_possible(recipe, request) || !anchors_compatible(recipe, &parsed) {
            continue;
        }
        let probability = family_probability(recipe, &families);
        let in_active_family = active_families.contains(&recipe.family.as_str());
        let strong_entity_rescue = recipe.required_anchors.iter().any(|anchor| {
            matches!(
                EntityAnchor::from_catalog(anchor),
                Some(
                    EntityAnchor::Integer
                        | EntityAnchor::HostLike
                        | EntityAnchor::Url
                        | EntityAnchor::Dimensions
                )
            )
        });
        let technical_context_rescue = technical_context_matches(recipe, &parsed);

        if !in_active_family && !strong_entity_rescue && !technical_context_rescue {
            continue;
        }

        let anchor_bonus = if recipe.required_anchors.is_empty() {
            0.0
        } else {
            0.20
        };
        let rescue_penalty = if in_active_family { 0.0 } else { 0.08 };
        let score =
            probability + anchor_bonus + technical_context_bonus(recipe, &parsed) - rescue_penalty;
        scored.push((score, recipe.id.as_str(), recipe));
    }
    scored.sort_by(|left, right| {
        right
            .0
            .partial_cmp(&left.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.1.cmp(right.1))
    });
    let candidates = scored
        .into_iter()
        .take(request.max_candidate_tools.clamp(1, 8))
        .map(|(_, _, recipe)| recipe)
        .collect::<Vec<_>>();
    tracing::debug!(
        target: "nexus::intent_tip",
        generation = request.generation,
        entity_kinds = ?parsed.entities.iter().map(|entity| entity.kind).collect::<Vec<_>>(),
        family_top_k = ?families.iter().take(4).map(|score| (&score.family, score.probability)).collect::<Vec<_>>(),
        candidate_actions = ?candidates.iter().map(|recipe| recipe.id.as_str()).collect::<Vec<_>>(),
        top_is_other,
        strong_entity_rescue = has_strong_entity_rescue,
        technical_context_rescue = has_technical_context,
        "semantic command-tip candidate selection completed"
    );
    CandidateSelection {
        parsed,
        families,
        candidates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandRecipeCatalog, TargetPlatform};
    use nexus_domain::ShellFamily;
    use std::{collections::HashSet, path::PathBuf, sync::Arc};

    fn request_for(text: &'static str, available: Arc<HashSet<String>>) -> IntentTipRequest {
        IntentTipRequest {
            generation: 1,
            text: Arc::from(text),
            platform: TargetPlatform::MacOs,
            shell: ShellFamily::Zsh,
            cwd: Arc::new(PathBuf::from("/tmp")),
            in_git_repo: false,
            available_commands: available,
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.8,
            slow_deadline_ms: 250,
            max_tip_bytes: 1024,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
            tool_rag_top_k: 0,
        }
    }

    #[test]
    fn media_query_retrieves_ffmpeg_recipe_without_scanning_everything() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let selection = retrieve_candidates(
            catalog.recipes(),
            &request_for(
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
        let available = Arc::new(HashSet::from([
            "lsof".to_owned(),
            "kill".to_owned(),
            "ssh".to_owned(),
            "ps".to_owned(),
            "head".to_owned(),
        ]));
        let selection = retrieve_candidates(
            catalog.recipes(),
            &request_for("кто занимает порт 8080", available),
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
    fn russian_ping_and_ssh_queries_keep_their_semantic_recipe_narrow() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let available = Arc::new(HashSet::from([
            "ping".to_owned(),
            "ssh".to_owned(),
            "dig".to_owned(),
        ]));

        let ping = retrieve_candidates(
            catalog.recipes(),
            &request_for("пропингуй адрес 8.8.8.8", Arc::clone(&available)),
        );
        assert_eq!(
            ping.candidates.first().map(|recipe| recipe.id.as_str()),
            Some("net.ping")
        );

        let ssh = retrieve_candidates(
            catalog.recipes(),
            &request_for("подключись к ssh серверу 1.2.3.4", available),
        );
        assert!(
            ssh.candidates
                .iter()
                .any(|recipe| recipe.id == "remote.ssh_connect")
        );
    }

    #[test]
    fn strong_typed_entity_rescue_survives_router_abstention_without_enabling_ssh() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let available = Arc::new(HashSet::from([
            "lsof".to_owned(),
            "kill".to_owned(),
            "ssh".to_owned(),
            "ps".to_owned(),
            "head".to_owned(),
        ]));
        // Deliberately use an utterance outside the trained language set. The exact words are not
        // important; the bare integer is a language-neutral rescue signal, but never a HostLike.
        let selection = retrieve_candidates(
            catalog.recipes(),
            &request_for("xyzzy frobnicate 8080", available),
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
    fn open_ended_question_abstains_before_needle() {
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
}
