//! What the Add server dialog reads from text: a command line, a secret's
//! name, and the JSON a server's docs give.
use crate::ai::tools::ServerConfig;

/// A command line split like a shell would: spaces separate, quotes group.
pub(super) fn split_command(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

pub(super) fn join_command(config: &ServerConfig) -> String {
    let quote = |word: &String| {
        if word.contains(' ') {
            format!("\"{word}\"")
        } else {
            word.clone()
        }
    };
    config
        .command
        .iter()
        .chain(&config.args)
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The variable a secret header or value is kept under, such as AUTHORIZATION.
pub(super) fn variable(key: &str) -> String {
    let name: String = key
        .to_ascii_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if crate::ai::tools::is_variable(&name) {
        name
    } else {
        format!("_{name}")
    }
}

/// A value from a server's docs or an agent's config may be a token, so it is
/// kept as a secret unless it only refers to a variable.
pub(super) fn literal(value: &str) -> bool {
    !value.contains("${")
}

/// The server a pasted snippet describes: `{"mcpServers": {name: config}}`,
/// `{name: config}` or a bare config.
pub(super) fn parse_pasted(text: &str) -> Option<(Option<String>, ServerConfig)> {
    let value: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    if let Some(config) = ServerConfig::parse(&value) {
        return Some((None, config));
    }
    let servers = value
        .get("mcpServers")
        .or(value.get("servers"))
        .unwrap_or(&value);
    let (name, config) = servers.as_object()?.iter().next()?;
    Some((Some(name.clone()), ServerConfig::parse(config)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_split_like_a_shell() {
        assert_eq!(
            split_command(r#"npx -y "@scope/my server" --port 3000"#),
            ["npx", "-y", "@scope/my server", "--port", "3000"]
        );
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn pasted_docs_fill_the_form() {
        let (name, config) =
            parse_pasted(r#"{"mcpServers": {"linear": {"url": "https://mcp.linear.app/mcp"}}}"#)
                .unwrap();
        assert_eq!(name.as_deref(), Some("linear"));
        assert_eq!(config.url.as_deref(), Some("https://mcp.linear.app/mcp"));
        let (name, config) =
            parse_pasted(r#"{"command": "npx", "args": ["-y", "@upstash/context7-mcp"]}"#).unwrap();
        assert_eq!(
            (name, config.summary()),
            (None, "npx -y @upstash/context7-mcp".to_string())
        );
        assert!(parse_pasted("not json").is_none());
    }

    #[test]
    fn a_pasted_token_is_a_secret_and_a_variable_is_not() {
        assert!(literal("Bearer ghp_1"));
        assert!(!literal("Bearer ${GITHUB_TOKEN}"));
    }

    #[test]
    fn secret_names_are_shouting_snake_case() {
        assert_eq!(variable("Authorization"), "AUTHORIZATION");
        assert_eq!(variable("X-Api-Key"), "X_API_KEY");
        assert_eq!(variable("2FA-Token"), "_2FA_TOKEN");
    }
}
