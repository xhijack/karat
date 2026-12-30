//! Document attachments that need the File controller (S-DOC-17, S10): `core/doctype/file/utils.py`
//! (`attach_files_to_document`, `relink_files`, `relink_mismatched_files`),
//! `Document.copy_attachments_from_amended_from` (`model/document.py` 866–885), and
//! `utils/file_manager.py:remove_all(from_delete=True)` (250–268).

use crate::DocState;
use crate::pyval;
use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};

/// Attach/Attach Image fields of a meta.
fn attach_fieldnames(meta: &karat_core::DocMeta) -> Vec<String> {
    meta.fields
        .iter()
        .filter(|f| matches!(f.fieldtype(), "Attach" | "Attach Image"))
        .filter_map(|f| f.fieldname().map(str::to_owned))
        .collect()
}

fn fmt_dt(dt: &time::PrimitiveDateTime) -> String {
    format!(
        "{} {:02}:{:02}:{:02}.{:06}",
        karat_core::value::py_str_date(&dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.microsecond()
    )
}

/// `frappe.db.set_value("File", name, {...})`: the given columns plus `modified`/`modified_by`.
async fn set_file_values(
    ctx: &mut Ctx,
    name: &Value,
    values: &[(&str, Value)],
) -> FrappeResult<()> {
    let now = crate::defaults::now_str(ctx)?;
    let mut sets: Vec<String> = values
        .iter()
        .map(|(k, _)| format!("{} = ?", karat_db::quote_ident(k)))
        .collect();
    sets.push("`modified` = ?".to_owned());
    sets.push("`modified_by` = ?".to_owned());
    let mut params: Vec<Value> = values.iter().map(|(_, v)| v.clone()).collect();
    params.push(Value::Str(now));
    params.push(Value::from(ctx.user.as_str()));
    params.push(name.clone());
    karat_db::execute(
        &mut ctx.db,
        &format!("UPDATE `tabFile` SET {} WHERE `name` = ?", sets.join(", ")),
        &params,
    )
    .await?;
    Ok(())
}

/// `attach_files_to_document(doc, event)` (utils.py 339–405), the `on_update` hook of all documents: Attach/Attach
/// Image fields that `has_value_changed` and hold a file URL are linked to the document (an unattached File of the
/// user is reused through `set_value`, otherwise a new File in `Home/Attachments` is inserted with
/// `ignore_permissions`).
pub async fn attach_files_to_document(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    for fieldname in attach_fieldnames(&meta) {
        if !st.has_value_changed(&fieldname) {
            continue;
        }
        let value = st.doc.get(&fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&value) {
            continue;
        }
        let Some(text) = pyval::as_str(&value) else {
            // `(value or "").startswith(...)` on a value that is not a str.
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!(
                    "'{}' object has no attribute 'startswith'",
                    pyval::py_type_name(&value)
                ),
            ));
        };
        if !["/files", "/private/files", "http://", "https://"]
            .iter()
            .any(|p| text.starts_with(p))
        {
            continue;
        }
        let url = text.to_owned();
        let docname = st.doc.get("name").cloned().unwrap_or(Value::Null);
        let doctype = st.doc.doctype.clone();
        // `frappe.db.exists` (get_value without ORDER BY, LIMIT 1).
        let attached = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabFile` WHERE `file_url` = ? AND `attached_to_name` = ? \
             AND `attached_to_doctype` = ? AND `attached_to_field` = ? LIMIT 1",
            &[
                Value::Str(url.clone()),
                docname.clone(),
                Value::Str(doctype.clone()),
                Value::Str(fieldname.clone()),
            ],
        )
        .await?;
        if !attached.is_empty() {
            continue;
        }
        // Filter `None` -> `IS NULL` (`database/query.py:_build_condition`).
        let unattached = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabFile` WHERE `file_url` = ? AND `attached_to_name` IS NULL \
             AND `attached_to_doctype` IS NULL AND `attached_to_field` IS NULL AND `owner` = ? LIMIT 1",
            &[Value::Str(url.clone()), Value::from(ctx.user.as_str())],
        )
        .await?;
        if let Some(name) = unattached.first().and_then(|r| r.get("name")).cloned() {
            let is_private = i64::from(url.starts_with("/private"));
            set_file_values(
                ctx,
                &name,
                &[
                    ("attached_to_name", docname),
                    ("attached_to_doctype", Value::Str(doctype)),
                    ("attached_to_field", Value::Str(fieldname)),
                    ("is_private", Value::Int(is_private)),
                ],
            )
            .await?;
            continue;
        }
        let mut values = IndexMap::new();
        values.insert("file_url".to_owned(), Value::Str(url));
        values.insert("attached_to_name".to_owned(), docname.clone());
        values.insert(
            "attached_to_doctype".to_owned(),
            Value::Str(doctype.clone()),
        );
        values.insert(
            "attached_to_field".to_owned(),
            Value::Str(fieldname.clone()),
        );
        values.insert("folder".to_owned(), Value::from("Home/Attachments"));
        let mut file = DocState::from_values(ctx, "File", values).await?;
        file.flags.ignore_permissions = true;
        let messages = ctx.message_log.len();
        match Box::pin(crate::lifecycle::insert(ctx, &mut file)).await {
            Ok(()) => {}
            // A D-4 from inside the insert stays fail-closed (not an upstream error). `RecursionError` is passed on too
            // (DEV-80): upstream swallows it and saves the document with all the Files its recursion managed to create.
            // So is the 503 of the image queue (DEV-35): its cause is a momentary load in this process, which does not
            // exist upstream.
            Err(e)
                if matches!(
                    e.exc,
                    ExcType::NotImplementedError
                        | ExcType::RecursionError
                        | ExcType::ServiceUnavailableError
                ) =>
            {
                return Err(e);
            }
            Err(e) => {
                // M5 S9 (S-DOC-17 split): `except Exception: del frappe.local.message_log[messages:];
                // doc.log_error("Error Attaching File")` (`model/document.py:Document.log_error` ->
                // `frappe.log_error(title, reference_doctype, reference_name)`), then the document save still succeeds.
                ctx.message_log.truncate(messages);
                let reference_name = pyval::cstr(&docname);
                crate::error_log::log_error_with(
                    ctx,
                    crate::error_log::LogErrorArgs {
                        title: Some("Error Attaching File"),
                        reference_doctype: Some(doctype.as_str()),
                        reference_name: (!docname.is_null()).then_some(reference_name.as_str()),
                        exc: Some(&e),
                        ..Default::default()
                    },
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// `Document.copy_attachments_from_amended_from()` (document.py 866–885): every attachment of `amended_from`
/// (`desk/form/load.py:get_attachments`, `frappe.get_all` ordered by `creation desc` from the File meta) is saved
/// again as a new File (`save()` with the user's permissions) that uses the same `file_url`.
pub async fn copy_attachments_from_amended_from(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let amended_from = st.doc.get("amended_from").cloned().unwrap_or(Value::Null);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `file_name`, `file_url`, `is_private`, `attached_to_field`, `folder` FROM `tabFile` \
         WHERE `attached_to_name` = ? AND `attached_to_doctype` = ? ORDER BY `creation` DESC",
        &[
            Value::Str(pyval::cstr(&amended_from)),
            Value::from(st.doc.doctype.as_str()),
        ],
    )
    .await?;
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    for row in rows {
        let get = |k: &str| row.get(k).cloned().unwrap_or(Value::Null);
        let folder = get("folder");
        let mut values = IndexMap::new();
        values.insert("file_url".to_owned(), get("file_url"));
        values.insert("file_name".to_owned(), get("file_name"));
        values.insert("attached_to_name".to_owned(), name.clone());
        values.insert(
            "attached_to_doctype".to_owned(),
            Value::from(st.doc.doctype.as_str()),
        );
        values.insert("attached_to_field".to_owned(), get("attached_to_field"));
        values.insert(
            "folder".to_owned(),
            if pyval::truthy(&folder) {
                folder
            } else {
                Value::from("Home/Attachments")
            },
        );
        values.insert("is_private".to_owned(), get("is_private"));
        let mut file = DocState::from_values(ctx, "File", values).await?;
        Box::pin(crate::lifecycle::save(ctx, &mut file)).await?;
    }
    Ok(())
}

/// `relink_files(doc, fieldname, temp_doc_name)` (utils.py 409–440): Files whose `attached_to_name` is the
/// temporary name and that were created in the last 60 minutes are moved to the document name.
async fn relink_files(
    ctx: &mut Ctx,
    st: &DocState,
    fieldname: &str,
    temp_name: &Value,
) -> FrappeResult<()> {
    if !pyval::truthy(temp_name) {
        return Ok(());
    }
    let now = ctx.now()?;
    let from = now - time::Duration::minutes(60);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabFile` WHERE `file_url` = ? AND `attached_to_name` = ? \
         AND `attached_to_doctype` = ? AND `attached_to_field` = ? AND `creation` BETWEEN ? AND ? \
         ORDER BY `creation` DESC LIMIT 1",
        &[
            st.doc.get(fieldname).cloned().unwrap_or(Value::Null),
            temp_name.clone(),
            Value::from(st.doc.doctype.as_str()),
            Value::from(fieldname),
            Value::Str(fmt_dt(&from)),
            Value::Str(fmt_dt(&now)),
        ],
    )
    .await?;
    if let Some(file) = rows.first().and_then(|r| r.get("name")).cloned() {
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        set_file_values(ctx, &file, &[("attached_to_name", name)]).await?;
    }
    Ok(())
}

/// `relink_mismatched_files(doc)` (utils.py 443–474) without `delete_key` (called by [`crate::lifecycle`]): Attach
/// fields of the parent through [`relink_files`], Attach fields of child rows through `set_value` filtered on
/// `file_url` and the temporary name (all matching File rows).
pub async fn relink_mismatched_files(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let temp = st
        .doc
        .get("__temporary_name")
        .cloned()
        .unwrap_or(Value::Null);
    let meta = st.metas.parent.clone();
    for fieldname in attach_fieldnames(&meta) {
        if st.doc.get(&fieldname).is_some_and(pyval::truthy) {
            relink_files(ctx, st, &fieldname, &temp).await?;
        }
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let now = crate::defaults::now_str(ctx)?;
    for (field, rows) in &st.doc.children {
        if rows.is_empty() {
            continue;
        }
        let child_dt = meta
            .get_field(field)
            .filter(|df| df.fieldtype() == "Table")
            .and_then(|df| df.options())
            .unwrap_or_default();
        let Ok(child_meta) = st.metas.meta_of(child_dt) else {
            continue;
        };
        let child_fields = attach_fieldnames(child_meta);
        for row in rows {
            for cf in &child_fields {
                let Some(url) = row.get(cf).filter(|v| pyval::truthy(v)).cloned() else {
                    continue;
                };
                karat_db::execute(
                    &mut ctx.db,
                    "UPDATE `tabFile` SET `attached_to_name` = ?, `modified` = ?, `modified_by` = ? \
                     WHERE `file_url` = ? AND `attached_to_name` = ?",
                    &[
                        name.clone(),
                        Value::Str(now.clone()),
                        Value::from(ctx.user.as_str()),
                        url,
                        temp.clone(),
                    ],
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// `remove_all(dt, dn, from_delete=True, delete_permanently)` (file_manager.py 250–268): every attached File
/// (`frappe.get_all` ordered by `creation desc`) is deleted with
/// `delete_doc("File", fid, ignore_permissions=True)`; the File controller writes an `Attachment Removed` Comment
/// (the parent document is already deleted: skipped) and deletes the file after the commit.
pub async fn remove_all(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    delete_permanently: bool,
) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabFile` WHERE `attached_to_doctype` = ? AND `attached_to_name` = ? \
         ORDER BY `creation` DESC",
        &[Value::from(doctype), Value::Str(pyval::cstr(name))],
    )
    .await?;
    for row in rows {
        let Some(fid) = row.get("name").cloned() else {
            continue;
        };
        let opts = crate::delete::DeleteOpts {
            ignore_permissions: true,
            delete_permanently,
            ..Default::default()
        };
        Box::pin(crate::delete::delete_doc(ctx, "File", &fid, &opts)).await?;
    }
    Ok(())
}

/// `<img[^>]*src\s*=\s*["\'](?=data:)(.*?)["\']` (`extract_images_from_html`). The crate `regex` has no lookahead,
/// so `data:` goes into group 1 (same as the upstream group, which starts at the lookahead position). Python's `\s`
/// (`str` pattern) also covers `\x1c`-`\x1f`.
static DATA_URL_IMG: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"<img[^>]*src[\s\x1c-\x1f]*=[\s\x1c-\x1f]*["'](data:.*?)["']"#).ok()
});

/// `get_corrupted_image_msg()` (utils.py 315-316).
const CORRUPTED_IMAGE_MSG: &str = "Image: Corrupted Data Stream";

/// `extract_images_from_html(doc, content, is_private)` (utils.py 255–312): every `<img src="data:...">` is saved
/// as a File attached to `attach_to` (`_save_file`, `save(ignore_permissions=True)`) and its tag is replaced with
/// `<img src="<unique_url>"`. `Ok(None)` when `frappe.flags.has_dataurl` stays False (the content is not changed).
/// A match with empty content after the comma is returned as is; a number of commas other than one gives the
/// unpacking `ValueError`; broken base64 becomes `<img src="#broken-image" alt="...">`.
pub async fn extract_images_from_html(
    ctx: &mut Ctx,
    content: &str,
    attach_to: (&Value, &Value),
    is_private: bool,
) -> FrappeResult<Option<String>> {
    let Some(re) = DATA_URL_IMG.as_ref() else {
        return Err(FrappeError::internal("invalid data URL regex"));
    };
    let mut has_dataurl = false;
    let mut out = String::with_capacity(content.len());
    let mut last = 0;
    let matches: Vec<(usize, usize, String)> = re
        .captures_iter(content)
        .filter_map(|c| {
            let whole = c.get(0)?;
            Some((
                whole.start(),
                whole.end(),
                c.get(1).map_or("", |m| m.as_str()).to_owned(),
            ))
        })
        .collect();
    for (start, end, group) in matches {
        out.push_str(&content[last..start]);
        last = end;
        let data = group.split("data:").nth(1).unwrap_or_default();
        let parts: Vec<&str> = data.split(',').collect();
        let (headers, b64) = match parts.as_slice() {
            [h, c] => (*h, *c),
            _ => {
                let n = parts.len();
                let msg = if n > 2 {
                    format!("too many values to unpack (expected 2, got {n})")
                } else {
                    format!("not enough values to unpack (expected 2, got {n})")
                };
                return Err(FrappeError::new(ExcType::ValueError, msg));
            }
        };
        let mtype = headers.split(';').next().unwrap_or_default();
        if b64.is_empty() {
            out.push_str(&content[start..end]);
            continue;
        }
        let bytes = match super::content::safe_b64decode(b64.as_bytes()) {
            Ok(b) => b,
            Err(e) if e.exc == ExcType::BinasciiError => {
                has_dataurl = true;
                out.push_str(&format!(
                    "<img src=\"#broken-image\" alt=\"{CORRUPTED_IMAGE_MSG}\""
                ));
                continue;
            }
            Err(e) => return Err(e),
        };
        let filename = if headers.contains("filename=") {
            let tail = headers.rsplit("filename=").next().unwrap_or_default();
            tail.split(';').next().unwrap_or_default().to_owned()
        } else {
            // `get_random_filename(content_type=mtype)`: `random_string(7)` + `guess_extension`.
            let ext = if mtype.is_empty() {
                None
            } else {
                super::mime::guess_extension(mtype)?
            };
            format!(
                "{}{}",
                crate::naming::random_string(7)?,
                ext.unwrap_or_default()
            )
        };
        let mut values = IndexMap::new();
        values.insert("file_name".to_owned(), Value::Str(filename));
        values.insert("attached_to_doctype".to_owned(), attach_to.0.clone());
        values.insert("attached_to_name".to_owned(), attach_to.1.clone());
        values.insert("is_private".to_owned(), Value::Int(i64::from(is_private)));
        let mut file = DocState::from_values(ctx, "File", values).await?;
        file.flags.file.content = Some(super::FileContent::Bytes(bytes));
        file.flags.file.decode = false;
        file.flags.ignore_permissions = true;
        Box::pin(crate::lifecycle::save(ctx, &mut file)).await?;
        // `File.unique_url`: private `file_url?fid=<name>` (`urlencode`), public `file_url`.
        let file_url = file
            .doc
            .get("file_url")
            .map(pyval::cstr)
            .unwrap_or_default();
        let unique = if pyval::truthy(file.doc.get("is_private").unwrap_or(&Value::Null)) {
            let fid = file.doc.get("name").map(pyval::cstr).unwrap_or_default();
            // `urlencode` = `quote_plus(value, safe="")`.
            format!(
                "{file_url}?fid={}",
                karat_core::urls::quote(&fid, " ").replace(' ', "+")
            )
        } else {
            file_url
        };
        has_dataurl = true;
        out.push_str(&format!("<img src=\"{unique}\""));
    }
    out.push_str(&content[last..]);
    Ok(has_dataurl.then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regex_data_url() {
        let re = DATA_URL_IMG.as_ref().unwrap();
        let caps = re
            .captures(r#"<p><img alt="x" src = 'data:image/png;base64,AAAA'></p>"#)
            .unwrap();
        assert_eq!(&caps[1], "data:image/png;base64,AAAA");
        assert!(re.captures(r#"<img src="/files/a.png">"#).is_none());
        assert!(re.captures("<img src=\x1c\"data:,\">").is_some());
    }
}
