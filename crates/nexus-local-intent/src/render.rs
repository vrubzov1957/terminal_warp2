use crate::{
    TargetPlatform,
    catalog::{CommandRecipe, RendererKind},
    validate::TypedArgument,
};
use nexus_domain::ShellFamily;
use std::collections::BTreeMap;

pub fn render_command(
    recipe: &CommandRecipe,
    platform: TargetPlatform,
    shell: ShellFamily,
    arguments: &BTreeMap<String, TypedArgument>,
) -> Result<String, String> {
    let renderer = recipe
        .renderer_for(platform, shell)
        .ok_or_else(|| "recipe has no renderer for the target platform/shell".to_owned())?;
    match renderer.kind {
        RendererKind::Argv => {
            let program = renderer
                .program
                .as_deref()
                .ok_or_else(|| "argv renderer is missing program".to_owned())?;
            let optional_capacity = renderer
                .optional_args
                .iter()
                .map(|group| group.args.len())
                .sum::<usize>();
            let mut parts = Vec::with_capacity(renderer.args.len() + optional_capacity + 1);
            parts.push(quote_for_shell(program, shell));
            for group in &renderer.optional_args {
                if !arguments.contains_key(&group.parameter) {
                    continue;
                }
                for argument in &group.args {
                    let raw = substitute_raw(argument, arguments)?;
                    parts.push(quote_for_shell(&raw, shell));
                }
            }
            for argument in &renderer.args {
                let raw = substitute_raw(argument, arguments)?;
                parts.push(quote_for_shell(&raw, shell));
            }
            Ok(parts.join(" "))
        }
        RendererKind::ShellTemplate | RendererKind::PowershellTemplate => {
            let template = renderer
                .template
                .as_deref()
                .ok_or_else(|| "template renderer is missing template".to_owned())?;
            substitute_escaped(template, arguments, shell)
        }
    }
}

fn substitute_raw(
    template: &str,
    arguments: &BTreeMap<String, TypedArgument>,
) -> Result<String, String> {
    let mut output = template.to_owned();
    for (name, value) in arguments {
        output = output.replace(&format!("{{{{{name}}}}}"), &value.as_render_string());
    }
    reject_unresolved_placeholders(&output)?;
    Ok(output)
}

fn substitute_escaped(
    template: &str,
    arguments: &BTreeMap<String, TypedArgument>,
    shell: ShellFamily,
) -> Result<String, String> {
    let mut output = template.to_owned();
    for (name, value) in arguments {
        let raw = value.as_render_string();
        let escaped = match value {
            TypedArgument::Integer(_) => raw,
            TypedArgument::String(_) => quote_for_shell(&raw, shell),
        };
        output = output.replace(&format!("{{{{{name}}}}}"), &escaped);
    }
    reject_unresolved_placeholders(&output)?;
    Ok(output)
}

fn reject_unresolved_placeholders(output: &str) -> Result<(), String> {
    if output.contains("{{") || output.contains("}}") {
        Err("renderer contains an unresolved placeholder".to_owned())
    } else if output.contains(['\0', '\n', '\r']) {
        Err("rendered command contains a control line break".to_owned())
    } else if output.len() > 1024 {
        Err("rendered command exceeds the bounded command tip size".to_owned())
    } else {
        Ok(())
    }
}

fn quote_for_shell(value: &str, shell: ShellFamily) -> String {
    match shell {
        // `cmd.exe` never falls back to POSIX quoting; its generated actions are out of MVP scope,
        // but if a caller reaches here the Windows double-quote form is the conservative choice.
        ShellFamily::PowerShell | ShellFamily::Cmd => powershell_quote(value),
        ShellFamily::Zsh | ShellFamily::Bash | ShellFamily::Fish | ShellFamily::Unknown => {
            posix_quote(value)
        }
    }
}

fn posix_quote(value: &str) -> String {
    if safe_unquoted(value) {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn powershell_quote(value: &str) -> String {
    if safe_unquoted(value) {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "''"))
}

fn safe_unquoted(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '_' | '-' | '.' | '/' | ':' | '@' | '+' | '=')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandRecipeCatalog, validate::validate_arguments};

    #[test]
    fn ssh_renderer_inserts_optional_port_before_host() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let recipe = catalog.by_tool_name("remote_ssh_connect").expect("recipe");
        let arguments =
            validate_arguments(recipe, &serde_json::json!({"host":"1.2.3.4","port":2222}))
                .expect("arguments");
        let command = render_command(recipe, TargetPlatform::MacOs, ShellFamily::Zsh, &arguments)
            .expect("render");
        assert_eq!(command, "ssh -p 2222 1.2.3.4");
    }

    #[test]
    fn argv_renderer_quotes_spaces_in_paths() {
        let catalog = CommandRecipeCatalog::built_in().expect("catalog");
        let recipe = catalog.by_tool_name("media_video_mp4").expect("recipe");
        let arguments = validate_arguments(
            recipe,
            &serde_json::json!({"input":"My Video.mov","output":"My Video.mp4"}),
        )
        .expect("arguments");
        let command = render_command(recipe, TargetPlatform::MacOs, ShellFamily::Zsh, &arguments)
            .expect("render");
        assert!(command.contains("'My Video.mov'"));
        assert!(command.contains("'My Video.mp4'"));
    }
}
