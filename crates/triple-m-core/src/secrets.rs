//! Removes credentials from text before any of it is sent to a model.
//! The same nine formats are checked by tools/check_skill.py.

use std::sync::OnceLock;

use regex::Regex;

/// Replacement text for each removed credential.
pub const REDACTED: &str = "[REDACTED]";

fn patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            r"AKIA[0-9A-Z]{16}",
            r"gh[pousr]_[A-Za-z0-9]{36,}",
            r"github_pat_[A-Za-z0-9_]{22,}",
            r"AIza[0-9A-Za-z_\-]{35}",
            r"sk-ant-[A-Za-z0-9_\-]{20,}",
            r"sk-[A-Za-z0-9]{32,}",
            r"gsk_[A-Za-z0-9]{20,}",
            r"xox[baprs]-[A-Za-z0-9-]{10,}",
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("built-in pattern compiles"))
        .collect()
    })
}

/// Returns the text with every credential replaced, and how many were replaced.
pub fn redact(text: &str) -> (String, usize) {
    let mut out = text.to_string();
    let mut count = 0usize;
    for pattern in patterns() {
        let found = pattern.find_iter(&out).count();
        if found > 0 {
            count += found;
            out = pattern.replace_all(&out, REDACTED).into_owned();
        }
    }
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Built at run time so this file never contains a real-looking credential.
    fn github_token() -> String {
        format!("gh{}_{}", "p", "a".repeat(36))
    }

    #[test]
    fn removes_a_github_token_and_counts_it() {
        let (out, count) = redact(&format!("token={}", github_token()));
        assert_eq!(count, 1);
        assert!(!out.contains("ghp_"));
        assert!(out.contains(REDACTED));
    }

    #[test]
    fn removes_each_known_format() {
        let samples = [
            format!("AKIA{}", "A".repeat(16)),
            format!("github_pat_{}", "a".repeat(22)),
            format!("AIza{}", "b".repeat(35)),
            format!("sk-ant-{}", "c".repeat(20)),
            format!("sk-{}", "d".repeat(32)),
            format!("gsk_{}", "f".repeat(20)),
            format!("xox{}-{}", "b", "e".repeat(10)),
            format!("-----BEGIN {}PRIVATE KEY-----", "RSA "),
        ];
        for sample in samples {
            let (out, count) = redact(&sample);
            assert_eq!(count, 1, "not removed: {sample}");
            assert_eq!(out, REDACTED);
        }
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        let text = "let total = compute(width, height);\n";
        assert_eq!(redact(text), (text.to_string(), 0));
    }
}
