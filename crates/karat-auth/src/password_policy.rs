//! Frappe's password strength policy (FR-AUTH-6, M5-D14; docs/m5/auth.md 2.4).
//!
//! - [`password_strength`]: `frappe/utils/password_strength.py:test_password_strength` (cut to 128 characters,
//!   `zxcvbn(password, user_inputs, max_length=128)` through the `karat-zxcvbn` crate) with Frappe's `get_feedback`
//!   ([`get_feedback`]) replacing the zxcvbn feedback.
//! - [`test_password_strength`] (contract in `docs/m5/interfaces.md` section 6): `frappe/core/doctype/user/user.py:
//!   test_password_strength(new_password, key, old_password, user_data)`, which `User.validate` also calls
//!   (`password_strength_test`, S17): `{}` if `enable_password_policy` is off, empty `user_data` -> data of the session
//!   User, `None` for an empty password, `feedback.password_policy_validation_passed`.
//! - [`handle_password_test_fail`]: `user.py:handle_password_test_fail` (417 "Password requirements not met").
//! - The method `frappe.core.doctype.user.user.test_password_strength` (`@frappe.whitelist(allow_guest=True)`, all
//!   default methods), called by Desk from every Password control on `keyup` (`public/js/frappe/form/controls/
//!   password.js`).
//!
//! A response with an int outside 64 bits (`10**n` of bruteforce, token >= 20 characters) is built as the text of
//! Python's `json.dumps`: upstream's `orjson.dumps` raises `JSONEncodeError` for such an int and
//! `frappe/utils/data.py:orjson_dumps` falls back to `json.dumps(obj, default=json_handler)` (`", "`, `ensure_ascii`).

use karat_core::limits::PASSWORD_USER_INPUTS;
use karat_core::pyrepr::{PyArg, py_repr};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_http::response::{ApiVersion, Raw, ResponseType, api_version, set_response_type};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_zxcvbn::{Kind, Match, PyValue, Strength, ZxcvbnError};
use serde_json::Value as Json;

/// Path method upstream.
pub const METHOD: &str = "frappe.core.doctype.user.user.test_password_strength";

/// Length limit of `password_strength.py:test_password_strength` (`password[:128]`).
pub const MAX_CHECK_LENGTH: usize = 128;

const MSG_BETTER: &str = "Better add a few more letters or another word";

fn s(v: &str) -> PyValue {
    PyValue::Str(v.to_owned())
}

fn list(items: &[&str]) -> PyValue {
    PyValue::List(items.iter().copied().map(s).collect())
}

/// `{"warning": ..., "suggestions": [...]}` in the upstream key order.
fn feedback(warning: &str, suggestions: &[&str]) -> PyValue {
    PyValue::Dict(vec![
        ("warning".into(), s(warning)),
        ("suggestions".into(), list(suggestions)),
    ])
}

fn zxcvbn_error(e: ZxcvbnError) -> FrappeError {
    match e {
        ZxcvbnError::Python { exc_type, message } => {
            let exc = match exc_type {
                "IndexError" => ExcType::IndexError,
                _ => ExcType::ValueError,
            };
            FrappeError::new(exc, message)
        }
        ZxcvbnError::Internal(m) => FrappeError::internal(m),
    }
}

/// Python's `str(arg)` for one element of `user_inputs` (`zxcvbn/__init__.py`: not `str`/`bytes` -> `str(arg)`).
pub fn py_str(v: &Json) -> String {
    match v {
        Json::String(x) => x.clone(),
        other => py_repr(&PyArg::from_json(other)),
    }
}

/// `str(value)` for a User column from `frappe.db.get_value` (None -> `"None"`, date -> ISO).
fn py_str_value(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Str(x) => x.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => karat_zxcvbn::py_float_repr(*f),
        other => match other.to_json() {
            Json::String(x) => x,
            j => py_str(&j),
        },
    }
}

/// `frappe.db.get_value("User", frappe.session.user, ["first_name", "middle_name", "last_name", "email",
/// "birth_date"])`: a tuple, or `None` if the row does not exist.
async fn session_user_data(ctx: &mut Ctx) -> FrappeResult<Option<Vec<String>>> {
    let user = ctx.user.clone();
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `first_name`, `middle_name`, `last_name`, `email`, `birth_date` from `tabUser` where `name` = ? \
         limit 1",
        &[Value::from(user.as_str())],
    )
    .await?;
    Ok(rows.into_iter().next().map(|row| {
        [
            "first_name",
            "middle_name",
            "last_name",
            "email",
            "birth_date",
        ]
        .iter()
        .map(|f| row.get(*f).map_or_else(|| "None".to_owned(), py_str_value))
        .collect()
    }))
}

/// `int(frappe.get_system_settings("minimum_password_score") or 2)` (`password_strength.py:get_feedback`).
fn feedback_minimum_score(ctx: &Ctx) -> FrappeResult<i64> {
    match ctx
        .system_settings
        .get_str("minimum_password_score")
        .filter(|v| !v.is_empty())
    {
        None => Ok(2),
        Some(v) => v.trim().parse::<i64>().map_err(|_| {
            FrappeError::new(
                ExcType::ValueError,
                format!(
                    "invalid literal for int() with base 10: {}",
                    py_repr(&PyArg::Str(v.to_owned()))
                ),
            )
        }),
    }
}

/// `frappe/utils/password_strength.py:get_feedback(score, sequence)`.
pub fn get_feedback(ctx: &Ctx, score: u8, sequence: &[Match]) -> FrappeResult<PyValue> {
    let minimum = feedback_minimum_score(ctx)?;
    let Some(first) = sequence.first() else {
        // The global `default_feedback` (`_lt`, English until M7, S-MISC-05).
        return Ok(feedback(
            "",
            &[
                "Use a few words, avoid common phrases.",
                "No need for symbols, digits, or uppercase letters.",
            ],
        ));
    };
    if i64::from(score) >= minimum {
        return Ok(feedback("", &[]));
    }
    // `max(sequence, key=lambda seq: len(seq.get("token", "")))`: the first maximum element.
    let mut longest = first;
    for m in &sequence[1..] {
        if m.token.chars().count() > longest.token.chars().count() {
            longest = m;
        }
    }
    Ok(get_match_feedback(longest, sequence.len() == 1)
        .unwrap_or_else(|| feedback("", &[MSG_BETTER])))
}

/// Frappe's `get_match_feedback`. `repeated_char` and `l33t_entropy` never occur in a zxcvbn-python 4.5.0 match,
/// so that branch is never taken (replicated).
fn get_match_feedback(m: &Match, is_sole_match: bool) -> Option<PyValue> {
    match &m.kind {
        Kind::Bruteforce => None,
        Kind::Dictionary(_) => Some(get_dictionary_match_feedback(m, is_sole_match)),
        Kind::Spatial { turns, .. } => Some(if *turns == 1 {
            feedback(
                "Straight rows of keys are easy to guess",
                &["Try to use a longer keyboard pattern with more turns"],
            )
        } else {
            feedback(
                "Short keyboard patterns are easy to guess",
                &["Make use of longer keyboard patterns"],
            )
        }),
        Kind::Repeat { .. } => Some(feedback(
            "Repeats like \"abcabcabc\" are only slightly harder to guess than \"abc\"",
            &["Try to avoid repeated words and characters"],
        )),
        // Without the `warning` key (upstream).
        Kind::Sequence { .. } => Some(PyValue::Dict(vec![(
            "suggestions".into(),
            list(&["Avoid sequences like abc or 6543 as they are easy to guess"]),
        )])),
        Kind::Regex { regex_name, .. } => (*regex_name == "recent_year").then(|| {
            feedback(
                "Recent years are easy to guess.",
                &[
                    "Avoid recent years.",
                    "Avoid years that are associated with you.",
                ],
            )
        }),
        Kind::Date { .. } => Some(feedback(
            "Dates are often easy to guess.",
            &["Avoid dates and years that are associated with you."],
        )),
    }
}

/// Frappe's `get_dictionary_match_feedback` (`dictionary_name == "english"` never matches:
/// zxcvbn-python uses `english_wikipedia`).
fn get_dictionary_match_feedback(m: &Match, is_sole_match: bool) -> PyValue {
    let Kind::Dictionary(d) = &m.kind else {
        return feedback("", &[]);
    };
    let mut warning = "";
    let mut suggestions: Vec<&str> = Vec::new();
    match d.dictionary_name {
        "passwords" => {
            warning = if !is_sole_match {
                "This is similar to a commonly used password."
            } else if d.rank <= 10 {
                "This is a top-10 common password."
            } else if d.rank <= 100 {
                "This is a top-100 common password."
            } else {
                "This is a very common password."
            };
        }
        "surnames" | "male_names" | "female_names" => {
            warning = if is_sole_match {
                "Names and surnames by themselves are easy to guess."
            } else {
                "Common names and surnames are easy to guess."
            };
        }
        _ => {}
    }
    if karat_zxcvbn::start_upper_match(&m.token) {
        suggestions.push("Capitalization doesn't help very much.");
    } else if karat_zxcvbn::all_upper_match(&m.token) {
        suggestions.push("All-uppercase is almost as easy to guess as all-lowercase.");
    }
    if warning.is_empty() && suggestions.is_empty() {
        warning = "Common words are easy to guess.";
        suggestions.extend([
            "Use a few uncommon words together.",
            "Add numbers or special characters.",
        ]);
    }
    feedback(warning, &suggestions)
}

/// zxcvbn analyses that run at the same time on blocking threads: half the number of cores (at least 1), so that
/// tokio's blocking pool (also used for password hashes) and the other cores stay available however many concurrent
/// requests come.
static STRENGTH_PERMITS: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        tokio::sync::Semaphore::new((cores / 2).max(1))
    });

/// `frappe/utils/password_strength.py:test_password_strength(password, user_inputs)` without feedback: zxcvbn over the
/// first 128 characters. CPU-heavy: the request path uses [`analyze`].
fn analyze_blocking(password: &str, user_inputs: &[String]) -> FrappeResult<Strength> {
    let pw: String = password.chars().take(MAX_CHECK_LENGTH).collect();
    karat_zxcvbn::zxcvbn(&pw, user_inputs).map_err(zxcvbn_error)
}

/// [`analyze_blocking`] on a blocking thread with [`STRENGTH_PERMITS`], not on a runtime thread.
async fn analyze(password: &str, user_inputs: Vec<String>) -> FrappeResult<Strength> {
    let pw: String = password.chars().take(MAX_CHECK_LENGTH).collect();
    let permit = STRENGTH_PERMITS
        .acquire()
        .await
        .map_err(FrappeError::internal)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        analyze_blocking(&pw, &user_inputs)
    })
    .await
    .map_err(FrappeError::internal)?
}

/// `user.py:test_password_strength` as a Python value (`None` = empty password).
pub async fn test_password_strength_py(
    ctx: &mut Ctx,
    password: &str,
    user_data: Option<&[Json]>,
) -> FrappeResult<Option<PyValue>> {
    if !ctx.system_settings.truthy("enable_password_policy") {
        return Ok(Some(PyValue::Dict(Vec::new())));
    }
    if let Some(items) = user_data
        && items.len() > PASSWORD_USER_INPUTS
    {
        return Err(FrappeError::new(
            ExcType::ValidationError,
            format!("user_data accepts at most {PASSWORD_USER_INPUTS} values"),
        ));
    }
    // `if not user_data:` (None or an empty tuple) -> data of the session User.
    let inputs = match user_data {
        Some(items) if !items.is_empty() => Some(items.iter().map(py_str).collect()),
        _ => session_user_data(ctx).await?,
    };
    if password.is_empty() {
        return Ok(None);
    }
    let strength = analyze(password, inputs.unwrap_or_default()).await?;
    let mut fb = get_feedback(ctx, strength.score, &strength.sequence)?;
    let minimum = ctx.system_settings.get_int("minimum_password_score");
    // `result.get("score") and result.get("score") >= minimum_password_score`
    let passed = strength.score != 0 && i64::from(strength.score) >= minimum;
    fb.dict_set("password_policy_validation_passed", PyValue::Bool(passed));
    let mut result = strength.to_py_value();
    result.dict_set("feedback", fb);
    Ok(Some(result))
}

/// Contract of `docs/m5/interfaces.md` section 6: `user.py:test_password_strength(new_password, user_data=user_inputs)`
/// as JSON (`null` = `None` for an empty password; an int outside 64 bits becomes a float, see the module).
pub async fn test_password_strength(
    ctx: &mut Ctx,
    password: &str,
    user_inputs: Option<&[Json]>,
) -> FrappeResult<Json> {
    Ok(test_password_strength_py(ctx, password, user_inputs)
        .await?
        .map_or(Json::Null, |v| v.to_json()))
}

/// `user.py:handle_password_test_fail(feedback)`: `frappe.throw(msg, title=_("Password requirements not met"))`.
/// Use it as `return Err(handle_password_test_fail(ctx, &feedback))`.
pub fn handle_password_test_fail(ctx: &mut Ctx, feedback: &Json) -> FrappeError {
    // Backward compatibility: `if "feedback" in feedback: feedback = feedback["feedback"]`.
    let fb = feedback.get("feedback").unwrap_or(feedback);
    let text = |v: Option<&Json>| v.map(py_str).unwrap_or_default();
    let mut suggestions: Vec<String> = match fb.get("suggestions") {
        Some(Json::Array(items)) => items.iter().map(py_str).collect(),
        _ => Vec::new(),
    };
    let warning = match fb.get("warning") {
        None | Some(Json::Null) => String::new(),
        w => text(w),
    };
    if suggestions.is_empty() && warning.is_empty() {
        suggestions = vec![MSG_BETTER.to_owned()];
    }
    let mut msg = String::new();
    if !warning.is_empty() {
        msg.push_str(&format!("<div>{warning}</div>"));
    }
    if !suggestions.is_empty() {
        msg.push_str("<ul>");
        for sug in &suggestions {
            msg.push_str(&format!("<li>{sug}</li>"));
        }
        msg.push_str("</ul>");
    }
    ctx.throw_with(
        MsgPrint::new(msg)
            .title("Password requirements not met")
            .indicator("red"),
    )
}

/// The `FrappeTypeError` of validating `user_data: tuple | None` (`typing_validations.py:raise_type_error`; pydantic's
/// lax tuple accepts a list and rejects text/number/dict/bool). Since K-M5-8 the registry binding (`Atom::Tuple`)
/// already rejects this value before the handler is called; kept here as a defence for a handler that is called without
/// a binding.
fn user_data_type_error(v: &Json) -> FrappeError {
    let got = match v {
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Object(_) => "dict",
        Json::Array(_) => "list",
        Json::Null => "NoneType",
    };
    FrappeError::new(
        ExcType::FrappeTypeError,
        format!(
            "Argument 'user_data' in '{METHOD}' should be of type 'tuple | None' but got '{got}' instead."
        ),
    )
}

/// Handler method `frappe.core.doctype.user.user.test_password_strength`.
fn method<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user_data = match args.get("user_data") {
            None | Some(Json::Null) => None,
            Some(Json::Array(items)) => Some(items.as_slice()),
            Some(other) => return Err(user_data_type_error(other)),
        };
        let password = args.str("new_password").unwrap_or_default();
        let Some(result) = test_password_strength_py(ctx, password, user_data).await? else {
            return Ok(None);
        };
        if result.has_big_int() && envelope_is_bare(ctx) {
            let key = match api_version(&ctx.request.path) {
                ApiVersion::V1 => "message",
                ApiVersion::V2 => "data",
            };
            let body = format!("{{\"{key}\": {}}}", result.dumps());
            let mut raw = Raw {
                status: 200u16
                    .try_into()
                    .map_err(|_| FrappeError::internal("status 200"))?,
                headers: Default::default(),
                body: body.into(),
            };
            // `as_json`: `response.mimetype = "application/json"`.
            raw.headers.insert(
                "content-type",
                "application/json"
                    .parse()
                    .map_err(|_| FrappeError::internal("content-type"))?,
            );
            set_response_type(ctx, ResponseType::Raw(raw));
            return Ok(None);
        }
        Ok(Some(result.to_json()))
    })
}

/// `frappe.local.response` will only hold the method result (no non-empty `docs`, `_server_messages`, `exc`,
/// `_debug_messages`, `_error_message`), so the text of `json.dumps({"message": result})` equals upstream's `as_json`.
/// If not, the normal JSON path is used (a big int becomes a float).
fn envelope_is_bare(ctx: &Ctx) -> bool {
    // `build_response`: an empty `docs` (the initial value of `frappe.local.response`) is dropped before `as_json`.
    let bare = ctx
        .response
        .iter()
        .all(|(k, v)| k == "docs" && !karat_core::pystr::truthy(v))
        && ctx.message_log.is_empty()
        && ctx.error_log.is_empty()
        && ctx.debug_log.is_empty()
        && ctx.flags.error_message.is_none();
    if !bare {
        tracing::warn!(
            response_keys = ?ctx.response.keys().collect::<Vec<_>>(),
            message_log = ctx.message_log.len(),
            error_log = ctx.error_log.len(),
            debug_log = ctx.debug_log.len(),
            "test_password_strength: int > 64-bit with the response log; falling back to plain JSON"
        );
    }
    bare
}

/// Registers the methods of this crate.
pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(METHOD, method).allow_guest().params(&[
        Param::required("new_password", ParamType::Str),
        Param::optional("key", ParamType::Str),
        Param::optional("old_password", ParamType::Str),
        // `user_data: tuple | None = None` is validated by the binding before the function is called
        // (`utils/typing_validations.py:transform_parameter_types`, K-M5-8): text/number/dict/bool without
        // `new_password` = FrappeTypeError 417, not the TypeError 500 of a required argument.
        Param::optional("user_data", ParamType::Union(&[Atom::Tuple])),
    ]));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn ctx_with(settings: &[(&str, &str)]) -> Ctx {
        // The lazy pool never connects in this test.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = std::sync::Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        let mut ss = karat_core::SingleDoc::new("System Settings");
        for (k, v) in settings {
            ss.values.insert((*k).to_owned(), Some((*v).to_owned()));
        }
        Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            std::sync::Arc::new(ss),
        )
    }

    fn fb_json(ctx: &Ctx, pw: &str) -> Json {
        let st = analyze_blocking(pw, &[]).unwrap();
        get_feedback(ctx, st.score, &st.sequence).unwrap().to_json()
    }

    /// `password_strength.py:get_feedback`: score >= minimum -> empty; a single common password; longest match
    /// bruteforce -> general suggestions; sequence without the `warning` key; ALL_UPPER without a lower check (digits).
    #[tokio::test]
    async fn feedback_frappe() {
        let ctx = ctx_with(&[]);
        assert_eq!(
            fb_json(&ctx, "password"),
            serde_json::json!({"warning": "This is a top-10 common password.", "suggestions": []})
        );
        assert_eq!(
            fb_json(&ctx, "123456"),
            serde_json::json!({"warning": "This is a top-10 common password.",
                "suggestions": ["All-uppercase is almost as easy to guess as all-lowercase."]})
        );
        assert_eq!(
            fb_json(&ctx, "abcdefg"),
            serde_json::json!({"suggestions": ["Avoid sequences like abc or 6543 as they are easy to guess"]})
        );
        assert_eq!(
            fb_json(&ctx, "correct horse battery staple 9"),
            serde_json::json!({"warning": "", "suggestions": []})
        );
        assert_eq!(
            fb_json(&ctx, "x7#K"),
            serde_json::json!({"warning": "", "suggestions": [MSG_BETTER]})
        );
        // `int(minimum_password_score or 2)`: the value "0" counts (score 0 >= 0 -> empty feedback).
        let lax = ctx_with(&[("minimum_password_score", "0")]);
        assert_eq!(
            fb_json(&lax, "password"),
            serde_json::json!({"warning": "", "suggestions": []})
        );
        // The cut at 128: the result for 200 characters = the result for the first 128 characters.
        let long = "ab1!".repeat(50);
        let a = analyze(&long, Vec::new()).await.unwrap();
        let b = analyze_blocking(&long[..128], &[]).unwrap();
        assert_eq!(a.guesses, b.guesses);
        // An upstream failure is replicated: ValueError 500 (`matching.py:date_match`).
        let err = analyze("12345\n", Vec::new()).await.unwrap_err();
        assert_eq!(err.exc, ExcType::ValueError);
    }

    #[tokio::test]
    async fn disabled_policy_gives_empty_dict() {
        let mut ctx = ctx_with(&[("enable_password_policy", "0")]);
        let r = test_password_strength(&mut ctx, "admin", None)
            .await
            .unwrap();
        assert_eq!(r, serde_json::json!({}));
    }

    /// `user_data` up to the limit is accepted, one more is rejected before the analysis (DEV-82); with the policy off
    /// the answer is still `{}` without checking it.
    #[tokio::test]
    async fn user_data_is_limited() {
        let pw = "qzkvx";
        let mut ctx = ctx_with(&[("enable_password_policy", "1")]);
        // The last element at the limit is still in the dictionary: a password equal to it scores 0.
        let mut data = vec![serde_json::json!("lain"); PASSWORD_USER_INPUTS];
        let r = test_password_strength(&mut ctx, pw, Some(&data)).await;
        assert_eq!(r.unwrap()["score"], serde_json::json!(1));
        data[PASSWORD_USER_INPUTS - 1] = pw.into();
        let r = test_password_strength(&mut ctx, pw, Some(&data)).await;
        assert_eq!(r.unwrap()["score"], serde_json::json!(0));
        data.push(pw.into());
        let err = test_password_strength(&mut ctx, pw, Some(&data)).await;
        assert_eq!(err.unwrap_err().exc, ExcType::ValidationError);
        let mut off = ctx_with(&[("enable_password_policy", "0")]);
        let r = test_password_strength(&mut off, pw, Some(&data)).await;
        assert_eq!(r.unwrap(), serde_json::json!({}));
    }

    /// `user.py:handle_password_test_fail`: the old form `{"feedback": ...}`, `<div>`/`<ul>`, the fallback suggestion.
    #[tokio::test]
    async fn policy_failure_417() {
        let mut ctx = ctx_with(&[]);
        let err = handle_password_test_fail(
            &mut ctx,
            &serde_json::json!({"feedback": {"warning": "W", "suggestions": ["a", "b"]}}),
        );
        assert_eq!(err.exc, ExcType::ValidationError);
        let m = ctx.message_log.last().unwrap();
        assert_eq!(
            m.message,
            serde_json::json!("<div>W</div><ul><li>a</li><li>b</li></ul>")
        );
        assert_eq!(m.title, "Password requirements not met");
        assert_eq!(m.indicator.as_deref(), Some("red"));
        let _ = handle_password_test_fail(&mut ctx, &serde_json::json!({"suggestions": []}));
        let m = ctx.message_log.last().unwrap();
        assert_eq!(
            m.message,
            serde_json::json!(format!("<ul><li>{MSG_BETTER}</li></ul>"))
        );
        let _ = handle_password_test_fail(&mut ctx, &serde_json::json!({"warning": "Only"}));
        assert_eq!(
            ctx.message_log.last().unwrap().message,
            serde_json::json!("<div>Only</div>")
        );
    }

    /// K-M5-8 (handoff-g1fixb, cross-stage request 1): the registered spec binds `user_data: tuple | None` through the
    /// binding (`typing_validations.py:transform_parameter_types` comes before the required-argument check), checked
    /// against the oracle: `{"user_data": "x"}` without `new_password` 417 FrappeTypeError, `{"user_data": ["x"]}` 500
    /// TypeError.
    #[test]
    fn user_data_tuple_validated_by_binding() {
        let mut reg = Registry::new();
        register(&mut reg);
        let spec = reg.get(METHOD).unwrap();
        let form = |v: Json| v.as_object().unwrap().clone();
        for (bad, got) in [
            (serde_json::json!("x"), "str"),
            (serde_json::json!(7), "int"),
            (serde_json::json!(true), "bool"),
            (serde_json::json!({"a": 1}), "dict"),
        ] {
            let e = spec
                .bind(&form(serde_json::json!({"user_data": bad})))
                .unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError);
            assert_eq!(e.http_status_code(), 417);
            assert_eq!(e.message, user_data_type_error(&bad).message);
            assert!(e.message.ends_with(&format!("but got '{got}' instead.")));
        }
        let e = spec
            .bind(&form(serde_json::json!({"user_data": ["x"]})))
            .unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        let args = spec
            .bind(&form(
                serde_json::json!({"new_password": "abc", "user_data": ["x", null]}),
            ))
            .unwrap();
        assert_eq!(args.get("user_data"), Some(&serde_json::json!(["x", null])));
        let args = spec
            .bind(&form(
                serde_json::json!({"new_password": "abc", "user_data": null}),
            ))
            .unwrap();
        assert_eq!(args.get("user_data"), Some(&Json::Null));
    }

    #[test]
    fn str_python_user_inputs() {
        assert_eq!(py_str(&Json::Null), "None");
        assert_eq!(py_str(&serde_json::json!(true)), "True");
        assert_eq!(py_str(&serde_json::json!(1.5)), "1.5");
        assert_eq!(py_str(&serde_json::json!("Karat")), "Karat");
        assert_eq!(py_str(&serde_json::json!({"a": [1]})), "{'a': [1]}");
    }

    #[test]
    fn float_repr_matches_karat_core() {
        for f in [
            716.0,
            2.8549130223078554,
            1.283811813712e23,
            7.16e-08,
            1e-05,
            1e16,
            1e15,
            0.1,
        ] {
            assert_eq!(
                karat_zxcvbn::py_float_repr(f),
                karat_core::json::py_float_repr(f),
                "{f}"
            );
        }
    }

    #[test]
    fn dumps_matches_karat_core() {
        let v = PyValue::Dict(vec![
            ("t".into(), PyValue::Str("é\"\n\u{7f}😀/".into())),
            ("f".into(), PyValue::Float(1e-7)),
            (
                "l".into(),
                PyValue::List(vec![PyValue::Int(1), PyValue::None, PyValue::Bool(true)]),
            ),
        ]);
        assert_eq!(v.dumps(), karat_core::json::py_json_dumps(&v.to_json()));
    }
}
