use crate::{IntentTipRequest, catalog::CommandRecipe};

pub fn retrieve_candidates<'a>(
    recipes: &'a [CommandRecipe],
    request: &IntentTipRequest,
) -> Vec<&'a CommandRecipe> {
    let lower = request.text.to_lowercase();
    let mut scored = Vec::new();
    for recipe in recipes {
        let Some(renderer) = recipe.renderer_for(request.platform, request.shell) else {
            continue;
        };
        if recipe.category == "git" && !request.in_git_repo {
            continue;
        }
        if renderer
            .requires
            .iter()
            .any(|required| !request.available_commands.contains(required))
        {
            continue;
        }
        let mut score = 0_i32;
        for keyword in recipe.keywords_en.iter().chain(&recipe.keywords_ru) {
            let keyword = keyword.to_lowercase();
            if lower.contains(&keyword) {
                score += 8 + i32::try_from(keyword.split_whitespace().count()).unwrap_or(0);
            } else if keyword
                .split_whitespace()
                .any(|word| word.len() >= 4 && lower.contains(word))
            {
                score += 2;
            }
        }
        for example in recipe.examples_en.iter().chain(&recipe.examples_ru) {
            let example = example.to_lowercase();
            let common = example
                .split_whitespace()
                .filter(|word| word.len() >= 3 && lower.contains(word))
                .count();
            score += i32::try_from(common).unwrap_or(0);
        }
        if recipe.category == "media"
            && [
                ".mov", ".mp4", ".mkv", ".webm", ".png", ".jpg", ".jpeg", ".webp",
            ]
            .iter()
            .any(|extension| lower.contains(extension))
        {
            score += 2;
        }
        if recipe.category == "network" && lower.chars().any(|ch| ch.is_ascii_digit()) {
            score += 1;
        }
        if score > 0 {
            scored.push((score, recipe.id.as_str(), recipe));
        }
    }
    scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(right.1)));
    scored
        .into_iter()
        .take(request.max_candidate_tools.clamp(1, 8))
        .map(|(_, _, recipe)| recipe)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandRecipeCatalog, TargetPlatform};
    use nexus_domain::ShellFamily;
    use std::{collections::HashSet, path::PathBuf, sync::Arc};

    #[test]
    fn media_query_retrieves_ffmpeg_recipe_without_scanning_everything() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let request = IntentTipRequest {
            generation: 1,
            text: Arc::from("convert demo.mov to mp4"),
            platform: TargetPlatform::MacOs,
            shell: ShellFamily::Zsh,
            cwd: Arc::new(PathBuf::from("/tmp")),
            in_git_repo: false,
            available_commands: Arc::new(HashSet::from(["ffmpeg".to_owned()])),
            max_candidate_tools: 8,
            min_confidence: 0.72,
            process_control_min_confidence: 0.8,
            slow_deadline_ms: 250,
            max_tip_bytes: 1024,
            circuit_breaker_failures: 3,
            circuit_breaker_cooldown_secs: 60,
        };
        let candidates = retrieve_candidates(catalog.recipes(), &request);
        assert!(
            candidates
                .iter()
                .any(|recipe| recipe.id == "media.video_mp4")
        );
        assert!(candidates.len() <= 8);
    }
}
