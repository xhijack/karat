//! [`karat_core::html::html_to_markdown`] against markdownify 1.2.3 (`tests/data/gen_markdown_oracle.py`).
#![allow(clippy::unwrap_used)]

use karat_core::html::html_to_markdown;

/// `KARAT_MARKDOWN_ORACLE` points to another file, for example one with thousands of random cases.
#[test]
fn matches_markdownify() {
    let path = std::env::var("KARAT_MARKDOWN_ORACLE").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/markdown.oracle.jsonl"
        )
        .to_owned()
    });
    let cases = std::fs::read_to_string(path).unwrap();
    let mut wrong = Vec::new();
    for line in cases.lines() {
        let (html, want): (String, String) = serde_json::from_str(line).unwrap();
        let got = html_to_markdown(&html).unwrap().unwrap();
        if got != want {
            wrong.push((html, want, got));
        }
    }
    wrong.sort_by_key(|(html, ..)| html.len());
    assert!(
        wrong.is_empty(),
        "{} differ, shortest: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(3)]
    );
    assert!(cases.lines().count() > 100);
}

#[test]
fn depth_and_size_limits() {
    let nested = |tag: &str, n: usize, text: &str| {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        format!("{}{text}{}", open.repeat(n), close.repeat(n))
    };
    assert!(html_to_markdown(&nested("b", 400, "x")).unwrap().is_some());
    // RecursionError in Python.
    assert_eq!(html_to_markdown(&nested("b", 600, "x")), Ok(None));
    // The text length times its nesting depth does not count as extra.
    let mail = "a".repeat(1 << 20);
    let text = html_to_markdown(&nested("div", 200, &mail)).unwrap();
    assert_eq!(text, Some(mail));
    // Empty columns, nested quotes, and a tag count above Karat's limit.
    let wide = |n: usize| html_to_markdown(&"<td colspan=1000></td>".repeat(n));
    assert!(wide(8_000).unwrap().is_some());
    assert_eq!(wide(9_000), Ok(None));
    let quoted = nested("blockquote", 400, &"a<br>".repeat(100_000));
    assert_eq!(html_to_markdown(&quoted), Ok(None));
    assert_eq!(html_to_markdown(&"<i>".repeat(500_001)), Ok(None));
}
