//! Log and error redaction.
//!
//! Two layers of protection are applied before text leaves the core:
//! exact stored secret values are replaced, and common `key=value` patterns are
//! masked.

use std::sync::OnceLock;

/// Replace every occurrence of each known secret with `***`.
pub fn redact_secrets(text: &str, secrets: &[&str]) -> String {
    let mut output = text.to_owned();
    for secret in secrets {
        if secret.len() >= 3 {
            output = output.replace(secret, "***");
        }
    }
    output
}

/// Mask values that look like credentials even when the exact value is unknown.
pub fn redact_sensitive(text: &str) -> String {
    static KEYWORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    let keywords = KEYWORDS.get_or_init(|| {
        vec![
            "password=",
            "password:",
            "passphrase=",
            "passphrase:",
            "secret=",
            "secret:",
            "token=",
            "token:",
            "api_key=",
            "apikey=",
            "authorization:",
        ]
    });

    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        let found = keywords
            .iter()
            .filter_map(|keyword| lower.find(keyword).map(|index| (index, keyword.len())))
            .min_by_key(|(index, _)| *index);

        match found {
            Some((index, keyword_len)) => {
                let split = index + keyword_len;
                output.push_str(&rest[..split]);
                let tail = &rest[split..];
                // Allow whitespace between the delimiter and the value.
                let value_start = tail.len() - tail.trim_start().len();
                output.push_str(&tail[..value_start]);
                let value = &tail[value_start..];
                let end = value
                    .find(|c: char| c.is_whitespace() || c == '&' || c == ',' || c == ';')
                    .unwrap_or(value.len());
                if end > 0 {
                    output.push_str("***");
                }
                rest = &value[end..];
            }
            None => {
                output.push_str(rest);
                break;
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_exact_secrets() {
        let text = "connecting with supersecret and other";
        assert_eq!(
            redact_secrets(text, &["supersecret"]),
            "connecting with *** and other"
        );
    }

    #[test]
    fn masks_password_fields() {
        let text = "cmd --password=hunter2 --user bob password: hunter3";
        let masked = redact_sensitive(text);
        assert!(!masked.contains("hunter2"));
        assert!(!masked.contains("hunter3"));
        assert!(masked.contains("--user bob"));
    }

    #[test]
    fn short_secrets_are_not_replaced() {
        assert_eq!(redact_secrets("abc", &["a"]), "abc");
    }
}
