//! `File.handle_is_private_changed` (395-470), `fetch_attached_to_field` (472-481), dan
//! `utils.py:update_existing_file_docs` (327-336): pindah berkas publik/privat dengan `AfterRollback::Fs(Move)`.

use super::ops::is_remote_file;
use super::store::{self, SiteFiles};
use crate::DocState;
use crate::pyval;
use karat_core::after_commit::{AfterRollback, FsUndo};
use karat_core::{Ctx, ExcType, FrappeResult, Value};

fn sget(st: &DocState, f: &str) -> String {
    st.doc.get(f).map(pyval::cstr).unwrap_or_default()
}

/// `handle_is_private_changed`.
pub async fn handle_is_private_changed(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if is_remote_file(st) {
        return Ok(());
    }
    let old_url = sget(st, "file_url");
    let file_name = old_url.rsplit('/').next().unwrap_or("").to_owned();
    let sf = SiteFiles::of(ctx)?;
    let private_path = sf.site_path(&["private", "files", &file_name]);
    let public_path = sf.site_path(&["public", "files", &file_name]);
    let is_private = st.doc.get("is_private").map(crate::num::cint).unwrap_or(0) != 0;
    let (source, target, prefix) = if is_private {
        (public_path, private_path, "/private/files/")
    } else {
        (private_path, public_path, "/files/")
    };
    let updated = format!("{prefix}{file_name}");
    if updated == old_url {
        return Ok(());
    }
    if !sf.exists(&source) {
        let shown = store::pathlib_str(&source);
        return Err(ctx.throw(
            ExcType::FileNotFoundError,
            format!("Cannot find file {shown} on disk"),
        ));
    }
    if sf.exists(&target) {
        let shown = store::pathlib_str(&target);
        return Err(ctx.throw(
            ExcType::FileExistsError,
            format!("A file with same name {shown} already exists"),
        ));
    }
    let (from, to) = (sf.real(&source), sf.real(&target));
    move_file(&from, &to).map_err(|e| store::io_error(&source, &e))?;
    st.flags.file.original_path = Some((from.clone(), to.clone()));
    ctx.db
        .after_rollback(AfterRollback::Fs(FsUndo::Move { from: to, to: from }));
    st.doc.set("file_url", Value::Str(updated.clone()));
    update_existing_file_docs(ctx, st).await?;
    let dt = sget(st, "attached_to_doctype");
    let dn = sget(st, "attached_to_name");
    if dt.is_empty() || dn.is_empty() || !fetch_attached_to_field(ctx, st, &old_url).await? {
        return Ok(());
    }
    let field = sget(st, "attached_to_field");
    let meta = karat_meta::get_meta(ctx, &dt).await?;
    if meta.get_field(&field).is_none() {
        return Ok(());
    }
    let now = crate::defaults::now_str(ctx)?;
    let user = ctx.user.clone();
    if meta.issingle() {
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `value` from `tabSingles` where `doctype` = ? and `field` = ?",
            &[Value::Str(dt.clone()), Value::Str(field.clone())],
        )
        .await?;
        let current = rows
            .into_iter()
            .next()
            .and_then(|r| r.get("value").map(pyval::cstr));
        if current.as_deref() == Some(old_url.as_str()) {
            for (f, v) in [
                (field.as_str(), updated.as_str()),
                ("modified", &now),
                ("modified_by", &user),
            ] {
                karat_db::execute(
                    &mut ctx.db,
                    "delete from `tabSingles` where `doctype` = ? and `field` = ?",
                    &[Value::Str(dt.clone()), Value::from(f)],
                )
                .await?;
                karat_db::execute(
                    &mut ctx.db,
                    "insert into `tabSingles` (`doctype`, `field`, `value`) values (?, ?, ?)",
                    &[Value::Str(dt.clone()), Value::from(f), Value::from(v)],
                )
                .await?;
            }
        }
        return Ok(());
    }
    let table = karat_db::quote_ident(&karat_db::table_name(&dt));
    let col = karat_db::quote_ident(&field);
    let exists = karat_db::sql(
        &mut ctx.db,
        &format!("select `name` from {table} where `name` = ? and {col} = ? limit 1"),
        &[Value::Str(dn.clone()), Value::Str(old_url.clone())],
    )
    .await?;
    if !exists.is_empty() {
        karat_db::execute(
            &mut ctx.db,
            &format!(
                "update {table} set {col} = ?, `modified` = ?, `modified_by` = ? where `name` = ?"
            ),
            &[
                Value::Str(updated),
                Value::Str(now),
                Value::Str(user),
                Value::Str(dn),
            ],
        )
        .await?;
    }
    Ok(())
}

/// `shutil.move(source, target)`: `os.rename`, salin lalu hapus bila lintas filesystem.
pub fn move_file(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(18) => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
        Err(e) => Err(e),
    }
}

/// `update_existing_file_docs(doc)`.
async fn update_existing_file_docs(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    karat_db::execute(
        &mut ctx.db,
        "update `tabFile` set `file_url` = ?, `is_private` = ? where `content_hash` = ? and `name` != ?",
        &[
            st.doc.get("file_url").cloned().unwrap_or(Value::Null),
            st.doc.get("is_private").cloned().unwrap_or(Value::Null),
            st.doc.get("content_hash").cloned().unwrap_or(Value::Null),
            st.doc.get("name").cloned().unwrap_or(Value::Null),
        ],
    )
    .await?;
    Ok(())
}

/// `fetch_attached_to_field(old_file_url)`.
async fn fetch_attached_to_field(
    ctx: &mut Ctx,
    st: &mut DocState,
    old_url: &str,
) -> FrappeResult<bool> {
    if st.doc.get("attached_to_field").is_some_and(pyval::truthy) {
        return Ok(true);
    }
    let (dt, dn) = (
        sget(st, "attached_to_doctype"),
        sget(st, "attached_to_name"),
    );
    let Some(loaded) = crate::load::get_doc(ctx, &dt, &dn, false).await? else {
        return Err(crate::load::not_found(ctx, &dt, &dn));
    };
    let dict = crate::as_dict(&loaded.doc, &loaded.metas, crate::AsDict::default())?;
    for (key, value) in dict {
        if value.as_str() == Some(old_url) {
            st.doc.set("attached_to_field", Value::Str(key));
            return Ok(true);
        }
    }
    Ok(false)
}
