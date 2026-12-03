//! Removes credentials from text before any of it is sent to a model.
//! The first sixteen formats are also checked by tools/check_skill.py. The last, an assignment
//! such as `API_KEY=value`, is only removed here, because documentation shows examples of it.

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
            r"sk-proj-[A-Za-z0-9_\-]{20,}",
            r"(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}",
            r"glpat-[A-Za-z0-9_\-]{20,}",
            r"npm_[A-Za-z0-9]{36}",
            r"ya29\.[A-Za-z0-9_\-]{20,}",
            r"eyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}",
            // A line such as API_KEY=value or +DB_PASSWORD=value, as in an .env file or a diff of one.
            r"(?m)^[+\- \t]*[A-Z0-9_]*(?:PASSWORD|PASSWD|SECRET|TOKEN|API_?KEY|PRIVATE_KEY)[A-Z0-9_]*[ \t]*=[ \t]*\S{6,}",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("built-in pattern compiles"))
        .collect()
    })
}

/// Removes control characters, such as the escape that starts terminal commands, keeping line
/// breaks and tabs. Text from a model or a file is shown on a terminal only after this, because
/// escape sequences can hide or fake what the screen says, for example an approval question.
pub fn strip_controls(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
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

    #[test]
    fn newer_key_formats_and_env_lines_are_removed() {
        let samples = [
            format!("sk-proj-{}", "a1_-".repeat(10)),
            format!("sk_live_{}", "b".repeat(24)),
            format!("rk_test_{}", "c".repeat(24)),
            format!("glpat-{}", "d".repeat(24)),
            format!("npm_{}", "e".repeat(36)),
            format!("ya29.{}", "f".repeat(30)),
            format!(
                "eyJ{}.eyJ{}.{}",
                "a".repeat(12),
                "b".repeat(12),
                "c".repeat(12)
            ),
            "DB_PASSWORD=hunter2hunter2".to_string(),
            "+API_KEY=abcdef123456".to_string(),
        ];
        for sample in samples {
            let (out, n) = redact(&format!("before\n{sample}\nafter"));
            assert!(n >= 1, "{sample} was not removed");
            assert!(out.contains("before") && out.contains("after"));
            assert!(
                !out.contains(sample.trim_start_matches('+')),
                "{sample} is still there: {out}"
            );
        }
        // A name with no value is left alone.
        assert_eq!(redact("GROQ_API_KEY=").1, 0);
    }

    #[test]
    fn terminal_escapes_are_stripped_but_text_and_line_breaks_stay() {
        let hostile = "ok\x1b[2J\x1b]0;fake title\x07 line\n\ttabbed\u{9b}31m";
        let clean = strip_controls(hostile);
        assert!(!clean.contains('\x1b') && !clean.contains('\x07') && !clean.contains('\u{9b}'));
        assert!(clean.contains("ok") && clean.contains("\n\ttabbed"));
    }
}
