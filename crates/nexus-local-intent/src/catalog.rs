use crate::{TargetPlatform, validate::ParameterKind};
use nexus_domain::ShellFamily;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, sync::Arc};
use thiserror::Error;

const CATALOG_TOML: &str = include_str!("../../../assets/intent/command-recipes.toml");

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RecipeRisk {
    ReadOnly,
    LocalWrite,
    ProcessControl,
    NetworkRequest,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ParameterSpec {
    #[serde(rename = "type")]
    pub kind: ParameterKind,
    #[serde(default)]
    pub required: bool,
    pub description: String,
    #[serde(default, rename = "enum")]
    pub enum_values: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RendererKind {
    Argv,
    ShellTemplate,
    PowershellTemplate,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OptionalArgGroup {
    pub parameter: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RendererSpec {
    pub platform: String,
    #[serde(default)]
    pub shells: Vec<String>,
    pub kind: RendererKind,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub optional_args: Vec<OptionalArgGroup>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CommandRecipe {
    pub id: String,
    pub tool_name: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub risk: RecipeRisk,
    pub family: String,
    #[serde(default)]
    pub semantic_tool_name: String,
    #[serde(default)]
    pub required_anchors: Vec<String>,
    #[serde(default)]
    pub confusable_with: Vec<String>,
    #[serde(default)]
    pub parameters: BTreeMap<String, ParameterSpec>,
    pub renderer: Vec<RendererSpec>,
}

impl CommandRecipe {
    #[must_use]
    pub fn model_tool_name(&self) -> &str {
        if self.semantic_tool_name.trim().is_empty() {
            &self.tool_name
        } else {
            &self.semantic_tool_name
        }
    }

    #[must_use]
    pub fn renderer_for(
        &self,
        platform: TargetPlatform,
        shell: ShellFamily,
    ) -> Option<&RendererSpec> {
        self.renderer.iter().find(|renderer| {
            renderer.platform == platform.as_str()
                && (renderer.shells.is_empty()
                    || renderer
                        .shells
                        .iter()
                        .any(|candidate| candidate == shell.as_str()))
        })
    }

    #[must_use]
    pub fn tool_schema(&self) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for (name, parameter) in &self.parameters {
            let mut schema = Map::new();
            schema.insert(
                "type".to_owned(),
                Value::String(parameter.kind.json_type().to_owned()),
            );
            schema.insert(
                "description".to_owned(),
                Value::String(parameter.description.clone()),
            );
            if !parameter.enum_values.is_empty() {
                schema.insert(
                    "enum".to_owned(),
                    Value::Array(
                        parameter
                            .enum_values
                            .iter()
                            .cloned()
                            .map(Value::String)
                            .collect(),
                    ),
                );
            }
            properties.insert(name.clone(), Value::Object(schema));
            if parameter.required {
                required.push(Value::String(name.clone()));
            }
        }
        json!({
            "type": "function",
            "function": {
                "name": self.model_tool_name(),
                "description": self.description,
                "parameters": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false
                }
            }
        })
    }
}

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("invalid built-in command recipe catalog: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("command recipe catalog schema version {0} is unsupported")]
    UnsupportedVersion(u32),
    #[error("invalid command recipe catalog: {0}")]
    Invalid(String),
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    schema_version: u32,
    recipe: Vec<CommandRecipe>,
}

#[derive(Clone, Debug)]
pub struct CommandRecipeCatalog {
    recipes: Arc<Vec<CommandRecipe>>,
    dependencies: Arc<Vec<String>>,
}

impl CommandRecipeCatalog {
    pub fn built_in() -> Result<Self, CatalogError> {
        let parsed: CatalogFile = toml::from_str(CATALOG_TOML)?;
        if parsed.schema_version != 1 {
            return Err(CatalogError::UnsupportedVersion(parsed.schema_version));
        }
        if !(15..=100).contains(&parsed.recipe.len()) {
            return Err(CatalogError::Invalid(format!(
                "expected a small curated recipe catalog, found {} entries",
                parsed.recipe.len()
            )));
        }
        let mut ids = std::collections::HashSet::new();
        let mut tools = std::collections::HashSet::new();
        let mut semantic_tools = std::collections::HashSet::new();
        let mut dependencies = std::collections::BTreeSet::new();
        for recipe in &parsed.recipe {
            if !ids.insert(recipe.id.as_str()) {
                return Err(CatalogError::Invalid(format!(
                    "duplicate recipe id {}",
                    recipe.id
                )));
            }
            if !tools.insert(recipe.tool_name.as_str()) {
                return Err(CatalogError::Invalid(format!(
                    "duplicate tool name {}",
                    recipe.tool_name
                )));
            }
            if !semantic_tools.insert(recipe.model_tool_name()) {
                return Err(CatalogError::Invalid(format!(
                    "duplicate semantic tool name {}",
                    recipe.model_tool_name()
                )));
            }
            if recipe.family.trim().is_empty() {
                return Err(CatalogError::Invalid(format!(
                    "recipe {} has no semantic family",
                    recipe.id
                )));
            }
            for anchor in &recipe.required_anchors {
                if crate::entities::EntityAnchor::from_catalog(anchor).is_none() {
                    return Err(CatalogError::Invalid(format!(
                        "recipe {} has unsupported entity anchor {anchor}",
                        recipe.id
                    )));
                }
            }
            if recipe.renderer.is_empty() {
                return Err(CatalogError::Invalid(format!(
                    "recipe {} has no renderers",
                    recipe.id
                )));
            }
            for renderer in &recipe.renderer {
                for optional in &renderer.optional_args {
                    if !recipe.parameters.contains_key(&optional.parameter) {
                        return Err(CatalogError::Invalid(format!(
                            "recipe {} renderer references unknown optional parameter {}",
                            recipe.id, optional.parameter
                        )));
                    }
                    if optional.args.is_empty() {
                        return Err(CatalogError::Invalid(format!(
                            "recipe {} has an empty optional argv group",
                            recipe.id
                        )));
                    }
                }
                dependencies.extend(renderer.requires.iter().cloned());
            }
        }
        for recipe in &parsed.recipe {
            for confusable in &recipe.confusable_with {
                if confusable == &recipe.id {
                    return Err(CatalogError::Invalid(format!(
                        "recipe {} lists itself as confusable",
                        recipe.id
                    )));
                }
                if !ids.contains(confusable.as_str()) {
                    return Err(CatalogError::Invalid(format!(
                        "recipe {} references unknown confusable action {confusable}",
                        recipe.id
                    )));
                }
            }
            for (index, renderer) in recipe.renderer.iter().enumerate() {
                for other in recipe.renderer.iter().skip(index + 1) {
                    if renderer.platform == other.platform && renderers_overlap(renderer, other) {
                        return Err(CatalogError::Invalid(format!(
                            "recipe {} has ambiguous renderers for platform {}",
                            recipe.id, renderer.platform
                        )));
                    }
                }
            }
        }
        Ok(Self {
            recipes: Arc::new(parsed.recipe),
            dependencies: Arc::new(dependencies.into_iter().collect()),
        })
    }

    #[must_use]
    pub fn recipes(&self) -> &[CommandRecipe] {
        &self.recipes
    }

    #[must_use]
    pub fn dependencies(&self) -> Arc<Vec<String>> {
        Arc::clone(&self.dependencies)
    }

    #[must_use]
    pub fn by_tool_name(&self, tool_name: &str) -> Option<&CommandRecipe> {
        self.recipes
            .iter()
            .find(|recipe| recipe.tool_name == tool_name || recipe.model_tool_name() == tool_name)
    }
}

fn renderers_overlap(left: &RendererSpec, right: &RendererSpec) -> bool {
    left.shells.is_empty()
        || right.shells.is_empty()
        || left
            .shells
            .iter()
            .any(|shell| right.shells.iter().any(|other| shell == other))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_catalog_has_curated_platform_recipes() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog parses");
        // Iteration-73 historical baseline: assert_eq!(catalog.recipes().len(), 26);
        assert!(catalog.recipes().len() >= 42);
        assert!(catalog.by_tool_name("net_close_port").is_some());
        assert!(catalog.by_tool_name("remote_ssh_connect").is_some());
        assert!(catalog.by_tool_name("docker_restart_container").is_some());
        assert!(catalog.by_tool_name("service_restart_unit").is_some());
        assert!(catalog.dependencies().iter().any(|name| name == "ffmpeg"));
        let schema = catalog
            .by_tool_name("net_close_port")
            .expect("recipe")
            .tool_schema();
        assert_eq!(schema["type"], "function");
        assert_eq!(schema["function"]["name"], "net_stop_listener_on_port");
        assert_eq!(
            schema["function"]["parameters"]["properties"]["port"]["type"],
            "integer"
        );
    }

    #[test]
    fn media_and_document_recipes_cover_all_supported_desktop_platforms() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog parses");
        let cases = [
            ("media.video_mp4", "ffmpeg"),
            ("media.probe", "ffprobe"),
            ("image.convert", "magick"),
            ("image.resize", "magick"),
            ("image.identify", "magick"),
            ("document.convert", "pandoc"),
        ];
        for (id, dependency) in cases {
            let recipe = catalog
                .recipes()
                .iter()
                .find(|recipe| recipe.id == id)
                .unwrap_or_else(|| panic!("missing recipe {id}"));
            for (platform, shell) in [
                (TargetPlatform::MacOs, ShellFamily::Zsh),
                (TargetPlatform::Linux, ShellFamily::Bash),
                (TargetPlatform::Windows, ShellFamily::PowerShell),
            ] {
                let renderer = recipe
                    .renderer_for(platform, shell)
                    .unwrap_or_else(|| panic!("{id} missing renderer for {platform:?}/{shell:?}"));
                assert!(renderer.requires.iter().any(|name| name == dependency));
            }
        }

        for id in [
            "media.video_mp4",
            "image.convert",
            "image.resize",
            "document.convert",
        ] {
            let recipe = catalog
                .recipes()
                .iter()
                .find(|recipe| recipe.id == id)
                .expect("recipe");
            assert!(
                !recipe.parameters["output"].required,
                "{id} output must be optional"
            );
        }
    }
}
