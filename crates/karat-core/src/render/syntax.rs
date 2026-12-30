//! Syntax checker for `utils/jinja.py:validate_template`, used by Email Template, Print Format, and Letter Head
//! (K-M6-81, K-M6-97). Its error texts come from minijinja, not Jinja2 (DEV-99).

use super::{Job, RenderError};
use crate::apps::AppFiles;
use crate::wire_struct;

/// Syntax error of one template according to minijinja.
#[derive(Debug)]
pub struct SyntaxError {
    pub line: usize,
    pub message: String,
    /// This class of error is also an error in Jinja2 (test `jinja2_syntax_corpus`). Other syntax may be valid there,
    /// so the caller answers D-4.
    pub is_certain: bool,
}

wire_struct!(SyntaxError {
    line,
    message,
    is_certain
});

/// The first [`syntax_error`] of `sources` in the child process, for callers in the main process.
pub async fn check(
    files: &AppFiles,
    sources: Vec<String>,
) -> Result<Option<SyntaxError>, RenderError> {
    super::run(files, SyntaxJob { sources }).await
}

/// The job of [`check`].
pub struct SyntaxJob {
    sources: Vec<String>,
}

wire_struct!(SyntaxJob { sources });

impl Job for SyntaxJob {
    const NAME: &'static str = "syntax";
    type Output = Option<SyntaxError>;

    fn run(self, _files: AppFiles) -> Self::Output {
        self.sources.iter().find_map(|source| syntax_error(source))
    }
}

/// Syntax error of `source`. Only for the child process ([`Job::run`]).
pub fn syntax_error(source: &str) -> Option<SyntaxError> {
    // The Jinja2 lexer normalises line endings to `\n`.
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let env = minijinja::Environment::new();
    let error = env.template_from_str(&source).err()?;
    let message = error
        .detail()
        .map_or_else(|| error.kind().to_string(), str::to_owned);
    Some(SyntaxError {
        line: error.line().unwrap_or(1),
        is_certain: is_certain(&source, &message),
        message,
    })
}

/// See [`SyntaxError::is_certain`].
fn is_certain(source: &str, message: &str) -> bool {
    if let Some(name) = message.strip_prefix("unknown statement ") {
        return !["print", "raw"].contains(&name);
    }
    // minijinja swallows a lexer error after text and calls it the end of the template; `'a'<NBSP>` and `'\777'` are
    // valid in Jinja2.
    let is_other = |c: char| c == '\\' || (c.is_whitespace() && !c.is_ascii());
    message.starts_with("unexpected end of input") && !source.contains(is_other)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Pairs `[template, Jinja2 error line or null]` from `jinja2` 3.1 in the oracle.
    const CORPUS: &str = include_str!("../../tests/m6s12_template_syntax.json");

    /// A template that Jinja2 accepts is never answered with a syntax error, and the error line is the same.
    #[test]
    fn jinja2_syntax_corpus() {
        let corpus: Vec<(String, Option<usize>)> = serde_json::from_str(CORPUS).unwrap();
        let (mut accepted, mut wrong, mut rejected) = (Vec::new(), Vec::new(), 0);
        for (source, expected) in &corpus {
            match syntax_error(source) {
                None if expected.is_some() => accepted.push(source),
                Some(e) if e.is_certain => {
                    rejected += 1;
                    if Some(e.line) != *expected {
                        wrong.push(format!("{source:?}: {e:?}, Jinja2 {expected:?}"));
                    }
                }
                _ => {}
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Rejected by Jinja2 but accepted by Karat: a missing filter is only rejected at render time (S-DOC-26), the
        // other two are valid in minijinja.
        let known = [
            "{{ a | tidak_ada }}",
            "{% filter tidak_ada %}x{% endfilter %}",
            "{% do a.b() %}",
            "{{ 1. }}",
        ];
        assert_eq!(accepted, known);
        assert!(rejected > 20, "{rejected}");
    }
}
