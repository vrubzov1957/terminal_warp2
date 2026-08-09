use crate::{
    IntentTipRequest,
    action_router::ActionScore,
    catalog::{CommandRecipe, ParameterSpec},
    entities::{ParsedIntentInput, normalize_text},
    family_router::FamilyScore,
    validate::{ParameterKind, TypedArgument},
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub struct SemanticEvidence {
    pub router_probability: f32,
    pub router_margin: f32,
    pub family_agreement: f32,
    pub required_slot_coverage: f32,
    pub grounding_ratio: f32,
}

#[must_use]
pub fn runtime_possible(recipe: &CommandRecipe, request: &IntentTipRequest) -> bool {
    let Some(renderer) = recipe.renderer_for(request.platform, request.shell) else {
        return false;
    };
    if recipe.category == "git"
        && matches!(
            request.repository_context,
            crate::RepositoryContext::OutsideRepository
        )
    {
        return false;
    }
    !request.command_availability_known
        || !renderer
            .requires
            .iter()
            .any(|required| !request.available_commands.contains(required))
}

#[must_use]
pub fn anchors_compatible(recipe: &CommandRecipe, parsed: &ParsedIntentInput) -> bool {
    recipe.required_anchors.is_empty() || parsed.has_all_anchors(&recipe.required_anchors)
}

#[must_use]
pub fn technical_context_matches(recipe: &CommandRecipe, parsed: &ParsedIntentInput) -> bool {
    recipe
        .model_tool_name()
        .split(['.', '_', '-'])
        .chain(recipe.id.split(['.', '_', '-']))
        .any(|token| parsed.technical_tokens.contains(token))
}

#[must_use]
pub fn technical_context_bonus(recipe: &CommandRecipe, parsed: &ParsedIntentInput) -> f32 {
    if technical_context_matches(recipe, parsed) {
        0.10
    } else {
        0.0
    }
}

#[must_use]
pub fn family_probability(recipe: &CommandRecipe, families: &[FamilyScore]) -> f32 {
    families
        .iter()
        .find(|score| score.family == recipe.family)
        .map_or(0.0, |score| score.probability)
}

pub fn validate_semantic_consistency(
    recipe: &CommandRecipe,
    raw_arguments: &Value,
    typed_arguments: &BTreeMap<String, TypedArgument>,
    parsed: &ParsedIntentInput,
    families: &[FamilyScore],
    actions: &[ActionScore],
) -> Result<SemanticEvidence, String> {
    if !anchors_compatible(recipe, parsed) {
        return Err("selected action is incompatible with extracted technical entities".to_owned());
    }
    let object = raw_arguments
        .as_object()
        .ok_or_else(|| "tool arguments are not an object".to_owned())?;
    let required_count = recipe
        .parameters
        .values()
        .filter(|parameter| parameter.required)
        .count();
    let required_present = recipe
        .parameters
        .iter()
        .filter(|(_, parameter)| parameter.required)
        .filter(|(name, _)| object.contains_key(name.as_str()))
        .count();
    let required_slot_coverage = if required_count == 0 {
        1.0
    } else {
        ratio(required_present, required_count)
    };
    if required_slot_coverage < 1.0 {
        return Err("required semantic slots are not covered".to_owned());
    }

    let mut grounded = 0_usize;
    let mut groundable = 0_usize;
    for (name, raw) in object {
        let Some(spec) = recipe.parameters.get(name) else {
            continue;
        };
        let Some(typed) = typed_arguments.get(name) else {
            continue;
        };
        groundable += 1;
        if argument_is_grounded(spec, raw, typed, parsed) {
            grounded += 1;
        } else {
            return Err(format!("argument {name} is not grounded in the user draft"));
        }
    }
    let grounding_ratio = if groundable == 0 {
        1.0
    } else {
        ratio(grounded, groundable)
    };

    let family_probability = family_probability(recipe, families);
    let family_margin = router_margin_for(&recipe.family, families);
    let family_agreement = family_agreement_for(&recipe.family, families);
    let action_probability = actions
        .iter()
        .find(|score| score.action_id == recipe.id)
        .map_or(0.0, |score| score.probability);
    let action_rank = actions
        .iter()
        .position(|score| score.action_id == recipe.id);
    let action_competitor = actions
        .iter()
        .filter(|score| score.action_id != recipe.id)
        .map(|score| score.probability)
        .fold(0.0_f32, f32::max);
    let action_margin = (action_probability - action_competitor).max(0.0);
    let top_action = actions.first();
    if top_action.is_some_and(|score| score.action_id == "other" && score.probability >= 0.30)
        && !parsed.has_strong_anchor()
    {
        return Err(
            "learned action router classified the draft as non-command or incomplete intent"
                .to_owned(),
        );
    }
    if action_rank.is_none_or(|rank| rank > 5) {
        return Err(
            "selected action is outside the learned top-six action neighborhood".to_owned(),
        );
    }
    if let Some(top) = top_action
        && top.action_id != "other"
        && top.probability >= 0.45
        && top.probability - actions.get(1).map_or(0.0, |score| score.probability) >= 0.18
        && top.action_id != recipe.id
    {
        return Err(
            "Needle disagreed with a high-margin action-level semantic decision".to_owned(),
        );
    }
    if matches!(
        recipe.risk,
        crate::catalog::RecipeRisk::LocalWrite | crate::catalog::RecipeRisk::ProcessControl
    ) && action_rank.is_none_or(|rank| rank > 1)
    {
        return Err(
            "state-changing action is not primary in the learned semantic neighborhood".to_owned(),
        );
    }
    // Feed the existing post-hoc calibrator a fused learned confidence instead of raw family
    // probability. The action router adds the missing within-family discrimination (ping vs DNS
    // vs traceroute, Docker list vs host process list) without changing the calibrator format.
    // The action-level router is the primary semantic authority. The broader family router is
    // deliberately advisory: it is useful evidence, but must not suppress a high-confidence
    // within-family decision such as ping vs DNS vs traceroute.
    let action_agreement = action_rank.map_or(0.0, |index| match index {
        0 => 1.0,
        1 => 0.85,
        2 => 0.70,
        3..=5 => 0.45,
        _ => 0.0,
    });
    let family_agreement = family_agreement.max(action_agreement);
    let router_probability =
        (0.75 * action_probability + 0.25 * family_probability).clamp(0.0, 1.0);
    let router_margin = (0.75 * action_margin + 0.25 * family_margin).clamp(0.0, 1.0);
    Ok(SemanticEvidence {
        router_probability,
        router_margin,
        family_agreement,
        required_slot_coverage,
        grounding_ratio,
    })
}

fn ratio(numerator: usize, denominator: usize) -> f32 {
    let numerator = u16::try_from(numerator).unwrap_or(u16::MAX);
    let denominator = u16::try_from(denominator).unwrap_or(u16::MAX).max(1);
    f32::from(numerator) / f32::from(denominator)
}

fn argument_is_grounded(
    spec: &ParameterSpec,
    raw: &Value,
    typed: &TypedArgument,
    parsed: &ParsedIntentInput,
) -> bool {
    match (spec.kind, typed) {
        (_, TypedArgument::Integer(value)) => parsed.grounded_integer(*value),
        (ParameterKind::Hostname, TypedArgument::String(value)) => parsed.grounded_host(value),
        (ParameterKind::Url, TypedArgument::String(value)) => {
            parsed.grounded_text(value)
                && parsed.entities.iter().any(|entity| {
                    entity.kind == crate::entities::TechnicalEntityKind::Url
                        && normalize_text(&entity.text) == normalize_text(value)
                })
        }
        (_, TypedArgument::String(value)) => {
            raw.as_str()
                .is_some_and(|raw| normalize_text(raw) == normalize_text(value))
                && parsed.grounded_text(value)
        }
    }
}

fn router_margin_for(family: &str, families: &[FamilyScore]) -> f32 {
    let probability = families
        .iter()
        .find(|score| score.family == family)
        .map_or(0.0, |score| score.probability);
    let competitor = families
        .iter()
        .filter(|score| score.family != family)
        .map(|score| score.probability)
        .fold(0.0_f32, f32::max);
    (probability - competitor).max(0.0)
}

fn family_agreement_for(family: &str, families: &[FamilyScore]) -> f32 {
    families
        .iter()
        .position(|score| score.family == family)
        .map_or(0.0, |index| match index {
            0 => 1.0,
            1 => 0.8,
            2 => 0.6,
            _ => 0.35,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandRecipeCatalog, entities::ParsedIntentInput};

    #[test]
    fn dominant_other_and_low_rank_actions_cannot_become_visible() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let docker = catalog.by_tool_name("docker_ps").expect("docker");
        let parsed = ParsedIntentInput::parse("why is docker slow");
        let families = vec![
            FamilyScore {
                family: "other".to_owned(),
                probability: 0.70,
            },
            FamilyScore {
                family: "docker".to_owned(),
                probability: 0.20,
            },
        ];
        let actions = vec![
            ActionScore {
                action_id: "other".to_owned(),
                probability: 0.70,
            },
            ActionScore {
                action_id: "docker.ps".to_owned(),
                probability: 0.20,
            },
        ];
        let result = validate_semantic_consistency(
            docker,
            &serde_json::json!({}),
            &BTreeMap::new(),
            &parsed,
            &families,
            &actions,
        );
        assert!(result.is_err());
    }

    #[test]
    fn ssh_recipe_rejects_bare_port_but_accepts_real_host() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let ssh = catalog.by_tool_name("remote_ssh_connect").expect("ssh");
        assert!(!anchors_compatible(
            ssh,
            &ParsedIntentInput::parse("кто занимает порт 8080")
        ));
        assert!(anchors_compatible(
            ssh,
            &ParsedIntentInput::parse("подключись по ssh к 1.2.3.4")
        ));
    }

    #[test]
    fn runtime_uses_verified_remote_platform_instead_of_local_host_platform() {
        use crate::{IntentTipInvocation, IntentTipRequest, RepositoryContext, TargetPlatform};
        use nexus_domain::ShellFamily;
        use std::{collections::HashSet, path::PathBuf, sync::Arc};

        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let service = catalog
            .by_tool_name("service_status")
            .expect("service status");
        let base = IntentTipRequest {
            generation: 1,
            text: Arc::from("show nginx service status"),
            invocation: IntentTipInvocation::Automatic,
            remote_context: true,
            platform: TargetPlatform::Linux,
            shell: ShellFamily::Bash,
            cwd: Arc::new(PathBuf::from("/srv/app")),
            repository_context: RepositoryContext::Unknown,
            available_commands: Arc::new(HashSet::new()),
            command_availability_known: false,
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.80,
            slow_deadline_ms: 250,
            max_tip_bytes: 1024,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
        };

        // Enhanced SSH intentionally leaves the remote executable catalog unknown, so a local
        // macOS PATH cannot suppress a valid Debian/Linux renderer.
        assert!(runtime_possible(service, &base));

        let local_macos = IntentTipRequest {
            remote_context: false,
            platform: TargetPlatform::MacOs,
            shell: ShellFamily::Zsh,
            repository_context: RepositoryContext::OutsideRepository,
            command_availability_known: true,
            available_commands: Arc::new(HashSet::from(["systemctl".to_owned()])),
            ..base
        };
        assert!(!runtime_possible(service, &local_macos));
    }
}
