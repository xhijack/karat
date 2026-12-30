//! `karat execute <app.module.function> [--args ..] [--kwargs ..]` (FR-CLI-13, DEV-63;
//! `frappe/commands/utils.py:execute`).
//!
//! Upstream calls `frappe.get_attr(method)(*args, **kwargs)` as Administrator without a request, and if that fails
//! runs `eval(method)`. Karat only runs functions that are registered in this binary and has no `eval`:
//!
//! 1. a registered method ([`karat_http::Registry::get`]), without the whitelist and HTTP method checks;
//! 2. a CLI function of a Rust app ([`karat_http::Registry::get_cli_function`]), which only accepts `--kwargs`;
//! 3. otherwise exit 1.
//!
//! The app that owns the function must be installed on the site (`frappe.get_attr`, [`check_app_installed`]). The
//! transaction is committed if the function succeeds and rolled back if it fails (exit 1). The result is only printed
//! if it is truthy, with Python's `json.dumps` and with the quotes at its ends removed.
//!
//! `--args` and `--kwargs` are Python literals ([`literal_eval`]). A bare name becomes one string (`--args foo` =
//! `["foo"]`), the same as the upstream `NameError` path.

use crate::admin::literal::{LiteralError, literal_eval};
use crate::{CliError, GlobalOpts, SiteRunner, get_sites};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::pipeline::check_app_installed;
use karat_http::rate_limit::call_checked;
use karat_http::{Args, MethodSpec, Registry};
use serde_json::{Map, Value as Json};

/// Arguments of `karat execute`.
#[derive(clap::Args, Debug, Clone)]
pub struct ExecuteArgs {
    /// Dotted path of a registered function, e.g. `frappe.client.get_count`.
    pub method: String,
    /// Positional arguments, a Python literal: `"['KT Simple']"`.
    #[arg(long, allow_hyphen_values = true)]
    pub args: Option<String>,
    /// Named arguments, a Python literal: `"{'doctype': 'KT Simple'}"`.
    #[arg(long, allow_hyphen_values = true)]
    pub kwargs: Option<String>,
}

/// `karat execute`.
pub async fn execute(opts: &GlobalOpts, args: ExecuteArgs) -> anyhow::Result<()> {
    if !is_dotted_path(&args.method) {
        anyhow::bail!(
            "`{}` is not a function path. Karat does not run Python expressions (D7, DEV-63); use `karat execute \
             <app.module.function> --args \"[..]\" --kwargs \"{{..}}\"`",
            args.method
        );
    }
    let positional = positional(args.args.as_deref())?;
    let kwargs = keyword(args.kwargs.as_deref())?;
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    let runner = SiteRunner::new(opts).await?;
    for site in &sites {
        let target = find(&runner.state().registry, &args.method);
        let (method, positional, kwargs) =
            (args.method.clone(), positional.clone(), kwargs.clone());
        let ret = runner
            .run(site, |ctx| {
                Box::pin(async move { call(ctx, &method, target, positional, kwargs).await })
            })
            .await?;
        if let Some(text) = printed(ret.as_ref()) {
            println!("{text}");
        }
    }
    Ok(())
}

/// The function behind the path.
enum Target {
    Method(std::sync::Arc<MethodSpec>),
    Cli(karat_http::MethodHandler),
    Missing,
}

fn find(registry: &Registry, path: &str) -> Target {
    if let Some(spec) = registry.get(path) {
        Target::Method(spec.clone())
    } else if let Some(handler) = registry.get_cli_function(path) {
        Target::Cli(handler)
    } else {
        Target::Missing
    }
}

async fn call(
    ctx: &mut Ctx,
    path: &str,
    target: Target,
    args: Vec<Json>,
    kwargs: Map<String, Json>,
) -> FrappeResult<Option<Json>> {
    check_app_installed(ctx, path).await?;
    match target {
        Target::Method(spec) => {
            check_keywords(&spec, &kwargs)?;
            let bound = call_checked(ctx, &spec, args, &kwargs).await?;
            (spec.handler)(ctx, bound).await
        }
        Target::Cli(_) if !args.is_empty() => Err(FrappeError::new(
            ExcType::TypeError,
            format!("{path} accepts only named arguments: use --kwargs"),
        )),
        Target::Cli(handler) => handler(ctx, Args(kwargs)).await,
        Target::Missing => {
            let hint = match karat_sdk::app::site_callable(ctx, path).await? {
                Some(_) => {
                    " as a CLI function (only as a hook or patch); register it with `cli_function`"
                }
                None => " in this binary",
            };
            Err(FrappeError::new(
                ExcType::AttributeError,
                format!("{path} is not registered{hint} (DEV-63)"),
            ))
        }
    }
}

/// `fn(**kwargs)` rejects unknown keys. Karat's binding replicates `frappe.call`, which silently drops them
/// together with `flags` and `ignore_permissions`.
fn check_keywords(spec: &MethodSpec, kwargs: &Map<String, Json>) -> FrappeResult<()> {
    let known = |k: &str| spec.kwargs || spec.params.iter().any(|p| p.name == k);
    for key in kwargs.keys() {
        if !known(key) {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "{}() got an unexpected keyword argument '{key}'",
                    spec.py_name
                ),
            ));
        }
        if matches!(key.as_str(), "flags" | "ignore_permissions") {
            return Err(FrappeError::not_implemented(format!(
                "karat execute with argument {key} (DEV-63)"
            )));
        }
    }
    Ok(())
}

/// `if ret: print(json.dumps(ret, default=json_handler).strip('"'))`.
fn printed(ret: Option<&Json>) -> Option<String> {
    let ret = ret.filter(|v| karat_core::pystr::truthy(v))?;
    Some(
        karat_core::json::py_json_dumps(ret)
            .trim_matches('"')
            .to_owned(),
    )
}

/// `a.b.c`: Python identifiers separated by dots.
fn is_dotted_path(s: &str) -> bool {
    s.split('.').all(is_identifier)
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Text that starts with a name in Python, so `eval` raises `NameError`: `foo`, `foo.bar`, `kt-simple-1`, `a@b.id`.
fn is_bare_name(s: &str) -> bool {
    let mut parts = s.split(['.', '-', '+', '*', '/', '%', '@']);
    parts.next().is_some_and(is_identifier)
        && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

fn literal(option: &str, text: &str) -> anyhow::Result<Json> {
    let json = literal_eval(text).map_err(|e| match e {
        LiteralError::Invalid(m) => anyhow::anyhow!(
            "{option}: only Python literals are accepted, not expressions (DEV-63): {m}"
        ),
        LiteralError::Unsupported(m) => {
            anyhow::anyhow!("{option}: {}", m.trim_start_matches("set-config -p: "))
        }
    })?;
    karat_core::json::orjson_loads(&json).map_err(|e| anyhow::anyhow!("{option}: {e}"))
}

/// `fn(*eval(args))`.
fn positional(args: Option<&str>) -> anyhow::Result<Vec<Json>> {
    let Some(text) = args.filter(|a| !a.is_empty()) else {
        return Ok(Vec::new());
    };
    let trimmed = text.trim();
    if is_bare_name(trimmed) && !matches!(trimmed, "True" | "False" | "None") {
        return Ok(vec![Json::from(text)]);
    }
    let kind = match literal("--args", text)? {
        Json::Array(items) => return Ok(items),
        Json::String(s) => return Ok(s.chars().map(|c| Json::from(c.to_string())).collect()),
        Json::Object(map) => return Ok(map.into_iter().map(|(k, _)| Json::from(k)).collect()),
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
    };
    anyhow::bail!("TypeError: --args must be an iterable, not {kind}")
}

/// `fn(**eval(kwargs))`.
fn keyword(kwargs: Option<&str>) -> anyhow::Result<Map<String, Json>> {
    let Some(text) = kwargs.filter(|k| !k.is_empty()) else {
        return Ok(Map::new());
    };
    match literal("--kwargs", text)? {
        Json::Object(map) => Ok(map),
        _ => anyhow::bail!("TypeError: --kwargs must be a mapping, e.g. \"{{'doctype': 'ToDo'}}\""),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn path_is_not_an_expression() {
        for ok in ["frappe.client.get_count", "ping", "app_x._y.z1"] {
            assert!(is_dotted_path(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "a..b",
            "frappe.db.get_value('User')",
            "1 + 1",
            "a b",
            "a-b",
            "a.1b",
            "a.b;c",
        ] {
            assert!(!is_dotted_path(bad), "{bad}");
        }
    }

    /// `fn_args = eval(args)`, with `NameError` -> `[args]`.
    #[test]
    fn positional_arguments() {
        let ok = |t: &str| Json::Array(positional(Some(t)).unwrap());
        assert_eq!(positional(None).unwrap(), Vec::<Json>::new());
        assert_eq!(ok(""), json!([]));
        assert_eq!(ok("['KT Simple', 1, None]"), json!(["KT Simple", 1, null]));
        assert_eq!(
            ok("('a', {'b': [1.5, True]})"),
            json!(["a", {"b": [1.5, true]}])
        );
        for bare in ["foo", "foo.bar", "kt-simple-1", "user@example.com"] {
            assert_eq!(ok(bare), json!([bare]));
        }
        assert_eq!(ok("'abc'"), json!(["a", "b", "c"]));
        assert_eq!(ok("{'x': 1, 'y': 2}"), json!(["x", "y"]));
        let err = |t: &str| positional(Some(t)).unwrap_err().to_string();
        assert_eq!(err("42"), "TypeError: --args must be an iterable, not int");
        assert_eq!(
            err("None"),
            "TypeError: --args must be an iterable, not NoneType"
        );
        assert_eq!(
            err("1.5"),
            "TypeError: --args must be an iterable, not float"
        );
        for expr in ["foo()", "[foo]", "1 + 1", "KT Simple", "__import__('os')"] {
            assert!(err(expr).contains("DEV-63"), "{expr}: {}", err(expr));
        }
        let big = err("[18446744073709551616]");
        assert!(big.starts_with("--args: int out of range"), "{big}");
    }

    #[test]
    fn named_arguments() {
        assert_eq!(
            Json::Object(keyword(Some("{'a': 1, 'b': 'x'}")).unwrap()),
            json!({"a": 1, "b": "x"})
        );
        assert!(keyword(None).unwrap().is_empty());
        for bad in ["[1]", "foo", "{1: 2}", "dict(a=1)"] {
            assert!(keyword(Some(bad)).is_err(), "{bad}");
        }
    }

    /// `if ret: print(json.dumps(ret, default=json_handler).strip('"'))`.
    #[test]
    fn result_printed_when_truthy() {
        for falsy in [
            json!(0),
            json!(""),
            json!([]),
            json!({}),
            json!(false),
            json!(0.0),
            Json::Null,
        ] {
            assert_eq!(printed(Some(&falsy)), None, "{falsy}");
        }
        assert_eq!(printed(None), None);
        let ok = |v: Json| printed(Some(&v)).unwrap();
        assert_eq!(ok(json!(46)), "46");
        assert_eq!(ok(json!("teks")), "teks");
        assert_eq!(ok(json!("\"kutip\"")), "\\\"kutip\\");
        assert_eq!(ok(json!(["frappe", 1.0])), "[\"frappe\", 1.0]");
        assert_eq!(ok(json!({"a": "é"})), "{\"a\": \"\\u00e9\"}");
    }

    #[test]
    fn unknown_key_rejected() {
        let reg = crate::registry();
        let spec = reg.get("frappe.client.get_count").unwrap();
        let check = |v: Json| {
            let Json::Object(m) = v else { unreachable!() };
            check_keywords(spec, &m).map_err(|e| e.to_string())
        };
        assert_eq!(check(json!({"doctype": "ToDo"})), Ok(()));
        let e = check(json!({"doctype": "ToDo", "salah": 1})).unwrap_err();
        assert!(
            e.ends_with("get_count() got an unexpected keyword argument 'salah'"),
            "{e}"
        );
    }
}
