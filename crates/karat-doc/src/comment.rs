//! Controller Comment `Ported` (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.3-2.4; `core/doctype/comment/comment.py`).
//! Sebelumnya controller sempit `Internal` (ADR 0004 varian D+ butir 1, K6; M4 S10 lampiran; M5 S14 `key_map`).
//!
//! Event yang diklaim = hook manifest (`after_insert`, `on_trash`, `on_update`, `validate`; sidik jari di-pin
//! `tests/core_controllers.rs`):
//!
//! - `validate` (69-74): `comment_email` = user sesi bila kosong; `content` = `sanitize_html(content,
//!   always_sanitize=True, disallowed_tags=["form", "input", "button"])` (nilai bukan string apa adanya).
//! - `after_insert` (59-67): `notify_mentions(reference_doctype, reference_name, content, source_doctype="Comment",
//!   source_name=name)` ([`crate::collab::mentions`]) lalu `notify_change("add")`.
//! - `on_update` (76-89; insert juga): [`update_comment_in_doc`], `notify_change("update")` (`is_new()` selalu False
//!   sesudah `db_insert`, jadi insert menerbitkan `add` lalu `update`), lalu `notify_mentions` dengan
//!   `previous_content` bila `get_doc_before_save()` ada dan `content` berubah (hanya mention baru).
//! - `on_trash` (91-93): `remove_comment_from_cache` (tulis ulang `_comments` induk tanpa nama ini, semua tipe) lalu
//!   `notify_change("delete")`. `no_feed_on_delete = True` (tanpa feed `Deleted`).
//!
//! `notify_change(action)` (94-113): `key_map` (`Like` -> `like_logs`, `Assigned`/`Assignment Completed` ->
//! `assignment_logs`, `Comment` -> `comments`, `Attachment`/`Attachment Removed` -> `attachment_logs`), tipe lain
//! tanpa event; `docinfo_update` membawa isi Comment ke room dokumen tanpa cek ulang keanggotaan, seperti upstream
//! (K-M5-7, perluasan risiko K-GATE2-8). [`add_comment`] generik = `Document.add_comment(comment_type, text,
//! comment_email, comment_by)` (`model/document.py` 2065-2087), dipakai ToDo, DocShare, lampiran, Like, dan
//! `run_doc_method` `add_comment`.
//!
//! Sisa D-4 (STUB S-DOC-12): kolom `_comments` dokumen rujukan yang berisi JSON sah tetapi bukan list dict (upstream
//! `AttributeError`/`TypeError` 500 di `update_comment_in_doc`/`remove_comment_from_cache`).

use crate::DocState;
use crate::collab::mentions::{MentionSource, notify_mentions};
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::pyval;
use indexmap::IndexMap;
use karat_core::html::{COMMENT_DISALLOWED_TAGS, DisallowedTags, SanitizeOpts, sanitize_html_with};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// Nama DocType.
pub const DOCTYPE: &str = "Comment";

/// Kunci `key_map` di `Comment.notify_change` (`comment.py` 95-102): tipe yang mengirim realtime `docinfo_update`.
pub const NOTIFY_CHANGE_TYPES: [&str; 6] = [
    "Like",
    "Assigned",
    "Assignment Completed",
    "Comment",
    "Attachment",
    "Attachment Removed",
];

/// `key_map.get(self.comment_type)` (`comment.py:notify_change` 95-102).
pub fn notify_change_key(comment_type: &str) -> Option<&'static str> {
    Some(match comment_type {
        "Like" => "like_logs",
        "Assigned" | "Assignment Completed" => "assignment_logs",
        "Comment" => "comments",
        "Attachment" | "Attachment Removed" => "attachment_logs",
        _ => return None,
    })
}

/// Controller Comment (lihat dokumentasi modul).
#[derive(Debug, Default, Clone, Copy)]
pub struct CommentController;

/// Event yang diklaim [`CommentController`] (= hook manifest).
pub const EVENTS: &[Event] = &[
    Event::Validate,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnTrash,
];

/// Registrasi status `Ported` (satu baris di [`ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CommentController));
}

fn fv(st: &DocState, field: &str) -> Value {
    st.doc.get(field).cloned().unwrap_or(Value::Null)
}

/// `Comment.validate()`.
fn validate(ctx: &Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.doc.get("comment_email").is_some_and(pyval::truthy) {
        st.doc.set("comment_email", Value::from(ctx.user.as_str()));
    }
    // `sanitize_html` mengembalikan nilai bukan string apa adanya.
    if let Some(Value::Str(content)) = st.doc.get("content") {
        let clean = sanitize_html_with(
            content,
            SanitizeOpts {
                always_sanitize: true,
                disallowed_tags: Some(DisallowedTags::Tags(COMMENT_DISALLOWED_TAGS)),
            },
        )?;
        st.doc.set("content", Value::Str(clean));
    }
    Ok(())
}

/// Tipe Comment lampiran yang dibuat controller File.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentComment {
    Attachment,
    AttachmentRemoved,
}

impl AttachmentComment {
    pub fn as_str(self) -> &'static str {
        match self {
            AttachmentComment::Attachment => "Attachment",
            AttachmentComment::AttachmentRemoved => "Attachment Removed",
        }
    }
}

/// `file.py:File.add_comment_in_reference_doc(comment_type, text)` (1034-1040) -> `Document.add_comment`
/// (`model/document.py` 2066-2087): dokumen yang tidak ada ditelan (`frappe.clear_messages()`); `reference_doctype`/
/// `reference_name` diambil dari dokumen yang dimuat.
pub async fn add_attachment_comment(
    ctx: &mut Ctx,
    attached_to_doctype: &str,
    attached_to_name: &str,
    kind: AttachmentComment,
    text: &str,
) -> FrappeResult<()> {
    let loaded = match crate::load::get_doc(ctx, attached_to_doctype, attached_to_name, false).await
    {
        Ok(Some(l)) => l,
        Ok(None) => {
            ctx.clear_messages();
            return Ok(());
        }
        Err(e) if e.exc == ExcType::DoesNotExistError => {
            ctx.clear_messages();
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let name = loaded.doc.get("name").cloned().unwrap_or(Value::Null);
    let text = (!text.is_empty()).then_some(text);
    add_comment(
        ctx,
        &loaded.doc.doctype,
        &name,
        kind.as_str(),
        text,
        None,
        None,
    )
    .await?;
    Ok(())
}

/// `Document.add_comment(comment_type="Comment", text=None, comment_email=None, comment_by=None)`
/// (`model/document.py` 2065-2087) untuk dokumen `reference_doctype`/`reference_name` yang sudah dimuat pemanggil:
/// `frappe.get_doc({"doctype": "Comment", "comment_type", "comment_email": comment_email or frappe.session.user,
/// "comment_by", "reference_doctype", "reference_name", "content": text or comment_type}).insert(
/// ignore_permissions=True)`. Insert lewat jalur internal (`Use::InternalInsert`; sejak M5 S19 Comment `Ported`, penanda
/// tetap dipasang untuk pelacakan).
pub async fn add_comment(
    ctx: &mut Ctx,
    reference_doctype: &str,
    reference_name: &Value,
    comment_type: &str,
    text: Option<&str>,
    comment_email: Option<&str>,
    comment_by: Option<&str>,
) -> FrappeResult<DocState> {
    let mut values = IndexMap::new();
    values.insert("comment_type".to_owned(), Value::from(comment_type));
    let email = comment_email
        .filter(|e| !e.is_empty())
        .map_or_else(|| ctx.user.clone(), str::to_owned);
    values.insert("comment_email".to_owned(), Value::from(email.as_str()));
    values.insert(
        "comment_by".to_owned(),
        comment_by.map_or(Value::Null, Value::from),
    );
    values.insert(
        "reference_doctype".to_owned(),
        Value::from(reference_doctype),
    );
    values.insert("reference_name".to_owned(), reference_name.clone());
    let content = text.filter(|t| !t.is_empty()).unwrap_or(comment_type);
    values.insert("content".to_owned(), Value::from(content));
    let mut st = DocState::from_values(ctx, "Comment", values).await?;
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    crate::lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// `Comment.notify_change(action)` (94-113): `docinfo_update` `{"doc": as_dict(), "key": key_map[comment_type],
/// "action": action}` ke room dokumen rujukan, `after_commit=True`; tipe di luar `key_map` tidak menerbitkan apa pun.
async fn notify_change(ctx: &mut Ctx, st: &DocState, action: &str) -> FrappeResult<()> {
    let typ = st
        .doc
        .get("comment_type")
        .map(pyval::cstr)
        .unwrap_or_default();
    let Some(key) = notify_change_key(&typ) else {
        return Ok(());
    };
    let mut doc = crate::as_dict(&st.doc, &st.metas, crate::AsDict::default())?;
    // `__islocal` sudah False setelah `db_insert` (`as_dict` hanya menyalin properti privat yang truthy).
    doc.shift_remove("__islocal");
    let msg = RealtimeMsg::new(
        "docinfo_update",
        json!({"doc": doc, "key": key, "action": action}),
    )
    .doc(
        st.doc
            .get("reference_doctype")
            .map(pyval::cstr)
            .unwrap_or_default(),
        st.doc
            .get("reference_name")
            .map(pyval::cstr)
            .unwrap_or_default(),
    );
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    Ok(())
}

/// `get_comments_from_parent(doc)` (240-263): `_comments` dokumen rujukan sebagai list (`"[]"` untuk DocType virtual,
/// tabel atau kolom yang tidak ada, nilai kosong, dan JSON tidak sah). JSON sah yang bukan list dict: D-4 (lihat
/// dokumentasi modul).
pub async fn get_comments_from_parent(
    ctx: &mut Ctx,
    reference_doctype: &Value,
    reference_name: &Value,
) -> FrappeResult<Vec<Json>> {
    // `frappe.db.get_value(None/"", ...)` dan nama falsy tidak menemukan baris (jalur Single tanpa field).
    if !pyval::truthy(reference_doctype) || !pyval::truthy(reference_name) {
        return Ok(Vec::new());
    }
    let dt = pyval::cstr(reference_doctype);
    let (_, virtual_) = doctype_flags(ctx, &dt).await?;
    if virtual_ {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT `_comments` AS v FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(&dt))
    );
    let raw = match karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(reference_name)).await {
        Ok(rows) => rows
            .first()
            .and_then(|r| r.get("v"))
            .filter(|v| pyval::truthy(v))
            .map(pyval::cstr),
        Err(e) if e.is_missing_table_or_column() => None,
        Err(e) => return Err(e.into()),
    };
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    // `json.loads` gagal (`ValueError`) -> `[]`.
    let Ok(parsed) = serde_json::from_str::<Json>(&raw) else {
        return Ok(Vec::new());
    };
    match parsed {
        Json::Array(items) if items.iter().all(Json::is_object) => Ok(items),
        other => {
            // STUB S-DOC-12: `_comments` berisi JSON sah yang bukan list dict (upstream `AttributeError`/`TypeError`
            // 500 saat `c.get("name")`/`list(None)`).
            Err(FrappeError::not_implemented(format!(
                "Comment: _comments {dt} bukan list dict ({})",
                match other {
                    Json::Array(_) => "list berisi bukan dict",
                    Json::Object(_) => "dict",
                    Json::String(_) => "str",
                    Json::Null => "None",
                    _ => "angka/bool",
                }
            )))
        }
    }
}

/// `frappe.db.get_value("DocType", dt, ["issingle", "is_virtual"])` (`is_virtual_doctype` di-cache upstream; DocType
/// yang tidak ada -> keduanya salah).
async fn doctype_flags(ctx: &mut Ctx, dt: &str) -> FrappeResult<(bool, bool)> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `issingle`, `is_virtual` FROM `tabDocType` WHERE `name` = ?",
        &[Value::from(dt)],
    )
    .await?;
    let flag = |f: &str| {
        rows.first()
            .and_then(|r| r.get(f))
            .is_some_and(pyval::truthy)
    };
    Ok((flag("issingle"), flag("is_virtual")))
}

/// `update_comments_in_parent(reference_doctype, reference_name, _comments)` (266-301): dilewati tanpa rujukan, untuk
/// DocType Single dan virtual; 100 entri terakhir yang `name`-nya truthy menjadi `[{"name": ...}]` (`json.dumps`
/// bawaan), `frappe.db.set_value(..., update_modified=False)`. Kolom yang tidak ada di dalam request ditelan
/// (`is_missing_column(e) and frappe.local.request`). Lalu `clear_cache(route)` bila dokumen punya `route`.
pub async fn update_comments_in_parent(
    ctx: &mut Ctx,
    reference_doctype: &Value,
    reference_name: &Value,
    comments: &[Json],
) -> FrappeResult<()> {
    if !pyval::truthy(reference_doctype) || !pyval::truthy(reference_name) {
        return Ok(());
    }
    let dt = pyval::cstr(reference_doctype);
    let (single, virtual_) = doctype_flags(ctx, &dt).await?;
    if single || virtual_ {
        return Ok(());
    }
    let value = karat_core::json::py_json_dumps(&Json::Array(trim_comments(comments)));
    let table = karat_db::quote_ident(&karat_db::table_name(&dt));
    let sql = format!("UPDATE {table} SET `_comments` = ? WHERE `name` = ?");
    match karat_db::execute(
        &mut ctx.db,
        &sql,
        &[Value::from(value.as_str()), reference_name.clone()],
    )
    .await
    {
        Ok(_) => {}
        Err(e) if is_missing_column(&e) => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    clear_route_cache(ctx, &dt, reference_name).await
}

/// MariaDB 1054 (`frappe.db.is_missing_column`).
fn is_missing_column(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| m.number() == 1054),
        _ => false,
    }
}

/// `[{"name": c["name"]} for c in _comments[-100:] if c.get("name")]`.
pub fn trim_comments(comments: &[Json]) -> Vec<Json> {
    let from = comments.len().saturating_sub(100);
    comments[from..]
        .iter()
        .filter_map(|c| c.get("name"))
        .filter(|n| karat_core::pystr::truthy(n))
        .map(|n| json!({"name": n}))
        .collect()
}

/// `if route := frappe.get_cached_value(dt, dn, "route"): clear_cache(route)` (`website/utils.py:clear_cache(path)`:
/// kunci website umum, `website_redirects[path]`, `website_page::<path>`). Dokumen yang tidak ada atau DocType tanpa
/// field `route` -> None.
async fn clear_route_cache(ctx: &mut Ctx, dt: &str, dn: &Value) -> FrappeResult<()> {
    let meta = match karat_meta::get_meta(ctx, dt).await {
        Ok(m) => m,
        Err(karat_meta::MetaError::NotFound { .. }) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    if !meta.has_field("route") {
        return Ok(());
    }
    let sql = format!(
        "SELECT `route` AS v FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(dt))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(dn)).await?;
    let Some(route) = rows
        .first()
        .and_then(|r| r.get("v"))
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
    else {
        return Ok(());
    };
    let cache = ctx.site.cache.clone();
    let page_key = format!("website_page::{route}");
    let res = async {
        // `clear_routing_cache()` (`home_page`) lalu kunci umum `clear_cache(path)`.
        cache
            .delete(&[
                "home_page",
                "website_generator_routes",
                "website_pages",
                "website_full_index",
                "languages_with_name",
                "languages",
                "website_404",
                page_key.as_str(),
            ])
            .await?;
        cache.hdel_names(&["website_redirects"], &route).await
    }
    .await;
    res.map_err(|e| FrappeError::internal(format!("cache website: {e}")))
}

/// `update_comment_in_doc(doc)` (217-237): hanya Comment tipe `Comment` dengan rujukan dan isi; nama yang sudah
/// tercatat tidak ditulis ulang.
pub async fn update_comment_in_doc(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if pyval::cstr(&fv(st, "comment_type")) != "Comment" {
        return Ok(());
    }
    let (rdt, rdn, content) = (
        fv(st, "reference_doctype"),
        fv(st, "reference_name"),
        fv(st, "content"),
    );
    if !(pyval::truthy(&rdt) && pyval::truthy(&rdn) && pyval::truthy(&content)) {
        return Ok(());
    }
    let mut comments = get_comments_from_parent(ctx, &rdt, &rdn).await?;
    let name = fv(st, "name").to_json();
    if comments.iter().any(|c| c.get("name") == Some(&name)) {
        return Ok(());
    }
    comments.push(json!({"name": name}));
    update_comments_in_parent(ctx, &rdt, &rdn, &comments).await
}

/// `Comment.remove_comment_from_cache()` (115-121).
async fn remove_comment_from_cache(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let (rdt, rdn) = (fv(st, "reference_doctype"), fv(st, "reference_name"));
    let mut comments = get_comments_from_parent(ctx, &rdt, &rdn).await?;
    let name = fv(st, "name").to_json();
    // `_comments.remove(c)` untuk setiap entri bernama sama (salinan list diiterasi).
    comments.retain(|c| c.get("name") != Some(&name));
    update_comments_in_parent(ctx, &rdt, &rdn, &comments).await
}

/// Sumber mention Notification Log (`source_doctype=self.doctype`, `source_name=self.name`).
async fn mentions(ctx: &mut Ctx, st: &DocState, previous: Option<&Value>) -> FrappeResult<()> {
    let name = fv(st, "name");
    notify_mentions(
        ctx,
        &fv(st, "reference_doctype"),
        &fv(st, "reference_name"),
        &fv(st, "content"),
        MentionSource {
            doctype: DOCTYPE,
            name: &name,
        },
        previous,
    )
    .await
}

/// `Comment.on_update()`.
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    update_comment_in_doc(ctx, st).await?;
    // `if not self.is_new()`: `db_insert` sudah mengosongkan `__islocal` upstream, jadi selalu benar di sini (Karat
    // baru membuang `__islocal` di akhir `insert`).
    notify_change(ctx, st, "update").await?;
    if let Some(prev) = &st.doc_before_save {
        let previous = prev.get("content").cloned().unwrap_or(Value::Null);
        if !pyval::py_eq(&previous, &fv(st, "content")) {
            mentions(ctx, st, Some(&previous)).await?;
        }
    }
    Ok(())
}

impl DocController for CommentController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(ctx, st)?,
                Event::AfterInsert => {
                    mentions(ctx, st, None).await?;
                    notify_change(ctx, st, "add").await?;
                }
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => {
                    remove_comment_from_cache(ctx, st).await?;
                    notify_change(ctx, st, "delete").await?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "CommentController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_map_notify_change() {
        assert_eq!(notify_change_key("Assigned"), Some("assignment_logs"));
        assert_eq!(
            notify_change_key("Assignment Completed"),
            Some("assignment_logs")
        );
        assert_eq!(notify_change_key("Like"), Some("like_logs"));
        assert_eq!(notify_change_key("Comment"), Some("comments"));
        assert_eq!(notify_change_key("Shared"), None);
        for t in NOTIFY_CHANGE_TYPES {
            assert!(notify_change_key(t).is_some(), "{t}");
        }
    }

    /// `_comments[-100:]`, entri tanpa `name` truthy dibuang, key lain dibuang, nilai `name` apa adanya.
    #[test]
    fn trim_comments_100_terakhir_hanya_name() {
        let mut list: Vec<Json> = (0..105)
            .map(|i| json!({"name": format!("c{i}"), "comment": "x"}))
            .collect();
        list.push(json!({"name": ""}));
        list.push(json!({"comment": "tanpa nama"}));
        list.push(json!({"name": 7}));
        let out = trim_comments(&list);
        assert_eq!(out.len(), 98);
        assert_eq!(out[0], json!({"name": "c8"}));
        assert_eq!(out[96], json!({"name": "c104"}));
        assert_eq!(out[97], json!({"name": 7}));
        assert_eq!(
            karat_core::json::py_json_dumps(&Json::Array(out[..2].to_vec())),
            "[{\"name\": \"c8\"}, {\"name\": \"c9\"}]"
        );
    }

    #[test]
    fn klaim_event_sesuai_manifest() {
        let c = CommentController;
        assert_eq!(
            c.events(),
            &[
                Event::Validate,
                Event::AfterInsert,
                Event::OnUpdate,
                Event::OnTrash
            ]
        );
    }
}
