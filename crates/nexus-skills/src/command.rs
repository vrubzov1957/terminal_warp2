use std::fmt;

const MAX_INTERNAL_COMMAND_BYTES: usize = 256 * 1024;
const MAX_INTERNAL_FIELDS: usize = 4_096;
const MAX_INTERNAL_FIELD_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SkillCliCommand {
    Browse,
    Run {
        reference: String,
        arguments: Vec<String>,
    },
    DevelopmentRun {
        directory: String,
        arguments: Vec<String>,
    },
    DevelopmentInit {
        directory: String,
    },
    DevelopmentHash {
        directory: String,
    },
    Update,
    Upgrade {
        package: Option<String>,
    },
    Install {
        reference: String,
    },
    Uninstall {
        package: String,
    },
    Tap {
        repository: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillCliParseError {
    message: String,
}

impl SkillCliParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for SkillCliParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SkillCliParseError {}

pub fn parse_skill_cli(input: &str) -> Result<Option<SkillCliCommand>, SkillCliParseError> {
    let input = input.trim();
    let known = [
        "/skill",
        "/skills",
        "/skill-dev",
        "/skill-dev-init",
        "/skill-dev-hash",
    ];
    if !known.iter().any(|command| {
        input == *command
            || input
                .strip_prefix(*command)
                .is_some_and(|rest| rest.chars().next().is_some_and(char::is_whitespace))
    }) {
        return Ok(None);
    }
    let fields = split_command_line(input)?;
    let Some((command, arguments)) = fields.split_first() else {
        return Ok(None);
    };
    match command.as_str() {
        "/skills" if arguments.is_empty() => Ok(Some(SkillCliCommand::Browse)),
        "/skill" => parse_skill(arguments).map(Some),
        "/skill-dev" => {
            let Some((directory, rest)) = arguments.split_first() else {
                return Err(SkillCliParseError::new(
                    "usage: /skill-dev <package-directory> [arguments…]",
                ));
            };
            Ok(Some(SkillCliCommand::DevelopmentRun {
                directory: directory.clone(),
                arguments: rest.to_vec(),
            }))
        }
        "/skill-dev-init" => Ok(Some(SkillCliCommand::DevelopmentInit {
            directory: exactly_one(arguments, "/skill-dev-init <directory>")?,
        })),
        "/skill-dev-hash" => Ok(Some(SkillCliCommand::DevelopmentHash {
            directory: exactly_one(arguments, "/skill-dev-hash <directory>")?,
        })),
        _ => Ok(None),
    }
}

fn parse_skill(arguments: &[String]) -> Result<SkillCliCommand, SkillCliParseError> {
    let Some((first, rest)) = arguments.split_first() else {
        return Ok(SkillCliCommand::Browse);
    };
    match first.as_str() {
        "update" => {
            ensure_empty(rest, "/skill update")?;
            Ok(SkillCliCommand::Update)
        }
        "upgrade" => {
            if rest.len() > 1 {
                return Err(SkillCliParseError::new(
                    "usage: /skill upgrade [package-name]",
                ));
            }
            Ok(SkillCliCommand::Upgrade {
                package: rest.first().cloned(),
            })
        }
        "install" => Ok(SkillCliCommand::Install {
            reference: exactly_one(rest, "/skill install <name-or-directory>")?,
        }),
        "uninstall" | "ununstall" => Ok(SkillCliCommand::Uninstall {
            package: exactly_one(rest, "/skill uninstall <package-name>")?,
        }),
        "tap" => Ok(SkillCliCommand::Tap {
            repository: exactly_one(rest, "/skill tap <repository>")?,
        }),
        _ => Ok(SkillCliCommand::Run {
            reference: first.clone(),
            arguments: rest.to_vec(),
        }),
    }
}

fn exactly_one(arguments: &[String], usage: &str) -> Result<String, SkillCliParseError> {
    if arguments.len() != 1 {
        return Err(SkillCliParseError::new(format!("usage: {usage}")));
    }
    Ok(arguments[0].clone())
}

fn ensure_empty(arguments: &[String], usage: &str) -> Result<(), SkillCliParseError> {
    if arguments.is_empty() {
        Ok(())
    } else {
        Err(SkillCliParseError::new(format!("usage: {usage}")))
    }
}

fn split_command_line(value: &str) -> Result<Vec<String>, SkillCliParseError> {
    if value.len() > MAX_INTERNAL_COMMAND_BYTES {
        return Err(SkillCliParseError::new(
            "internal skill command exceeds the 256 KiB limit",
        ));
    }
    if value
        .chars()
        .any(|character| matches!(character, '\0' | '\n' | '\r'))
    {
        return Err(SkillCliParseError::new(
            "internal skill commands may not contain control characters",
        ));
    }
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut field_started = false;
    let mut characters = value.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' && quote != Some('\'') {
            let Some(next) = characters.peek().copied() else {
                return Err(SkillCliParseError::new(
                    "unterminated quote or escape in skill command",
                ));
            };
            if next.is_whitespace() || matches!(next, '\\' | '\'' | '"') {
                current.push(characters.next().expect("peeked character"));
            } else {
                current.push('\\');
            }
            field_started = true;
            continue;
        }
        if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            } else {
                current.push(character);
            }
            field_started = true;
            continue;
        }
        if quote.is_none() && character.is_whitespace() {
            if field_started {
                validate_internal_field(&current)?;
                fields.push(std::mem::take(&mut current));
                field_started = false;
                if fields.len() > MAX_INTERNAL_FIELDS {
                    return Err(SkillCliParseError::new(
                        "internal skill command contains too many fields",
                    ));
                }
            }
            continue;
        }
        current.push(character);
        field_started = true;
        if current.len() > MAX_INTERNAL_FIELD_BYTES {
            return Err(SkillCliParseError::new(
                "internal skill command field exceeds the 64 KiB limit",
            ));
        }
    }
    if quote.is_some() {
        return Err(SkillCliParseError::new(
            "unterminated quote or escape in skill command",
        ));
    }
    if field_started {
        validate_internal_field(&current)?;
        fields.push(current);
    }
    if fields.len() > MAX_INTERNAL_FIELDS {
        return Err(SkillCliParseError::new(
            "internal skill command contains too many fields",
        ));
    }
    Ok(fields)
}

fn validate_internal_field(value: &str) -> Result<(), SkillCliParseError> {
    if value.len() > MAX_INTERNAL_FIELD_BYTES {
        Err(SkillCliParseError::new(
            "internal skill command field exceeds the 64 KiB limit",
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_run_with_quoted_path() {
        assert_eq!(
            parse_skill_cli("/skill './Media Tool' --fast").expect("parse"),
            Some(SkillCliCommand::Run {
                reference: "./Media Tool".to_owned(),
                arguments: vec!["--fast".to_owned()],
            })
        );
    }

    #[test]
    fn parses_development_commands() {
        assert_eq!(
            parse_skill_cli("/skill-dev-init demo").expect("parse"),
            Some(SkillCliCommand::DevelopmentInit {
                directory: "demo".to_owned(),
            })
        );
    }

    #[test]
    fn preserves_empty_arguments_and_windows_style_backslashes() {
        assert_eq!(
            parse_skill_cli(r#"/skill demo "" "C:\Users\Name\file.txt""#).expect("parse"),
            Some(SkillCliCommand::Run {
                reference: "demo".to_owned(),
                arguments: vec![String::new(), r"C:\Users\Name\file.txt".to_owned()],
            })
        );
    }

    #[test]
    fn leaves_regular_shell_commands_alone() {
        assert_eq!(parse_skill_cli("printf /skill").expect("parse"), None);
    }
}
