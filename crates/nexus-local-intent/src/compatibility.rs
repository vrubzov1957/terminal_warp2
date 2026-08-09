use crate::{
    IntentTipRequest,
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
    if recipe.category == "git" && !request.in_git_repo {
        return false;
    }
    !renderer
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
        .split(|character| matches!(character, '.' | '_' | '-'))
        .chain(
            recipe
                .id
                .split(|character| matches!(character, '.' | '_' | '-')),
        )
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

    let router_probability = family_probability(recipe, families);
    let router_margin = router_margin_for(&recipe.family, families);
    let family_agreement = family_agreement_for(&recipe.family, families);
    if recipe.risk == crate::catalog::RecipeRisk::ProcessControl && family_agreement < 1.0 {
        return Err(
            "process-control action is not the learned router's primary semantic family".to_owned(),
        );
    }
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
}
