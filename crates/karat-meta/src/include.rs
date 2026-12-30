//! Processing of source files for `FormMeta`:
//!
//! - `frappe/model/utils/__init__.py:render_include` (`{% include "app/path" %}` in JS files, 5 levels);
//! - `frappe/utils/__init__.py:get_html_format` (single-level include in HTML templates);
//! - `frappe/bundler.py:scrub_html_template` and `html_to_js_template`.
//!
//! All files are read through [`AppFiles`] (D-3); a path that leaves the app root is rejected.

use crate::error::MetaError;
use karat_core::AppFiles;
use regex::Regex;
use std::sync::LazyLock;

/// `model/utils/__init__.py:INCLUDE_DIRECTIVE_PATTERN` (`{% include\s['"](.*)['"]\s%}`, greedy `.*`).
static JS_INCLUDE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"\{% include\s['"](.*)['"]\s%\}"#).ok());

/// `utils/__init__.py:INCLUDE_DIRECTIVE_PATTERN` (`({% include ['"]([^'"]*)['"] %})`).
static HTML_INCLUDE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(\{% include ['"]([^'"]*)['"] %\})"#).ok());

/// `bundler.py:WHITESPACE_PATTERN`.
static WHITESPACE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s+").ok());

/// `bundler.py:HTML_COMMENT_PATTERN`.
static HTML_COMMENT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(<!--.*?-->)").ok());

fn re(r: &LazyLock<Option<Regex>>) -> Result<&Regex, MetaError> {
    r.as_ref()
        .ok_or_else(|| MetaError::Unsupported("invalid internal regex".into()))
}

/// `render_include(content)`.
pub fn render_include(apps: &AppFiles, content: &str) -> Result<String, MetaError> {
    let mut content = content.to_owned();
    for _ in 0..5 {
        if !content.contains("{% include") {
            break;
        }
        let paths: Vec<String> = re(&JS_INCLUDE)?
            .captures_iter(&content)
            .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
            .collect();
        if paths.is_empty() {
            return Err(MetaError::InvalidIncludePath(String::new()));
        }
        for path in paths {
            // `app, app_path = path.split("/", 1)`: without `/` -> Python ValueError.
            let Some((app, app_path)) = path.split_once('/') else {
                return Err(MetaError::Py {
                    exc: karat_core::ExcType::ValueError,
                    message: "not enough values to unpack (expected 2, got 1)".into(),
                });
            };
            // `realpath` below the app root, otherwise "Security Error". AppFiles rejects `..` and symlinks that lead
            // outside.
            let include = match apps.read_to_string(app, app_path) {
                Ok(Some(text)) => text,
                Ok(None) => {
                    return Err(MetaError::Py {
                        exc: karat_core::ExcType::FileNotFoundError,
                        message: format!("[Errno 2] No such file or directory: '{path}'"),
                    });
                }
                Err(karat_core::apps::AppFilesError::Escape(_)) => {
                    return Err(MetaError::UnsafeInclude);
                }
                Err(e) => return Err(e.into()),
            };
            let include = if path.ends_with(".html") {
                html_to_js_template(&path, &include)?
            } else {
                include
            };
            // `re.sub(rf"{{% include\s['"]{path}['"]\s%}}", include.replace("\\", "\\\\"), content)`: the path
            // is inserted into the pattern without escaping (as upstream), the replacement is literal.
            let pattern = Regex::new(&format!(r#"\{{% include\s['"]{path}['"]\s%\}}"#))
                .map_err(|e| MetaError::InvalidIncludePath(e.to_string()))?;
            content = pattern
                .replace_all(&content, regex::NoExpand(&include))
                .into_owned();
        }
    }
    Ok(content)
}

/// `get_html_format(print_path)` for a file in an app package (`app`, `rel`). `None` when the file does not exist.
pub fn get_html_format(
    apps: &AppFiles,
    app: &str,
    rel: &str,
    installed_apps: &[String],
) -> Result<Option<String>, MetaError> {
    let Some(mut html) = apps.read_to_string(app, rel)? else {
        return Ok(None);
    };
    let directives: Vec<(String, String)> = re(&HTML_INCLUDE)?
        .captures_iter(&html)
        .filter_map(|c| Some((c.get(1)?.as_str().to_owned(), c.get(2)?.as_str().to_owned())))
        .collect();
    for (directive, path) in directives {
        for app_name in installed_apps {
            // `frappe.get_app_path(app_name, *path.split(os.path.sep))`
            if let Ok(Some(text)) = apps.read_to_string(app_name, &path) {
                html = html.replace(&directive, &text);
                break;
            }
        }
    }
    Ok(Some(html))
}

/// `scrub_html_template(content)`: runs of whitespace become one space, HTML comments are dropped.
pub fn scrub_html_template(content: &str) -> Result<String, MetaError> {
    let collapsed = re(&WHITESPACE)?.replace_all(content, " ");
    Ok(re(&HTML_COMMENT)?.replace_all(&collapsed, "").into_owned())
}

/// `html_to_js_template(path, content)`.
pub fn html_to_js_template(path: &str, content: &str) -> Result<String, MetaError> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let key = file.get(..file.len().saturating_sub(5)).unwrap_or("");
    Ok(format!(
        "frappe.templates[\"{key}\"] = '{}';\n",
        scrub_html_template(content)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp_apps() -> (std::path::PathBuf, AppFiles) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "karat-meta-include-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        fs::create_dir_all(root.join("app1/app1/public/js")).unwrap();
        fs::write(root.join("app1/app1/public/js/a.js"), "var a = '\\n';").unwrap();
        fs::write(
            root.join("app1/app1/public/js/t.html"),
            "<div>\n  <!-- c -->  x</div>",
        )
        .unwrap();
        fs::write(root.join("app1/app1/inc.html"), "INC").unwrap();
        fs::write(
            root.join("app1/app1/page.html"),
            "A {% include \"inc.html\" %} B {% include 'nope.html' %}",
        )
        .unwrap();
        (root.clone(), AppFiles::new(root))
    }

    #[test]
    fn scrub_matches_bundler() {
        assert_eq!(
            scrub_html_template("<div>\n  <!-- c -->\n x</div>").unwrap(),
            "<div>  x</div>"
        );
    }

    #[test]
    fn include_js_and_html() {
        let (root, apps) = tmp_apps();
        let out = render_include(
            &apps,
            "1 {% include \"app1/public/js/a.js\" %}\n2 {% include 'app1/public/js/t.html' %}",
        )
        .unwrap();
        assert_eq!(
            out,
            "1 var a = '\\n';\n2 frappe.templates[\"t\"] = '<div>  x</div>';\n"
        );
        assert!(matches!(
            render_include(&apps, "{% include \"app1/../../etc/passwd\" %}"),
            Err(MetaError::UnsafeInclude)
        ));
        assert!(matches!(
            render_include(&apps, "{% include x %}"),
            Err(MetaError::InvalidIncludePath(_))
        ));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn html_format_include_one_level() {
        let (root, apps) = tmp_apps();
        let out = get_html_format(&apps, "app1", "page.html", &["app1".to_owned()])
            .unwrap()
            .unwrap();
        assert_eq!(out, "A INC B {% include 'nope.html' %}");
        assert!(
            get_html_format(&apps, "app1", "none.html", &[])
                .unwrap()
                .is_none()
        );
        fs::remove_dir_all(root).ok();
    }
}
