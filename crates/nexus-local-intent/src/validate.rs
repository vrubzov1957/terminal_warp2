use crate::catalog::CommandRecipe;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ParameterKind {
    String,
    Integer,
    Port,
    Pid,
    Path,
    OutputPath,
    Url,
    Hostname,
    Duration,
    Dimensions,
    Enum,
    ContainerName,
    GitRef,
    Glob,
    RegexLiteral,
}

impl ParameterKind {
    #[must_use]
    pub const fn json_type(self) -> &'static str {
        match self {
            Self::Integer | Self::Port | Self::Pid => "integer",
            _ => "string",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypedArgument {
    String(String),
    Integer(i64),
}

impl TypedArgument {
    #[must_use]
    pub fn as_render_string(&self) -> String {
        match self {
            Self::String(value) => value.clone(),
            Self::Integer(value) => value.to_string(),
        }
    }
}

pub fn validate_arguments(
    recipe: &CommandRecipe,
    value: &Value,
) -> Result<BTreeMap<String, TypedArgument>, String> {
    let Some(object) = value.as_object() else {
        return Err("tool arguments are not a JSON object".to_owned());
    };
    reject_unknown_arguments(recipe, object)?;
    let mut result = BTreeMap::new();
    for (name, spec) in &recipe.parameters {
        let Some(value) = object.get(name) else {
            if spec.required {
                return Err(format!("missing required argument {name}"));
            }
            continue;
        };
        let typed = match spec.kind {
            ParameterKind::Integer => {
                TypedArgument::Integer(validate_integer(value, i64::MIN, i64::MAX, name)?)
            }
            ParameterKind::Port => {
                TypedArgument::Integer(validate_integer(value, 1, 65_535, name)?)
            }
            ParameterKind::Pid => {
                TypedArgument::Integer(validate_integer(value, 1, i64::from(u32::MAX), name)?)
            }
            ParameterKind::String => TypedArgument::String(validate_text(value, 1024, name)?),
            ParameterKind::Path | ParameterKind::OutputPath => {
                TypedArgument::String(validate_text(value, 2048, name)?)
            }
            ParameterKind::Url => {
                let text = validate_text(value, 2048, name)?;
                if !(text.starts_with("https://") || text.starts_with("http://")) {
                    return Err(format!("{name} must be an http(s) URL"));
                }
                TypedArgument::String(text)
            }
            ParameterKind::Hostname => TypedArgument::String(validate_hostname(value, name)?),
            ParameterKind::Duration => TypedArgument::String(validate_text(value, 64, name)?),
            ParameterKind::Dimensions => {
                let text = validate_text(value, 32, name)?;
                if !valid_dimensions(&text) {
                    return Err(format!("{name} must look like WIDTHxHEIGHT"));
                }
                TypedArgument::String(text)
            }
            ParameterKind::Enum => {
                let text = validate_text(value, 128, name)?;
                if !spec.enum_values.iter().any(|allowed| allowed == &text) {
                    return Err(format!("{name} is outside the allowed enum"));
                }
                TypedArgument::String(text)
            }
            ParameterKind::ContainerName | ParameterKind::GitRef => {
                TypedArgument::String(validate_text(value, 512, name)?)
            }
            ParameterKind::Glob | ParameterKind::RegexLiteral => {
                TypedArgument::String(validate_text(value, 1024, name)?)
            }
        };
        result.insert(name.clone(), typed);
    }
    apply_safe_defaults(recipe, &mut result);
    Ok(result)
}

fn reject_unknown_arguments(
    recipe: &CommandRecipe,
    object: &Map<String, Value>,
) -> Result<(), String> {
    for name in object.keys() {
        if !recipe.parameters.contains_key(name) {
            return Err(format!("unexpected argument {name}"));
        }
    }
    Ok(())
}

fn validate_integer(value: &Value, min: i64, max: i64, name: &str) -> Result<i64, String> {
    let integer = value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .ok_or_else(|| format!("{name} is not an integer"))?;
    if !(min..=max).contains(&integer) {
        return Err(format!("{name} is outside the allowed range"));
    }
    Ok(integer)
}

fn validate_text(value: &Value, max_bytes: usize, name: &str) -> Result<String, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{name} is not a string"))?;
    let text = text.trim();
    if text.is_empty() || text.len() > max_bytes || text.contains(['\0', '\n', '\r']) {
        return Err(format!(
            "{name} is empty, too long, or contains a control line break"
        ));
    }
    Ok(text.to_owned())
}

fn validate_hostname(value: &Value, name: &str) -> Result<String, String> {
    let text = validate_text(value, 253, name)?;
    if text
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '_'))
    {
        Ok(text)
    } else {
        Err(format!("{name} contains unsupported hostname characters"))
    }
}

fn valid_dimensions(value: &str) -> bool {
    let Some((width, height)) = value.split_once('x').or_else(|| value.split_once('X')) else {
        return false;
    };
    let Ok(width) = width.parse::<u32>() else {
        return false;
    };
    let Ok(height) = height.parse::<u32>() else {
        return false;
    };
    (1..=32_768).contains(&width) && (1..=32_768).contains(&height)
}

fn apply_safe_defaults(recipe: &CommandRecipe, arguments: &mut BTreeMap<String, TypedArgument>) {
    if arguments.contains_key("output") {
        return;
    }
    let Some(TypedArgument::String(input)) = arguments.get("input") else {
        return;
    };
    let output = match recipe.id.as_str() {
        "media.video_mp4" => replace_extension(input, "mp4"),
        "media.extract_audio" => replace_extension(input, "mp3"),
        _ => return,
    };
    arguments.insert("output".to_owned(), TypedArgument::String(output));
}

fn replace_extension(path: &str, extension: &str) -> String {
    let path = std::path::Path::new(path);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("output");
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let filename = format!("{stem}.{extension}");
    parent.map_or(filename.clone(), |parent| {
        parent.join(filename).to_string_lossy().into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CommandRecipeCatalog;

    #[test]
    fn port_is_bounded() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let recipe = catalog.by_tool_name("net_close_port").expect("recipe");
        assert!(validate_arguments(recipe, &serde_json::json!({"port": 8080})).is_ok());
        assert!(validate_arguments(recipe, &serde_json::json!({"port": 70000})).is_err());
    }
}
