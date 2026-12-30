//! Backup downloads and the "Download Backups" page (M5 part of S-HTTP-06, FR-CLI-9, M5 S22; docs/m5/cli.md 2.5):
//!
//! - route `/backups*` (`frappe/app.py:application` 136-137, all methods, after `/api/` and before `/private/files/`):
//!   `utils/response.py:download_backup` = `frappe.only_for(("System Manager", "Administrator"))` +
//!   `access_log.py:make_access_log(report_name="Backup")` (failure `PermissionError` ->
//!   `werkzeug.exceptions.Forbidden`), `path.split("/backups/", 1)[1]` (`IndexError` 500 for `/backups`, `/backupsx`: a
//!   visible upstream bug, replicated), `core/doctype/file/utils.py:check_path_safety` (realpath outside
//!   `private/backups` -> Error Log "Attempted Unauthorized File Access", then `PermissionError` "Invalid backup
//!   path"), then the X-Accel branch of `send_private_file(path)` ([`karat_http::files::send_private_file`]; nginx
//!   serves `<site>/private/backups/<file>` or 404);
//! - methods `desk/page/backups/backups.py:get_backup_files` and `utils/backups.py:fetch_latest_backups`
//!   (`BackupGenerator.__init__` creates the backup directory, `get_recent_backup`);
//! - the `hourly_maintenance` job `desk/page/backups/backups.py:delete_downloadable_backups` (`cleanup_old_backups`),
//!   manifest status Ported (`karat_jobs::manifest`).
//!
//! `get_backup_encryption_key` and `schedule_files_backup` (which need karat-cli's key generator and `BackupGenerator`)
//! are registered by `karat_cli::admin::backups_page`.

use crate::deferred_insert;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::DocState;
use karat_doc::file::store::{SiteFiles, commonpath_is};
use karat_doc::serialize::{ValidDict, get_valid_dict};
use karat_http::files;
use karat_http::registry::{Args, JobSpec, MethodResult, MethodSpec, Param, ParamType};
use karat_http::{Registry, WebMatch};
use serde_json::{Map, Value as Json, json};
use std::path::{Path, PathBuf};

/// Route prefix of `download_backup` (`request.path.startswith("/backups")`).
pub const BACKUPS_PREFIX: &str = "/backups";

/// `Forbidden` text of `download_backup`.
pub const FORBIDDEN_DESCRIPTION: &str =
    "You need to be logged in and have System Manager Role to be able to access backups.";

/// Error Log title of `check_path_safety`.
pub const UNAUTHORIZED_TITLE: &str = "Attempted Unauthorized File Access";

/// Method page backups.
pub const GET_BACKUP_FILES: &str = "frappe.desk.page.backups.backups.get_backup_files";
pub const FETCH_LATEST_BACKUPS: &str = "frappe.utils.backups.fetch_latest_backups";
/// Job `hourly_maintenance` (`frappe/hooks.py:scheduler_events`).
pub const DELETE_DOWNLOADABLE_BACKUPS: &str =
    "frappe.desk.page.backups.backups.delete_downloadable_backups";

/// `older_than=24 * 30` hours of `fetch_latest_backups`.
const RECENT_HOURS: i64 = 24 * 30;

/// Register the `/backups` route, the page methods, and the `delete_downloadable_backups` job.
pub fn register(reg: &mut Registry) {
    reg.web(WebMatch::Prefix(BACKUPS_PREFIX.to_owned()), download_backup);
    reg.method(MethodSpec::new(GET_BACKUP_FILES, get_backup_files));
    reg.method(
        MethodSpec::new(FETCH_LATEST_BACKUPS, fetch_latest_backups)
            .params(&[Param::with_default("partial", ParamType::Bool)]),
    );
    reg.job(JobSpec::new(
        DELETE_DOWNLOADABLE_BACKUPS,
        delete_downloadable_backups_job,
    ));
}

/// `frappe.get_site_path(conf.get("backup_path", "private/backups"))` (`utils/backups.py:get_backup_path`).
pub fn backup_path(ctx: &Ctx, files: &SiteFiles) -> String {
    let rel = ctx
        .site
        .config
        .str("backup_path")
        .unwrap_or("private/backups")
        .to_owned();
    files.site_path(&[&rel])
}

/// `make_access_log(report_name="Backup")` through `Document.deferred_insert` (the Redis queue
/// `insert_queue_for_Access Log`, moved to the DB by the `save_to_db` job).
async fn make_access_log(ctx: &mut Ctx) -> FrappeResult<()> {
    let mut values = indexmap::IndexMap::new();
    values.insert("doctype".into(), Value::from("Access Log"));
    values.insert("user".into(), Value::from(ctx.user.as_str()));
    for k in ["export_from", "reference_document", "file_type"] {
        values.insert(k.into(), Value::Null);
    }
    values.insert("report_name".into(), Value::from("Backup"));
    for k in ["page", "method", "filters", "columns"] {
        values.insert(k.into(), Value::Null);
    }
    let mut st = DocState::from_values(ctx, "Access Log", values).await?;
    let now = karat_doc::defaults::now_str(ctx)?;
    st.doc.set("modified", Value::Str(now.clone()));
    st.doc.set("modified_by", Value::from(ctx.user.as_str()));
    st.doc.set("creation", Value::Str(now));
    st.doc.set("owner", Value::from(ctx.user.as_str()));
    let dict = get_valid_dict(
        &st.doc,
        st.meta(),
        ValidDict {
            convert_dates_to_str: true,
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )?;
    let record: Map<String, Json> = dict.into_iter().map(|(k, v)| (k, v.to_json())).collect();
    deferred_insert::deferred_insert(ctx, "Access Log", &Json::Object(record)).await
}

/// `check_path_safety(base_path, requested_path)`: `os.path.realpath` of both; a `commonpath` that differs from the
/// base -> `frappe.log_error(title=..., message="Blocked access to: <realpath>")` and `False`.
async fn check_path_safety(
    ctx: &mut Ctx,
    files: &SiteFiles,
    base: &str,
    requested: &str,
) -> FrappeResult<bool> {
    let base_real = files.realpath(base);
    let req_real = files.realpath(requested);
    let base_s = base_real.to_string_lossy().into_owned();
    let req_s = req_real.to_string_lossy().into_owned();
    if commonpath_is(&base_s, &req_s) {
        return Ok(true);
    }
    karat_doc::error_log::log_error_with(
        ctx,
        karat_doc::error_log::LogErrorArgs {
            title: Some(UNAUTHORIZED_TITLE),
            message: Some(format!("Blocked access to: {req_s}")),
            ..Default::default()
        },
    )
    .await?;
    Ok(false)
}

/// `download_backup(path)` (route `/backups*`, all methods).
fn download_backup(ctx: &mut Ctx) -> BoxFuture<'_, Result<axum::response::Response, FrappeError>> {
    Box::pin(async move {
        let path = ctx.request.path.clone();
        let allowed =
            match karat_perm::roles::only_for(ctx, &["System Manager", "Administrator"], false)
                .await
            {
                Ok(()) => make_access_log(ctx).await,
                Err(e) => Err(e),
            };
        match allowed {
            Ok(()) => {}
            Err(e) if e.exc.is_a(ExcType::PermissionError) => {
                return Ok(files::forbidden(FORBIDDEN_DESCRIPTION));
            }
            Err(e) => return Err(e),
        }
        // `filename = path.split("/backups/", 1)[1]`.
        let Some((_, filename)) = path.split_once("/backups/") else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        };
        let filename = filename.to_owned();
        let site_files = SiteFiles::of(ctx)?;
        let base = site_files.site_path(&["private", "backups"]);
        let requested = site_files.site_path(&["private", "backups", &filename]);
        if !check_path_safety(ctx, &site_files, &base, &requested).await? {
            return Err(ctx.throw(ExcType::PermissionError, "Invalid backup path"));
        }
        // `send_private_file(path)`: `os.path.join(private_path, path.strip("/"))`, `filename = basename`.
        let private_path = ctx
            .site
            .config
            .str("private_path")
            .unwrap_or("private")
            .to_owned();
        let joined = karat_doc::file::store::py_join(&[&private_path, path.trim_matches('/')]);
        let basename = joined.rsplit('/').next().unwrap_or("").to_owned();
        let mimetype = karat_doc::file::mime::guess_type(&basename)?.0;
        Ok(files::send_private_file(
            &private_path,
            &path,
            &basename,
            mimetype.as_deref(),
            true,
        ))
    })
}

/// Day and month of `strftime` in the C locale.
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `get_time(path)`: `convert_utc_to_system_timezone(datetime.fromtimestamp(st_mtime, tz=UTC))
/// .strftime("%a %b %d %H:%M %Y")`.
pub fn format_mtime(mtime_nanos: i128, tz: &str) -> FrappeResult<String> {
    let utc = time::OffsetDateTime::from_unix_timestamp_nanos(mtime_nanos)
        .map_err(FrappeError::internal)?;
    let t = karat_core::clock::utc_to_zone(utc, tz).map_err(|e| match e {
        karat_core::clock::TzError::UnknownZone(_) => {
            FrappeError::new(ExcType::ZoneInfoNotFoundError, e.to_string())
        }
        other => FrappeError::internal(other),
    })?;
    let wd = WEEKDAYS[usize::from(t.weekday().number_days_from_monday())];
    let mon = MONTHS[usize::from(u8::from(t.month())) - 1];
    Ok(format!(
        "{wd} {mon} {:02} {:02}:{:02} {}",
        t.day(),
        t.hour(),
        t.minute(),
        t.year()
    ))
}

/// `get_size(path)`: `> 1 MiB` -> `"{:.1f}M"`, otherwise `"{:.1f}K"`.
pub fn format_size(size: u64) -> String {
    const MBASE: u64 = 1024 * 1024;
    #[allow(clippy::cast_precision_loss)]
    let s = size as f64;
    if size > MBASE {
        format!("{:.1}M", s / MBASE as f64)
    } else {
        format!("{:.1}K", s / 1024.0)
    }
}

/// Python's `list[:n]` (a negative n counts from the end).
fn py_head<T>(mut v: Vec<T>, n: i64) -> Vec<T> {
    let len = i64::try_from(v.len()).unwrap_or(i64::MAX);
    let end = if n < 0 { (len + n).max(0) } else { n.min(len) };
    v.truncate(usize::try_from(end).unwrap_or(0));
    v
}

/// `Path(p).iterdir()` with the Python error (`FileNotFoundError: [Errno 2] No such file or directory: '<p>'`, `p`
/// in the form `str(Path)`, without a leading `./`).
fn read_dir(files: &SiteFiles, p: &str) -> FrappeResult<Vec<std::fs::DirEntry>> {
    let shown = karat_doc::file::store::pathlib_str(p);
    let rd = std::fs::read_dir(files.real(p))
        .map_err(|e| karat_doc::file::store::io_error(&shown, &e))?;
    rd.collect::<Result<Vec<_>, _>>()
        .map_err(|e| karat_doc::file::store::io_error(&shown, &e))
}

/// `get_backup_files()` (System Manager): the `*sql.gz` files in `private/backups` as `["/backups/<name>",
/// <time>, <"-enc" in name>, <size>]`, sorted by time string descending (stable), cut to `backup_limit`.
fn get_backup_files(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let limit = ctx.system_settings.get_int("backup_limit");
        let site_files = SiteFiles::of(ctx)?;
        let dir = site_files.site_path(&["private", "backups"]);
        let tz = ctx.system_settings.time_zone().to_owned();
        let mut rows: Vec<(String, String, bool, String)> = Vec::new();
        for entry in read_dir(&site_files, &dir)? {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = std::fs::metadata(entry.path()) else {
                continue;
            };
            if !meta.is_file() || !name.ends_with("sql.gz") {
                continue;
            }
            use std::os::unix::fs::MetadataExt;
            let mtime = i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec());
            rows.push((
                format!("/backups/{name}"),
                format_mtime(mtime, &tz)?,
                name.contains("-enc"),
                format_size(meta.len()),
            ));
        }
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        let rows = py_head(rows, limit);
        Ok(Some(Json::Array(
            rows.into_iter()
                .map(|(p, t, enc, size)| json!([p, t, enc, size]))
                .collect(),
        )))
    })
}

/// `fnmatch` subset: only `*` (site names and slugs do not contain `?`/`[`), case sensitive (POSIX).
fn wildcard(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, rest) = match parts.split_first() {
        Some(x) => x,
        None => return name.is_empty(),
    };
    let Some(mut tail) = name.strip_prefix(first) else {
        return false;
    };
    let Some((last, middle)) = rest.split_last() else {
        return tail.is_empty();
    };
    for m in middle {
        match tail.find(m) {
            Some(i) => tail = &tail[i + m.len()..],
            None => return false,
        }
    }
    tail.len() >= last.len() && tail.ends_with(last)
}

/// Time in a backup file name (year, month, day, hour, minute, second), ordered like `datetime`.
pub type BackupStamp = (i32, u8, u8, u8, u8, u8);

/// `backup_time(file_path)`: `datetime.strptime(name.split("-", 1)[0], "%Y%m%d_%H%M%S")` as the sort key
/// (`timegm` is monotonic in the tuple). `BackupGenerator` only generates the 8+6 digit form; any other form is a
/// `ValueError` like `_strptime`.
pub fn backup_time(file_name: &str) -> FrappeResult<BackupStamp> {
    let stamp = file_name.split('-').next().unwrap_or("");
    let err = || {
        FrappeError::new(
            ExcType::ValueError,
            format!(
                "time data {} does not match format '%Y%m%d_%H%M%S'",
                karat_core::pystr::repr_str(stamp)
            ),
        )
    };
    let b = stamp.as_bytes();
    if b.len() != 15 || b[8] != b'_' {
        return Err(err());
    }
    let num = |r: std::ops::Range<usize>| -> Option<u32> {
        let s = stamp.get(r)?;
        if s.bytes().all(|c| c.is_ascii_digit()) {
            s.parse().ok()
        } else {
            None
        }
    };
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) = (
        num(0..4),
        num(4..6),
        num(6..8),
        num(9..11),
        num(11..13),
        num(13..15),
    ) else {
        return Err(err());
    };
    let month = u8::try_from(mo)
        .ok()
        .and_then(|m| time::Month::try_from(m).ok())
        .ok_or_else(err)?;
    let year = i32::try_from(y).map_err(|_| err())?;
    let day = u8::try_from(d).map_err(|_| err())?;
    if !(1..=month.length(year)).contains(&day) || h > 23 || mi > 59 || s > 59 {
        return Err(err());
    }
    Ok((
        year,
        u8::from(month),
        day,
        u8::try_from(h).map_err(|_| err())?,
        u8::try_from(mi).map_err(|_| err())?,
        u8::try_from(s).map_err(|_| err())?,
    ))
}

/// `is_file_old(file_path, older_than)`: a missing file = old; `datetime.today() - fromtimestamp(st_ctime) >=
/// timedelta(hours=older_than)`.
fn is_file_old(path: &Path, older_than_hours: i64) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(path) else {
        return true;
    };
    if !meta.is_file() {
        return true;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i128::try_from(d.as_nanos()).unwrap_or(i128::MAX));
    let ctime = i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec());
    now - ctime >= i128::from(older_than_hours) * 3_600 * 1_000_000_000
}

/// `BackupGenerator.get_recent_backup(older_than, partial)`: the newest file of each kind (ordered by the time stamp in
/// the file name, the first one wins on a tie) that is not older than `older_than` hours yet; `glob`-style paths
/// (`os.path.join(backup_path, <name>)`).
pub fn get_recent_backup(
    files: &SiteFiles,
    backup_path: &str,
    site_slug: &str,
    encrypt: bool,
    partial: bool,
    older_than_hours: i64,
) -> FrappeResult<[Option<String>; 4]> {
    let sep = if partial { "*" } else { "" };
    let suffix = if encrypt { "-enc" } else { "" };
    let patterns = [
        format!("*-{site_slug}-{sep}database{suffix}.sql.gz"),
        format!("*-{site_slug}-files{suffix}.tar"),
        format!("*-{site_slug}-private-files{suffix}.tar"),
        format!("*-{site_slug}-site_config_backup{suffix}.json"),
    ];
    // `glob` on a directory that does not exist = empty list; names that start with a dot do not match `*`.
    let names: Vec<String> = match std::fs::read_dir(files.real(backup_path)) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect(),
        Err(_) => Vec::new(),
    };
    let mut out: [Option<String>; 4] = Default::default();
    for (slot, pattern) in out.iter_mut().zip(patterns.iter()) {
        let mut best: Option<(&String, BackupStamp)> = None;
        for n in names.iter().filter(|n| wildcard(pattern, n)) {
            let t = backup_time(n)?;
            if best.as_ref().is_none_or(|(_, bt)| t > *bt) {
                best = Some((n, t));
            }
        }
        if let Some((n, _)) = best {
            let p = karat_doc::file::store::py_join(&[backup_path, n]);
            if !is_file_old(&files.real(&p), older_than_hours) {
                *slot = Some(p);
            }
        }
    }
    Ok(out)
}

/// `fetch_latest_backups(partial=False)` (System Manager): `BackupGenerator(...)` (`setup_backup_directory` creates
/// `get_backup_path()` if it does not exist; `setup_backup_tables` has no effect), then
/// `get_recent_backup(older_than=720)`.
fn fetch_latest_backups(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let partial = args.truthy("partial");
        let site_files = SiteFiles::of(ctx)?;
        let dir = backup_path(ctx, &site_files);
        let real = site_files.real(&dir);
        if !real.exists() {
            std::fs::create_dir_all(&real)
                .map_err(|e| karat_doc::file::store::io_error(&dir, &e))?;
        }
        let slug = ctx.site.name.replace('.', "_");
        let encrypt = ctx.system_settings.truthy("encrypt_backup");
        let [database, public, private, config] =
            get_recent_backup(&site_files, &dir, &slug, encrypt, partial, RECENT_HOURS)?;
        Ok(Some(json!({
            "database": database,
            "public": public,
            "private": private,
            "config": config,
        })))
    })
}

/// One backup group (`backups[backup_name]`): its files and `max(st_ctime)`.
#[derive(Debug)]
struct Group {
    files: Vec<PathBuf>,
    newest_ctime: i128,
}

/// `delete_downloadable_backups()` + `cleanup_old_backups(backups, backup_limit)`: the files in `private/backups`
/// are grouped by the prefix before `-<site_slug>` (last separator), the groups with the newest `max(st_ctime)` are
/// kept, up to `backup_limit`, the rest are deleted. Missing directory -> `FileNotFoundError` (the job fails).
pub fn delete_downloadable_backups(
    files: &SiteFiles,
    site: &str,
    backup_limit: i64,
) -> FrappeResult<usize> {
    use std::os::unix::fs::MetadataExt;
    let dir = files.site_path(&["private", "backups"]);
    let sep = format!("-{}", site.replace('.', "_"));
    let mut groups: Vec<(String, Group)> = Vec::new();
    for entry in read_dir(files, &dir)? {
        let path = entry.path();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        // `x.name.rsplit(sep, maxsplit=1)[0]`.
        let key = name
            .rsplit_once(&sep)
            .map_or(name.as_str(), |(a, _)| a)
            .to_owned();
        let ctime = i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => {
                g.files.push(path);
                g.newest_ctime = g.newest_ctime.max(ctime);
            }
            None => groups.push((
                key,
                Group {
                    files: vec![path],
                    newest_ctime: ctime,
                },
            )),
        }
    }
    let to_delete = i64::try_from(groups.len()).unwrap_or(i64::MAX) - backup_limit;
    if to_delete <= 0 {
        return Ok(0);
    }
    // `sorted(..., key=max ctime, reverse=True)` is stable, then `list(values)[-n:]`.
    groups.sort_by_key(|g| std::cmp::Reverse(g.1.newest_ctime));
    let n = usize::try_from(to_delete)
        .unwrap_or(usize::MAX)
        .min(groups.len());
    let mut removed = 0;
    for (_, g) in groups.iter().skip(groups.len() - n) {
        for f in &g.files {
            std::fs::remove_file(f)
                .map_err(|e| karat_doc::file::store::io_error(&f.to_string_lossy(), &e))?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn delete_downloadable_backups_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let site_files = SiteFiles::of(ctx)?;
        // `frappe.get_system_settings("backup_limit")`.
        let limit = ctx.system_settings.get_int("backup_limit");
        let site = ctx.site.name.clone();
        delete_downloadable_backups(&site_files, &site, limit)?;
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn size_like_get_size() {
        assert_eq!(format_size(0), "0.0K");
        assert_eq!(format_size(1536), "1.5K");
        assert_eq!(format_size(1024 * 1024), "1024.0K");
        assert_eq!(format_size(1024 * 1024 + 1), "1.0M");
        assert_eq!(format_size(5 * 1024 * 1024 + 300 * 1024), "5.3M");
    }

    #[test]
    fn time_like_strftime() {
        // 2026-12-13 15:28:00 UTC = Sunday 22:28 Asia/Jakarta.
        let t = time::macros::datetime!(2026-12-13 15:28:00 UTC);
        assert_eq!(
            format_mtime(t.unix_timestamp_nanos(), "Asia/Jakarta").unwrap(),
            "Sun Dec 13 22:28 2026"
        );
        assert_eq!(
            format_mtime(t.unix_timestamp_nanos(), "UTC").unwrap(),
            "Sun Dec 13 15:28 2026"
        );
    }

    #[test]
    fn cut_like_python_slice() {
        assert_eq!(py_head(vec![1, 2, 3], 2), vec![1, 2]);
        assert_eq!(py_head(vec![1, 2, 3], 0), Vec::<i32>::new());
        assert_eq!(py_head(vec![1, 2, 3], 9), vec![1, 2, 3]);
        assert_eq!(py_head(vec![1, 2, 3], -1), vec![1, 2]);
        assert_eq!(py_head(vec![1, 2, 3], -5), Vec::<i32>::new());
    }

    #[test]
    fn star_glob_pattern() {
        let p = "*-karat_localhost-database.sql.gz";
        assert!(wildcard(
            p,
            "20261219_101010-karat_localhost-database.sql.gz"
        ));
        assert!(!wildcard(
            p,
            "20261219_101010-karat_localhost-partial-database.sql.gz"
        ));
        let pp = "*-karat_localhost-*database.sql.gz";
        assert!(wildcard(
            pp,
            "20261219_101010-karat_localhost-partial-database.sql.gz"
        ));
        assert!(wildcard(
            pp,
            "20261219_101010-karat_localhost-database.sql.gz"
        ));
        assert!(!wildcard(
            pp,
            "20261219_101010-karat_localhost-database-enc.sql.gz"
        ));
        assert!(wildcard("*-a-files.tar", "x-a-files.tar"));
        assert!(!wildcard("*-a-files.tar", "x-a-files.tar.gz"));
    }

    #[test]
    fn file_name_timestamp() {
        assert_eq!(
            backup_time("20261219_101112-x-database.sql.gz").unwrap(),
            (2026, 12, 19, 10, 11, 12)
        );
        let e = backup_time("x-karat_localhost-database.sql.gz").unwrap_err();
        assert_eq!(e.exc, ExcType::ValueError);
        assert_eq!(
            e.message,
            "time data 'x' does not match format '%Y%m%d_%H%M%S'"
        );
        assert!(backup_time("20260230_101112-x").is_err());
    }

    fn tmp_sites(tag: &str) -> (PathBuf, SiteFiles) {
        let d = std::env::temp_dir().join(format!("karat-backups-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("s.local/private/backups")).unwrap();
        let f = SiteFiles::new(d.clone(), "s.local");
        (d, f)
    }

    #[test]
    fn delete_old_groups_keep_limit() {
        let (d, f) = tmp_sites("del");
        let dir = d.join("s.local/private/backups");
        for (i, ts) in ["20261201_000000", "20261202_000000", "20261203_000000"]
            .iter()
            .enumerate()
        {
            for kind in ["database.sql.gz", "site_config_backup.json"] {
                std::fs::write(dir.join(format!("{ts}-s_local-{kind}")), b"x").unwrap();
            }
            // A different ctime per group.
            if i < 2 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        std::fs::create_dir_all(dir.join("subdir")).unwrap();
        assert_eq!(delete_downloadable_backups(&f, "s.local", 2).unwrap(), 2);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "20261202_000000-s_local-database.sql.gz",
                "20261202_000000-s_local-site_config_backup.json",
                "20261203_000000-s_local-database.sql.gz",
                "20261203_000000-s_local-site_config_backup.json",
                "subdir",
            ]
        );
        assert_eq!(delete_downloadable_backups(&f, "s.local", 5).unwrap(), 0);
        std::fs::remove_dir_all(&d).unwrap();
        let e = delete_downloadable_backups(&f, "s.local", 1).unwrap_err();
        assert_eq!(e.exc, ExcType::FileNotFoundError);
    }

    #[test]
    fn latest_backup_per_kind() {
        let (d, f) = tmp_sites("recent");
        let dir = d.join("s.local/private/backups");
        for n in [
            "20261201_000000-s_local-database.sql.gz",
            "20261203_000000-s_local-database.sql.gz",
            "20261202_000000-s_local-partial-database.sql.gz",
            "20261203_000000-s_local-site_config_backup.json",
            ".20261209_000000-s_local-files.tar",
        ] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let base = f.site_path(&["private", "backups"]);
        let r = get_recent_backup(&f, &base, "s_local", false, false, 720).unwrap();
        assert_eq!(
            r,
            [
                Some("./s.local/private/backups/20261203_000000-s_local-database.sql.gz".into()),
                None,
                None,
                Some(
                    "./s.local/private/backups/20261203_000000-s_local-site_config_backup.json"
                        .into()
                ),
            ]
        );
        let r = get_recent_backup(&f, &base, "s_local", false, true, 720).unwrap();
        assert_eq!(
            r[0].as_deref(),
            Some("./s.local/private/backups/20261203_000000-s_local-database.sql.gz")
        );
        // older_than 0: all files count as old.
        let r = get_recent_backup(&f, &base, "s_local", false, false, 0).unwrap();
        assert_eq!(r, [None, None, None, None]);
        std::fs::write(dir.join("bukan-s_local-database.sql.gz"), b"x").unwrap();
        let e = get_recent_backup(&f, &base, "s_local", false, false, 720).unwrap_err();
        assert_eq!(e.exc, ExcType::ValueError);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
