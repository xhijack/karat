//! `utils/change_log.py`: `get_versions`, `get_change_log`, `update_last_known_versions` (boot.md §2.2, gaps C6), and
//! `show_update_popup`. Desk calls the three whitelisted methods from the About and "What's New" dialogs (`desk.js`,
//! `about.js`).

use karat_core::pyrepr::py_repr_str;
use karat_core::{AppFiles, BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_http::registry::{Args, MethodResult, MethodSpec, Registry};
use karat_sdk::{app::app_version, hooks};
use serde_json::{Map, Value as Json};

/// `get_versions()`: `title`, `description`, `branch`, `color`, `logo`, `version` per installed app.
///
/// `branch` is always `""`: upstream runs `git -C ../apps/<app> rev-parse --abbrev-ref HEAD`, which fails in the oracle
/// (app source without `.git`); Karat's `var/apps` has no `.git` either (STUB S-BOOT-19). Because `branch` is not
/// `"master"`, `branch_version` is looked up in the `"_version"` hook, which never exists.
pub async fn get_versions(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let paths = karat_http::ServerPaths::of(ctx);
    let mut out = Map::new();
    for app in installed.iter() {
        let h = hooks::app_hooks(app).map_err(FrappeError::internal)?;
        let first = |k: &str| h.list(k).first().cloned().unwrap_or(Json::Null);
        let logo = match h.list("add_to_apps_screen").first() {
            Some(screen) if screen.get("logo").is_some_and(karat_core::pystr::truthy) => {
                screen.get("logo").cloned().unwrap_or(Json::Null)
            }
            _ => match h.list("app_logo_url").first() {
                Some(l) => l.clone(),
                None => Json::Null,
            },
        };
        let mut v = Map::new();
        v.insert("title".into(), first("app_title"));
        v.insert("description".into(), first("app_description"));
        // STUB S-BOOT-19 (branch)
        v.insert("branch".into(), Json::String(String::new()));
        v.insert("color".into(), first("app_color"));
        v.insert("logo".into(), logo);
        v.insert(
            "version".into(),
            Json::String(
                paths
                    .as_ref()
                    .and_then(|p| app_version(&p.apps, app))
                    .unwrap_or_else(|| "0.0.1".into()),
            ),
        );
        out.insert(app.clone(), Json::Object(v));
    }
    Ok(out)
}

/// `bootinfo.versions = {k: v["version"] ...}`.
pub fn version_map(versions: &Map<String, Json>) -> Map<String, Json> {
    versions
        .iter()
        .map(|(k, v)| (k.clone(), v.get("version").cloned().unwrap_or(Json::Null)))
        .collect()
}

/// `get_change_log()` for a fresh boot.
///
/// - Setup not complete: `[]`.
/// - `User.last_known_versions` empty/NULL: `update_last_known_versions()` (writes `json.dumps(get_versions())`
///   without a commit; committed with the CSRF creation in `/desk`, `sessions.py:get_csrf_token`), then `[]`.
/// - Apps whose version differs: the content of their `change_log/` folder between the two versions, other apps first,
///   then frappe.
pub async fn get_change_log(
    ctx: &mut Ctx,
    user: &str,
    setup_complete: bool,
    versions: &Map<String, Json>,
) -> FrappeResult<Json> {
    if !setup_complete {
        return Ok(Json::Array(Vec::new()));
    }
    let raw = super::query::pluck_json(
        ctx,
        "SELECT `last_known_versions` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?
    .into_iter()
    .next()
    .unwrap_or(Json::Null);
    let text = match &raw {
        Json::String(s) if !s.is_empty() => s.clone(),
        _ => "{}".into(),
    };
    let last: Json = serde_json::from_str(&text).map_err(|e| {
        FrappeError::new(
            karat_core::ExcType::ValueError,
            format!("last_known_versions is not JSON: {e}"),
        )
    })?;
    let empty = match &last {
        Json::Object(m) => m.is_empty(),
        Json::Array(a) => a.is_empty(),
        Json::Null => true,
        _ => false,
    };
    if empty {
        update_last_known_versions(ctx, user, versions).await?;
        return Ok(Json::Array(Vec::new()));
    }
    let paths = karat_http::ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))?;
    let (frappe, others): (Vec<_>, Vec<_>) = versions.iter().partition(|(app, _)| *app == "frappe");
    let mut out = Vec::new();
    for (app, opts) in others.into_iter().chain(frappe) {
        let from = last
            .get(app)
            .and_then(|v| v.get("version"))
            .filter(|v| karat_core::pystr::truthy(v))
            .map_or("0.0.1", |v| v.as_str().unwrap_or_default());
        let to = opts
            .get("version")
            .and_then(Json::as_str)
            .unwrap_or_default();
        if from == to {
            continue;
        }
        let log = change_log_for_app(&paths.apps, app, from, to)?;
        if !log.is_empty() {
            let field = |key: &str| opts.get(key).cloned().unwrap_or(Json::Null);
            out.push(serde_json::json!({
                "title": field("title"),
                "description": field("description"),
                "version": to,
                "change_log": log,
            }));
        }
    }
    Ok(Json::Array(out))
}

/// `get_change_log_for_app(app, from_version, to_version)`: `(version, content)`, newest first. Empty without a
/// `change_log/` folder. The prerelease part of `to_version` is still compared: upstream clears its attribute, but
/// `semantic_version` 2.10 compares the key that was already computed when the object was created.
fn change_log_for_app(
    files: &AppFiles,
    app: &str,
    from: &str,
    to: &str,
) -> FrappeResult<Vec<(String, String)>> {
    let io = FrappeError::internal;
    let Some(folders) = files.list_dir(app, "change_log").map_err(io)? else {
        return Ok(Vec::new());
    };
    let (from, to) = (Version::parse(from)?, Version::parse(to)?);
    let mut found = Vec::new();
    for folder in folders {
        let major = folder.strip_prefix('v').and_then(|n| n.parse::<u64>().ok());
        if !major
            .is_some_and(|n| (from.core[0]..=to.core[0]).contains(&n) && folder == format!("v{n}"))
        {
            continue;
        }
        let dir = format!("change_log/{folder}");
        for file in files.list_dir(app, &dir).map_err(io)?.unwrap_or_default() {
            let stem = file
                .rsplit_once('.')
                .map_or(file.as_str(), |(stem, _)| stem);
            let mut chars = stem.chars();
            chars.next();
            let text = chars.as_str().replace('_', ".");
            let version = Version::parse(&text)?;
            if from < version && version <= to {
                let content = files
                    .read_to_string(app, &format!("{dir}/{file}"))
                    .map_err(io)?
                    .unwrap_or_default();
                found.push((version, text, content));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(found.into_iter().map(|(_, t, c)| (t, c)).collect())
}

/// `semantic_version.Version` as far as `change_log.py` uses it: only the shape of the build part is checked.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    core: [u64; 3],
    prerelease: Vec<Identifier>,
}

/// Variant order = precedence order; `Release` for a version without a prerelease.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Identifier {
    Numeric(u64),
    Alpha(String),
    Release,
}

impl Version {
    fn parse(text: &str) -> FrappeResult<Version> {
        Self::parse_opt(text).ok_or_else(|| {
            FrappeError::new(
                ExcType::ValueError,
                format!("Invalid version string: {}", py_repr_str(text)),
            )
        })
    }

    fn parse_opt(text: &str) -> Option<Version> {
        let number = |s: &str| -> Option<u64> {
            let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            (digits && (s == "0" || !s.starts_with('0')))
                .then(|| s.parse().ok())
                .flatten()
        };
        let named =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let (version, build) = match text.split_once('+') {
            Some((version, build)) => (version, Some(build)),
            None => (text, None),
        };
        if build.is_some_and(|b| !b.split('.').all(named)) {
            return None;
        }
        let (core, prerelease) = match version.split_once('-') {
            Some((core, prerelease)) => (core, Some(prerelease)),
            None => (version, None),
        };
        let core: Vec<u64> = core.split('.').map(number).collect::<Option<_>>()?;
        let prerelease = match prerelease {
            None => vec![Identifier::Release],
            Some(text) => text
                .split('.')
                .map(|part| match number(part) {
                    Some(n) => Some(Identifier::Numeric(n)),
                    None if named(part) && !part.bytes().all(|b| b.is_ascii_digit()) => {
                        Some(Identifier::Alpha(part.to_owned()))
                    }
                    None => None,
                })
                .collect::<Option<_>>()?,
        };
        Some(Version {
            core: core.try_into().ok()?,
            prerelease,
        })
    }
}

/// `update_last_known_versions()`:
/// `frappe.db.set_value("User", user, "last_known_versions", json.dumps(get_versions()), update_modified=False)`
/// without a commit, inside `suppress(frappe.QueryDeadlockError)`: a user row that another request has just written
/// (`Session.update` after the response) does not fail the boot, and the next boot fills the column.
async fn update_last_known_versions(
    ctx: &mut Ctx,
    user: &str,
    versions: &Map<String, Json>,
) -> FrappeResult<()> {
    let text = karat_core::json::py_json_dumps(&Json::Object(versions.clone()));
    let updated = karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `last_known_versions` = ? WHERE `name` = ?",
        &[Value::from(text.as_str()), Value::from(user)],
    )
    .await
    .map_err(FrappeError::from);
    match updated {
        Err(e) if e.exc == ExcType::QueryDeadlockError => {
            tracing::warn!(error = %e, user, "last_known_versions conflict, filled by the next boot");
            Ok(())
        }
        other => other.map(|_| ()),
    }
}

fn get_versions_method<'a>(ctx: &'a mut Ctx, _: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(Json::Object(get_versions(ctx).await?))) })
}

fn update_last_known_versions_method<'a>(ctx: &'a mut Ctx, _: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let versions = get_versions(ctx).await?;
        let user = ctx.user.clone();
        update_last_known_versions(ctx, &user, &versions).await?;
        Ok(None)
    })
}

/// `show_update_popup()`: `changelog-update-info` is only written by `check_for_update`, which does not contact GitHub
/// in Karat, so the popup never appears.
fn show_update_popup<'a>(ctx: &'a mut Ctx, _: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let muted = ctx
            .system_settings
            .truthy("disable_system_update_notification");
        if !muted && ctx.site.cache.exists("changelog-update-info").await? {
            // STUB S-JOB-02: the content of the update popup is not ported yet.
            return Err(ctx.not_implemented("frappe.utils.change_log.show_update_popup"));
        }
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    for (method, handler) in [
        (
            "frappe.utils.change_log.get_versions",
            get_versions_method as karat_http::registry::MethodHandler,
        ),
        (
            "frappe.utils.change_log.update_last_known_versions",
            update_last_known_versions_method,
        ),
        (
            "frappe.utils.change_log.show_update_popup",
            show_update_popup,
        ),
    ] {
        reg.method(MethodSpec::new(method, handler));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The precedence order of `semantic_version` 2.10 and the shapes it rejects.
    #[test]
    fn semantic_versions() {
        let ordered = [
            "0.0.1",
            "1.0.0-1",
            "1.0.0-2",
            "1.0.0-10",
            "1.0.0-a",
            "1.0.0-a.1",
            "1.0.0-a.b",
            "1.0.0-dev",
            "1.0.0",
            "1.2.0",
            "1.10.0",
            "2.0.0",
        ]
        .map(|v| Version::parse(v).unwrap());
        assert!(ordered.windows(2).all(|w| w[0] < w[1]), "{ordered:?}");
        assert_eq!(
            Version::parse("1.0.0+x.1").unwrap(),
            Version::parse("1.0.0").unwrap()
        );
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
            "1.2.3-01",
            "1.2.3+",
            "v1.2.3",
            " 1.2.3",
        ] {
            assert!(Version::parse(bad).is_err(), "{bad:?}");
        }
    }

    /// Range `(from, to]` over the major version folders, newest first.
    #[test]
    fn change_log_between_two_versions() {
        let root = std::env::temp_dir().join(format!("karat-change-log-{}", std::process::id()));
        let dir = root.join("uji/uji/change_log");
        for file in [
            "v1/v1_0_0.md",
            "v1/v1_2_0.md",
            "v1/v1_10_0.md",
            "v2/v2_0_0.md",
            "v2/v2_1_0.md",
            "v3/v3_0_0.md",
            "current/readme.md",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, file).unwrap();
        }
        let files = AppFiles::new(&root);
        let versions_between = |from: &str, to: &str| -> Vec<String> {
            change_log_for_app(&files, "uji", from, to)
                .unwrap()
                .into_iter()
                .map(|(version, _)| version)
                .collect()
        };
        assert_eq!(
            versions_between("1.0.0", "2.0.0"),
            ["2.0.0", "1.10.0", "1.2.0"]
        );
        assert_eq!(versions_between("1.2.0", "2.0.0-dev"), ["1.10.0"]);
        assert!(versions_between("3.0.0", "3.1.0").is_empty());
        assert!(versions_between("2.0.0", "1.0.0").is_empty());
        let log = change_log_for_app(&files, "uji", "2.0.0", "2.1.0").unwrap();
        assert_eq!(log, [("2.1.0".to_owned(), "v2/v2_1_0.md".to_owned())]);
        assert!(change_log_for_app(&files, "uji", "1.0", "2.0.0").is_err());
        assert!(
            change_log_for_app(&files, "lain", "1.0", "2.0.0")
                .unwrap()
                .is_empty()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn versions_map() {
        let mut v = Map::new();
        v.insert(
            "frappe".into(),
            serde_json::json!({"title": "Frappe Framework", "version": "16.63.1"}),
        );
        assert_eq!(
            Json::Object(version_map(&v)),
            serde_json::json!({"frappe": "16.63.1"})
        );
    }
}
