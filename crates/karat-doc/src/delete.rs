//! Hapus dokumen (FR-DOC-1 bagian hapus, FR-DOC-11; docs/m3/delete.md 2.2, 2.6–2.11, 2.13): port
//! `frappe/model/delete_doc.py:delete_doc`, `add_to_deleted_document`, `delete_from_table`, `update_flags`,
//! `check_permission_and_not_submitted`, `delete_dynamic_links`, `delete_references`, `clear_references`,
//! `clear_timeline_references`, `insert_feed`, `frappe/utils/password.py:delete_all_passwords_for`,
//! `frappe/utils/global_search.py:delete_for_document`, `frappe/desk/doctype/tag/tag.py:delete_tags_for_document`, dan
//! `frappe/desk/reportview.py:delete_bulk`.
//!
//! Urutan per nama (delete.md 2.2): meta (`is_virtual_doctype` = `get_meta`), `exists`, lock `FOR UPDATE NOWAIT`,
//! `get_doc`, izin `delete` (Administrator dilewati) dan tolak submitted, pagar Karat ([`guard::check_delete`],
//! sebelum efek apa pun), `on_trash` + `on_change` (`flags.in_delete`), cek link statis lalu
//! dinamis ([`backlinks`], varian "You can disable"), revert seri, DELETE induk dan child (Single: `tabSingles`),
//! `after_delete`, lampiran (`remove_all`, [`crate::file::attach::remove_all`], S10), job `delete_dynamic_links` lewat antrean
//! `enqueue_after_commit` (M5 S10, M5-D9 a: dijalankan worker sesudah commit), DELETE `__Auth`/`__global_search`/`tabTag
//! Link`, Deleted Document (`db_insert` saja), `notify_update`, feed Comment `Deleted` (insert internal lewat
//! controller Comment sempit, dilewati bila `no_feed_on_delete`).
//!
//! Tidak di-port (D-4): DocType virtual dan DocType `DocType` (STUB S-DOC-12), `for_reload`.

use crate::backlinks::{self, LinkMethod};
use crate::controller::{self, Event, Use};
use crate::dispatch::run_method;
use crate::serialize::{AsDict, as_dict};
use crate::{DocState, db, guard, lifecycle, load, naming, pyval};
use indexmap::IndexMap;
use karat_core::jobs::EnqueueRequest;
use karat_core::messages::MsgPrint;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Argumen `frappe.delete_doc(...)` yang dipakai Karat. [`Default`] sama dengan default upstream: semua `False`
/// kecuali `ignore_missing=True`; pintu masuk HTTP (`frappe.client.delete`, REST v1/v2) memakai
/// `ignore_missing: false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteOpts {
    /// Lewati cek link (`check_if_doc_is_linked`, `..._dynamically_linked`).
    pub force: bool,
    /// Child DocType yang barisnya tidak di-DELETE.
    pub ignore_doctypes: Vec<String>,
    /// `doc.flags.ignore_permissions` (cek izin `delete` dilewati).
    pub ignore_permissions: bool,
    /// Lewati `on_trash` dan `on_change`.
    pub ignore_on_trash: bool,
    /// Dokumen yang tidak ada: `Ok(Deleted::Missing)` alih-alih `DoesNotExistError`.
    pub ignore_missing: bool,
    /// Tanpa Deleted Document.
    pub delete_permanently: bool,
}

impl Default for DeleteOpts {
    fn default() -> Self {
        Self {
            force: false,
            ignore_doctypes: Vec::new(),
            ignore_permissions: false,
            ignore_on_trash: false,
            ignore_missing: true,
            delete_permanently: false,
        }
    }
}

/// Hasil `delete_doc`: `Missing` = `return False` upstream (dokumen tidak ada, `ignore_missing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    Missing,
    Done,
}

/// Pesan `frappe.throw` saat lock `NOWAIT` gagal (delete_doc.py 170–176).
pub const LOCKED_MESSAGE: &str = "This document can not be deleted right now as it's being modified by another user. Please try again after some time.";

/// Path job `delete_dynamic_links` (`frappe.enqueue(...)`).
pub const DELETE_DYNAMIC_LINKS: &str = "frappe.model.delete_doc.delete_dynamic_links";

/// `frappe.delete_doc(doctype, name, ...)`. `name` list diproses berurutan (upstream `names`); nama yang tidak ada
/// dengan `ignore_missing` menghentikan loop dengan `Missing` seperti `return False`. DEV-46: nama yang tidak
/// [`naming::name_comparable`] diperlakukan sebagai tidak ada sebelum `exists` (tanpa query).
pub async fn delete_doc(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<Deleted> {
    // `is_virtual_doctype(doctype)` = `getattr(frappe.get_meta(doctype), "is_virtual", False)`: DocType yang tidak
    // ada melempar `DoesNotExistError` "DocType <dt> not found" di sini.
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.is_virtual() {
        // STUB S-DOC-12: DocType virtual (`controller.delete()` atau "must implement its own delete() method").
        return Err(FrappeError::not_implemented(format!(
            "hapus {doctype} (DocType virtual)"
        )));
    }
    // `names = name` (str/int dibungkus list); `for name in names or []`: `None` tidak menghapus apa pun.
    let names: Vec<Value> = match name {
        Value::Json(Json::Array(items)) => items.iter().map(pyval::from_json).collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    };
    for name in &names {
        if !naming::name_comparable(&meta, name) {
            // DEV-46 (U5 K1): nama bukan `str` pada DocType ber-`name` teks = dokumen yang tidak ada, tanpa query
            // (cabang `if not frappe.db.exists(doctype, name)` upstream). Upstream mengikat angka sehingga MariaDB
            // membandingkan `name` secara numerik dan menghapus massal ([`naming::name_comparable`]).
            tracing::warn!(
                doctype,
                name = ?name,
                "DEV-46: nama bukan str pada DocType ber-name teks diperlakukan sebagai dokumen tidak ada"
            );
            if !opts.ignore_missing {
                return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype(doctype));
            }
            return Ok(Deleted::Missing);
        }
        if delete_one(ctx, doctype, name, opts).await? == Deleted::Missing {
            return Ok(Deleted::Missing);
        }
    }
    Ok(Deleted::Done)
}

/// `dt == dn` Python (`frappe.db.exists`, `get_value` jalur Single, `delete_from_table`): hanya `str` yang bisa
/// sama dengan nama DocType.
fn name_is_doctype(doctype: &str, name: &Value) -> bool {
    matches!(name, Value::Str(s) if s == doctype)
}

/// Nomor error server MariaDB.
fn server_errno(e: &karat_db::DbError) -> Option<u16> {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| m.number()),
        _ => None,
    }
}

/// MariaDB 1146 (`ER_NO_SUCH_TABLE`): `frappe.db.is_table_missing`.
fn is_table_missing(e: &karat_db::DbError) -> bool {
    server_errno(e) == Some(1146)
}

/// MariaDB 1054 (`ER_BAD_FIELD_ERROR`): `frappe.db.is_missing_column`.
fn is_missing_column(e: &karat_db::DbError) -> bool {
    server_errno(e) == Some(1054)
}

/// `frappe.db.exists(doctype, name)` (database.py 1314–1347): `dt == dn` selalu ada (tanpa query), selain itu
/// `SELECT name ... LIMIT 1` dengan `ignore=True` (tabel tidak ada = tidak ada).
async fn exists(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<bool> {
    if doctype != "DocType" && name_is_doctype(doctype, name) {
        return Ok(true);
    }
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name`=? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    match karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await {
        Ok(rows) => Ok(!rows.is_empty()),
        Err(e) if is_table_missing(&e) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// `frappe.db.get_value(doctype, name, for_update=True, wait=False)`: `FOR UPDATE NOWAIT`; gagal kunci
/// (`QueryTimeoutError`/`QueryDeadlockError`) menjadi `frappe.throw(LOCKED_MESSAGE, exc=type(error))`. Bila `name ==
/// doctype` upstream membaca `tabSingles` tanpa lock (`get_values_from_single`); bacaan itu tidak berefek dan
/// dilewati.
async fn lock_nowait(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
    if name_is_doctype(doctype, name) {
        return Ok(());
    }
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name`=? ORDER BY `creation` DESC LIMIT 1 FOR UPDATE NOWAIT",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    if let Err(e) = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await {
        let e: FrappeError = e.into();
        if matches!(
            e.exc,
            ExcType::QueryTimeoutError | ExcType::QueryDeadlockError
        ) {
            return Err(ctx.throw(e.exc, LOCKED_MESSAGE));
        }
        return Err(e);
    }
    Ok(())
}

/// Teks msgprint dokumen submitted (delete_doc.py 314–323).
pub fn submitted_message(doctype: &str, name: &str) -> String {
    format!(
        "{doctype} {name}: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."
    )
}

/// `check_permission_and_not_submitted(doc)`.
async fn check_permission_and_not_submitted(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !st.flags.ignore_permissions && ctx.user != "Administrator" {
        lifecycle::check_permission(ctx, st, "delete").await?;
    }
    let docstatus = st
        .doc
        .get("docstatus")
        .map(crate::docstatus::docstatus_from_value)
        .transpose()?
        .unwrap_or(0);
    if st.meta().is_submittable() && docstatus == 1 {
        let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
        ctx.msgprint(
            MsgPrint::new(submitted_message(&st.doc.doctype, &name))
                .raise(ExcType::ValidationError)
                .indicator("red"),
        )?;
    }
    Ok(())
}

/// Cek link statis lalu dinamis untuk Delete, dengan varian `LinkExistsError` "You can disable this {dt} instead of
/// deleting it." untuk DocType ber-field `enabled`/`disabled` (pesan pertama tetap di `message_log`).
async fn check_links(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let res = match backlinks::check_if_doc_is_linked(ctx, st, LinkMethod::Delete).await {
        Ok(()) => backlinks::check_if_doc_is_dynamically_linked(ctx, st, LinkMethod::Delete).await,
        Err(e) => Err(e),
    };
    match res {
        Err(e) if e.exc == ExcType::LinkExistsError => {
            let meta = st.metas.parent.clone();
            if meta.has_field("enabled") || meta.has_field("disabled") {
                return Err(ctx.throw(
                    ExcType::LinkExistsError,
                    format!(
                        "You can disable this {} instead of deleting it.",
                        st.doc.doctype
                    ),
                ));
            }
            Err(e)
        }
        other => other,
    }
}

/// Child DocType unik (urutan field) yang barisnya ikut dihapus: field Table non-computed yang meta-nya bukan
/// virtual, dikurangi `ignore_doctypes`.
async fn child_doctypes(
    ctx: &mut Ctx,
    st: &DocState,
    ignore_doctypes: &[String],
) -> FrappeResult<Vec<String>> {
    let meta = st.metas.parent.clone();
    let mut out: Vec<String> = Vec::new();
    for df in meta.table_fields(false) {
        let Some(child) = df.options().filter(|o| !o.is_empty()) else {
            continue;
        };
        let child_meta = karat_meta::get_meta(ctx, child).await?;
        if child_meta.is_virtual()
            || ignore_doctypes.iter().any(|d| d == child)
            || out.iter().any(|d| d == child)
        {
            continue;
        }
        out.push(child.to_owned());
    }
    Ok(out)
}

/// `delete_from_table(doctype, name, ignore_doctypes, doc)`.
async fn delete_from_table(
    ctx: &mut Ctx,
    st: &DocState,
    doctype: &str,
    name: &Value,
    ignore_doctypes: &[String],
) -> FrappeResult<()> {
    if doctype != "DocType" && name_is_doctype(doctype, name) {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabSingles` WHERE `doctype`=?",
            std::slice::from_ref(name),
        )
        .await?;
        // `doc.clear_cache()` (`model/document.py:clear_document_cache`): `value_cache.pop` sekarang, Redis setelah
        // commit dan rollback (L5-02); Karat: L1 Single proses ini sekarang, semua proses setelah transaksi.
        karat_db::singles::invalidate(&ctx.site, doctype);
        crate::single::invalidate_after_tx(ctx, doctype);
    } else {
        let sql = format!(
            "DELETE FROM {} WHERE `name`=?",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        karat_db::execute(&mut ctx.db, &sql, std::slice::from_ref(name)).await?;
    }
    for child in child_doctypes(ctx, st, ignore_doctypes).await? {
        let sql = format!(
            "DELETE FROM {} WHERE `parenttype`=? AND `parent`=?",
            karat_db::quote_ident(&karat_db::table_name(&child))
        );
        karat_db::execute(&mut ctx.db, &sql, &[Value::from(doctype), name.clone()]).await?;
    }
    Ok(())
}

/// Error yang ditelan [`delete_where`]: `delete_all_passwords_for` menelan kolom tidak ada
/// (`frappe.db.is_missing_column`), `delete_tags_for_document` melewati tabel yang tidak ada
/// (`frappe.db.table_exists("Tag Link")`), `delete_for_document` tidak menelan apa pun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Swallow {
    Nothing,
    MissingColumn,
    MissingTable,
}

/// `frappe.db.delete(<tabel>, {a: x, b: y})`.
async fn delete_where(
    ctx: &mut Ctx,
    table: &str,
    cols: [&str; 2],
    params: [Value; 2],
    swallow: Swallow,
) -> FrappeResult<()> {
    let sql = format!(
        "DELETE FROM {} WHERE {}=? AND {}=?",
        karat_db::quote_ident(table),
        karat_db::quote_ident(cols[0]),
        karat_db::quote_ident(cols[1])
    );
    match karat_db::execute(&mut ctx.db, &sql, &params).await {
        Ok(_) => Ok(()),
        Err(e) if swallow == Swallow::MissingColumn && is_missing_column(&e) => Ok(()),
        Err(e) if swallow == Swallow::MissingTable && is_table_missing(&e) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// `add_to_deleted_document(doc)`: `frappe.get_doc(doctype="Deleted Document", deleted_doctype, deleted_name,
/// data=doc.as_json(), owner=session.user).db_insert()` (tanpa lifecycle; nama hash, `creation`/`modified`/
/// `modified_by` diisi `db_insert`).
async fn add_to_deleted_document(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.doc.doctype == "Deleted Document" {
        return Ok(());
    }
    let data = as_dict(&st.doc, &st.metas, AsDict::default())?;
    let data = karat_core::json::as_json(&Json::Object(data));
    let mut values = IndexMap::new();
    values.insert(
        "deleted_doctype".to_owned(),
        Value::from(st.doc.doctype.as_str()),
    );
    values.insert(
        "deleted_name".to_owned(),
        st.doc.get("name").cloned().unwrap_or(Value::Null),
    );
    values.insert("data".to_owned(), Value::Str(data));
    values.insert("owner".to_owned(), Value::from(ctx.user.as_str()));
    let mut deleted = DocState::from_values(ctx, "Deleted Document", values).await?;
    let meta = deleted.metas.parent.clone();
    // `db_insert` -> `set_new_name(doc)`: `before_naming`, lalu `autoname` (tanpa Document Naming Rule untuk
    // Deleted Document), lalu hash (`naming::set_new_name` di `db_insert`).
    run_method(ctx, &mut deleted, Event::BeforeNaming).await?;
    run_method(ctx, &mut deleted, Event::Autoname).await?;
    db::db_insert(ctx, &mut deleted.doc, &meta).await
}

/// `insert_feed(doc)`: Comment `Deleted` lewat `insert(ignore_permissions=True)` (controller Comment sempit,
/// `Use::InternalInsert`), kecuali kelas controller punya `no_feed_on_delete`. `full_name=get_fullname(doc.owner)`
/// bukan kolom Comment (dibuang `db_insert`), jadi tidak dibaca.
async fn insert_feed(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if controller::no_feed_on_delete(&st.doc.doctype)? {
        return Ok(());
    }
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let mut values = IndexMap::new();
    values.insert("comment_type".to_owned(), Value::from("Deleted"));
    values.insert(
        "reference_doctype".to_owned(),
        Value::from(st.doc.doctype.as_str()),
    );
    values.insert(
        "subject".to_owned(),
        Value::Str(format!("{} {name}", st.doc.doctype)),
    );
    let mut feed = DocState::from_values(ctx, "Comment", values).await?;
    feed.flags.ignore_permissions = true;
    feed.flags.internal_use = Some(Use::InternalInsert);
    lifecycle::insert(ctx, &mut feed).await
}

/// Satu nama `delete_doc` (DocType biasa dan Single).
async fn delete_one(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: &DeleteOpts,
) -> FrappeResult<Deleted> {
    if !exists(ctx, doctype, name).await? {
        if !opts.ignore_missing {
            // `raise frappe.DoesNotExistError(doctype=doctype)`: tanpa pesan.
            return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype(doctype));
        }
        return Ok(Deleted::Missing);
    }
    if doctype == "DocType" {
        // STUB S-DOC-12: hapus DocType (Custom Field, `__global_search`, `delete_controllers`, DDL).
        return Err(FrappeError::not_implemented("hapus DocType"));
    }
    lock_nowait(ctx, doctype, name).await?;
    let Some(loaded) = load::get_doc_by(ctx, doctype, name, false).await? else {
        return Err(load::not_found(ctx, doctype, &pyval::cstr(name)));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    // update_flags.
    if opts.ignore_permissions {
        st.flags.ignore_permissions = true;
    }
    check_permission_and_not_submitted(ctx, &st).await?;
    // Pagar Karat sebelum efek pertama (`on_trash`): status controller + konfigurasi otomasi.
    let meta = st.metas.parent.clone();
    guard::check_delete(ctx, &meta).await?;
    st.flags.force_delete = opts.force;
    if !opts.ignore_on_trash {
        run_method(ctx, &mut st, Event::OnTrash).await?;
        st.flags.in_delete = true;
        run_method(ctx, &mut st, Event::OnChange).await?;
    }
    if !opts.force {
        check_links(ctx, &st).await?;
    }
    naming::update_naming_series(ctx, &st).await?;
    delete_from_table(ctx, &st, doctype, name, &opts.ignore_doctypes).await?;
    run_method(ctx, &mut st, Event::AfterDelete).await?;
    // `remove_all(doctype, name, from_delete=True, delete_permanently=...)` (delete_doc.py 208-209).
    crate::file::attach::remove_all(ctx, doctype, name, opts.delete_permanently).await?;
    // `frappe.enqueue("frappe.model.delete_doc.delete_dynamic_links", doctype=doc.doctype, name=doc.name,
    // now=frappe.in_test or ..., enqueue_after_commit=True)` (delete_doc.py 211-225): lewat antrean (M5-D9 a,
    // DEV-29 dipersempit), didorong sesudah commit dan dijalankan worker; dibuang saat rollback.
    let mut job = EnqueueRequest::new(DELETE_DYNAMIC_LINKS);
    job.enqueue_after_commit = true;
    job.kwargs
        .insert("doctype".into(), Json::String(st.doc.doctype.clone()));
    job.kwargs.insert(
        "name".into(),
        st.doc.get("name").map_or(Json::Null, Value::to_json),
    );
    ctx.enqueue(job).await?;
    // delete_all_passwords_for(doctype, name).
    delete_where(
        ctx,
        "__Auth",
        ["doctype", "name"],
        [Value::from(doctype), name.clone()],
        Swallow::MissingColumn,
    )
    .await?;
    // doc.clear_cache(): Karat tidak meng-cache dokumen (bukan stub); Single dibuang di delete_from_table.
    let doc_name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doc_doctype = Value::from(st.doc.doctype.as_str());
    delete_where(
        ctx,
        "__global_search",
        ["doctype", "name"],
        [doc_doctype.clone(), doc_name.clone()],
        Swallow::Nothing,
    )
    .await?;
    delete_where(
        ctx,
        "tabTag Link",
        ["document_type", "document_name"],
        [doc_doctype, doc_name],
        Swallow::MissingTable,
    )
    .await?;
    if !opts.delete_permanently {
        add_to_deleted_document(ctx, &st).await?;
    }
    lifecycle::notify_update(ctx, &st);
    insert_feed(ctx, &st).await?;
    Ok(Deleted::Done)
}

/// Tabel `delete_references`/`clear_references` job `delete_dynamic_links` (delete_doc.py 542–558), berurutan.
pub const DYNAMIC_LINK_DELETES: [(&str, &str, &str); 10] = [
    ("Submission Queue", "ref_doctype", "ref_docname"),
    ("ToDo", "reference_type", "reference_name"),
    ("Email Unsubscribe", "reference_doctype", "reference_name"),
    ("DocShare", "share_doctype", "share_name"),
    ("Version", "ref_doctype", "docname"),
    ("Comment", "reference_doctype", "reference_name"),
    ("View Log", "reference_doctype", "reference_name"),
    ("Document Follow", "ref_doctype", "ref_docname"),
    ("Notification Log", "document_type", "document_name"),
    ("Communication Link", "link_doctype", "link_name"),
];

/// `clear_references` setelah DELETE (referensi di-NULL-kan).
pub const DYNAMIC_LINK_CLEARS: [(&str, &str, &str); 3] = [
    ("Communication", "reference_doctype", "reference_name"),
    ("Activity Log", "reference_doctype", "reference_name"),
    ("Activity Log", "timeline_doctype", "timeline_name"),
];

/// Daftarkan job `karat-doc` di registri komposisi (`karat_cli::registry`): `delete_dynamic_links`.
pub fn register_jobs(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        DELETE_DYNAMIC_LINKS,
        delete_dynamic_links_job,
    ));
}

/// Handler job `frappe.model.delete_doc.delete_dynamic_links(doctype, name)` (dijalankan worker dengan `Ctx` job:
/// transaksi baru, user peng-enqueue). Argumen JSON apa adanya ([`pyval::from_json`]; `doc.name` int untuk DocType
/// autoincrement, seperti nilai Python yang dipickle upstream).
pub fn delete_dynamic_links_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let arg = |k: &str| {
            kwargs.get(k).map(pyval::from_json).ok_or_else(|| {
                FrappeError::new(
                    ExcType::TypeError,
                    format!("delete_dynamic_links() missing 1 required positional argument: '{k}'"),
                )
            })
        };
        let (doctype, name) = (arg("doctype")?, arg("name")?);
        delete_dynamic_links(ctx, &doctype, &name).await?;
        Ok(None)
    })
}

/// `delete_dynamic_links(doctype, name)` (delete_doc.py 542-558): SQL mentah tanpa controller.
pub async fn delete_dynamic_links(
    ctx: &mut Ctx,
    doctype: &Value,
    name: &Value,
) -> FrappeResult<()> {
    let params = [doctype.clone(), name.clone()];
    for (dt, dt_field, name_field) in DYNAMIC_LINK_DELETES {
        let sql = format!(
            "DELETE FROM {} WHERE {}=? AND {}=?",
            karat_db::quote_ident(&karat_db::table_name(dt)),
            karat_db::quote_ident(dt_field),
            karat_db::quote_ident(name_field)
        );
        karat_db::execute(&mut ctx.db, &sql, &params).await?;
    }
    for (dt, dt_field, name_field) in DYNAMIC_LINK_CLEARS {
        let (f1, f2) = (
            karat_db::quote_ident(dt_field),
            karat_db::quote_ident(name_field),
        );
        let sql = format!(
            "UPDATE {} SET {f1}=NULL, {f2}=NULL WHERE {f1}=? AND {f2}=?",
            karat_db::quote_ident(&karat_db::table_name(dt))
        );
        karat_db::execute(&mut ctx.db, &sql, &params).await?;
    }
    Ok(())
}

/// Langkah per putaran `delete_bulk`: hasil satu item sebelum commit/rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkStep {
    Deleted,
    Failed,
}

/// Rencana putaran `delete_bulk` setelah satu lintasan: `Some(sisa)` = rekursi dengan item gagal (pesan dibersihkan
/// dulu), `None` = selesai (`undeleted` dikembalikan apa adanya, kosong bila semua sukses).
pub fn bulk_next<T: Clone>(items: &[T], undeleted: &[T]) -> Option<Vec<T>> {
    if !undeleted.is_empty() && items.len() != undeleted.len() {
        Some(undeleted.to_vec())
    } else {
        None
    }
}

/// Target `frappe.delete_doc(doctype, d)` untuk satu item `delete_bulk` (W10, S9).
#[derive(Debug, Clone, PartialEq)]
pub enum BulkTarget {
    /// DocType teks dan argumen `name` apa adanya (str, int/bool, None, list, dict, float).
    Doc { doctype: String, name: Json },
    /// Galat yang dilempar `frappe.delete_doc` sebelum dokumen disentuh (`is_virtual_doctype(doctype)` untuk DocType
    /// yang tidak dikenal atau bukan teks). `thrown`: lewat `frappe.throw` (pesan masuk `message_log`).
    Fail {
        exc: ExcType,
        message: String,
        thrown: bool,
    },
}

impl BulkTarget {
    fn error(exc: ExcType, message: &str, thrown: bool) -> FrappeError {
        if thrown {
            FrappeError::throw(exc, message)
        } else {
            FrappeError::new(exc, message)
        }
    }
}

/// Nama `delete_doc` dari nilai JSON item: `bool` Python adalah `int` (`isinstance(True, int)`, cabang `names =
/// [name]`), jadi `true`/`false` menjadi `Int` 1/0 seperti yang dikirim pymysql (`converters.escape_bool`). Upstream
/// lalu membandingkan kolom teks `name` dengan angka di semua query nama (`frappe.db.exists`, `get_doc`,
/// `delete_from_table` `frappe.db.delete(doctype, {"name": name})`, child `parent = name`, `__Auth`, lampiran):
/// MariaDB mengubah nama ke angka, sehingga satu item `true` menghapus dokumen pertama yang cocok (Deleted Document
/// hanya untuk dokumen itu) lalu SEMUA baris yang namanya bernilai `1` (`1-...`, nama hash berawalan `1`), dan
/// `false`/`0` hampir semua nama berawalan huruf, tanpa cek izin selain dokumen pertama. Sejak M5 Karat tidak meniru
/// ini (DEV-46, K-GATE2-10): [`delete_doc`] memperlakukan `Int` pada DocType ber-`name` teks sebagai dokumen yang
/// tidak ada ([`naming::name_comparable`]); untuk DocType autoincrement (kolom bigint) angka tetap diteruskan.
fn delete_name(j: &Json) -> Value {
    match j {
        Json::Bool(b) => Value::Int(i64::from(*b)),
        other => pyval::from_json(other),
    }
}

/// `frappe.delete_doc(doctype, name)` untuk argumen `name` JSON apa pun (`model/delete_doc.py:delete_doc`): str/int
/// (termasuk `bool`, [`delete_name`]) dibungkus list, None tidak menghapus apa pun, list per elemen, dict per key,
/// float `TypeError` (tidak iterable). `is_virtual_doctype(doctype)` (meta) selalu lebih dulu.
async fn delete_doc_json(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<()> {
    let is_float =
        |v: &Json| matches!(v, Json::Number(n) if n.as_i64().is_none() && n.as_u64().is_none());
    let names: Vec<Json> = match name {
        Json::Object(m) => m.keys().map(|k| Json::String(k.clone())).collect(),
        Json::Array(items) => items.clone(),
        v if is_float(v) => {
            karat_meta::get_meta(ctx, doctype).await?;
            return Err(FrappeError::new(
                ExcType::TypeError,
                "'float' object is not iterable",
            ));
        }
        other => {
            delete_doc(ctx, doctype, &delete_name(other), &DeleteOpts::default()).await?;
            return Ok(());
        }
    };
    karat_meta::get_meta(ctx, doctype).await?;
    // `for name in names`: nama yang tidak ada menghentikan loop (`return False`); nama float gagal di
    // `frappe.db.exists` (`get_values`: `Unsupported filters type: float`).
    for n in &names {
        if is_float(n) {
            return Err(FrappeError::new(
                ExcType::ValueError,
                "Unsupported filters type: float",
            ));
        }
        let single = match n {
            Json::Array(_) | Json::Object(_) => Value::Json(Json::Array(vec![n.clone()])),
            other => delete_name(other),
        };
        if delete_doc(ctx, doctype, &single, &DeleteOpts::default()).await? == Deleted::Missing {
            break;
        }
    }
    Ok(())
}

/// `", ".join(items)` Python: elemen pertama yang bukan `str` -> `TypeError: sequence item {i}: expected str instance,
/// {tipe} found` (`Objects/unicodeobject.c:PyUnicode_Join`; cabang `elif undeleted_items:` `delete_bulk`).
pub fn py_join(items: &[Json]) -> FrappeResult<String> {
    if let Some(i) = items.iter().position(|v| !v.is_string()) {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "sequence item {i}: expected str instance, {} found",
                karat_db::query::py::type_name(&items[i])
            ),
        ));
    }
    Ok(items.iter().map(py_str).collect::<Vec<_>>().join(", "))
}

/// `str(x)` Python untuk teks pesan `delete_bulk` (`description`, `", ".join`).
fn py_str(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => pyval::cstr(&pyval::from_json(other)),
    }
}

/// `frappe.msgprint(msg, realtime=True, title=...)` (`utils/messages.py:msgprint`): diterbitkan sebagai event
/// `msgprint` ke room user sesi (`publish_realtime`), tidak masuk `message_log`; `flags.mute_messages` membungkamnya.
async fn msgprint_realtime(ctx: &mut Ctx, text: String, title: &str) {
    if ctx.flags.mute_messages {
        return;
    }
    let message = MsgPrint::new(text).title(title).build().to_json();
    karat_http::bridge::publish_realtime(
        ctx,
        karat_core::realtime::RealtimeMsg::new("msgprint", message),
        karat_core::realtime::PublishMode::Now,
    )
    .await;
}

/// `frappe.desk.reportview.delete_bulk(doctype, items)` (`desk/reportview.py:delete_bulk` 819-859) untuk item JSON
/// apa pun: `frappe.delete_doc` per item (default `ignore_missing=True`); bila `len(items) >= 5`, event `progress`
/// (`{"description": d, "progress": [i+1, n], "title": "Deleting <doctype>"}`, room user sesi) terbit sebelum commit;
/// commit per item yang sukses diikuti [`Ctx::flush_after_commit`] (M4-D10: `list_update` item itu terbit sebelum
/// `progress` berikutnya), rollback per item yang gagal; bila sebagian gagal, pesan dibersihkan lalu item gagal dicoba
/// lagi. Akhirnya msgprint `realtime=True` "Bulk Operation Failed"/"Bulk Operation Successful". Mengembalikan item yang
/// gagal (`[]` bila semua sukses); item gagal yang bukan teks membuat `", ".join(...)` `TypeError` sebelum msgprint.
/// `doctype` = argumen `doctype` asli sebagai teks (`str(doctype)`, judul dan pesan). Satu-satunya fungsi `karat_doc`
/// yang commit sendiri (M3-D4). D-4 tidak ditelan: transaksi item itu di-rollback lalu error diteruskan.
pub async fn delete_bulk_items(
    ctx: &mut Ctx,
    doctype: &str,
    items: Vec<(Json, BulkTarget)>,
) -> FrappeResult<Vec<Json>> {
    let mut items = items;
    loop {
        let n = items.len();
        let mut undeleted: Vec<(Json, BulkTarget)> = Vec::new();
        for (i, (d, target)) in items.iter().enumerate() {
            let res = match target {
                BulkTarget::Doc { doctype: dt, name } => delete_doc_json(ctx, dt, name).await,
                BulkTarget::Fail {
                    exc,
                    message,
                    thrown,
                } => Err(BulkTarget::error(*exc, message, *thrown)),
            };
            let step = match res {
                Ok(()) => {
                    if n >= 5 {
                        let msg = serde_json::json!({
                            "progress": [i + 1, n],
                            "title": format!("Deleting {doctype}"),
                            "description": d,
                        });
                        let user = ctx.user.clone();
                        karat_http::bridge::publish_realtime(
                            ctx,
                            karat_core::realtime::RealtimeMsg::new("progress", msg).user(user),
                            karat_core::realtime::PublishMode::Now,
                        )
                        .await;
                    }
                    // Commit yang gagal juga tertangkap `except Exception` upstream.
                    match ctx.db.commit_and_chain().await {
                        Ok(()) => {
                            ctx.flush_after_commit().await;
                            BulkStep::Deleted
                        }
                        Err(_) => BulkStep::Failed,
                    }
                }
                Err(mut e) => {
                    ctx.absorb_pending_message(&mut e);
                    if e.exc == ExcType::NotImplementedError {
                        ctx.db
                            .rollback_and_chain()
                            .await
                            .map_err(FrappeError::from)?;
                        return Err(e);
                    }
                    BulkStep::Failed
                }
            };
            if step == BulkStep::Failed {
                undeleted.push((d.clone(), target.clone()));
                ctx.db
                    .rollback_and_chain()
                    .await
                    .map_err(FrappeError::from)?;
            }
        }
        if let Some(rest) = bulk_next(&items, &undeleted) {
            ctx.clear_messages();
            items = rest;
            continue;
        }
        if undeleted.is_empty() {
            msgprint_realtime(
                ctx,
                format!("Deleted {n} records from {doctype} doctype"),
                "Bulk Operation Successful",
            )
            .await;
            return Ok(Vec::new());
        }
        let failed: Vec<Json> = undeleted.into_iter().map(|(d, _)| d).collect();
        let joined = py_join(&failed)?;
        msgprint_realtime(
            ctx,
            format!("Failed to delete {} documents: {joined}", failed.len()),
            "Bulk Operation Failed",
        )
        .await;
        return Ok(failed);
    }
}

/// [`delete_bulk_items`] untuk DocType teks dan nama teks (kontrak M3, `docs/m3/interfaces.md`).
pub async fn delete_bulk(
    ctx: &mut Ctx,
    doctype: &str,
    items: Vec<String>,
) -> FrappeResult<Vec<String>> {
    let targets = items
        .into_iter()
        .map(|d| {
            let target = BulkTarget::Doc {
                doctype: doctype.to_owned(),
                name: Json::String(d.clone()),
            };
            (Json::String(d), target)
        })
        .collect();
    let failed = delete_bulk_items(ctx, doctype, targets).await?;
    Ok(failed.iter().map(py_str).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `bool` item `delete_items` adalah `int` Python dan dikirim pymysql sebagai angka (`True` -> `1`), bukan teks
    /// JSON `true`; str/int/None tetap seperti `pyval::from_json`.
    #[test]
    fn nama_bool_diikat_sebagai_angka() {
        assert_eq!(delete_name(&json!(true)), Value::Int(1));
        assert_eq!(delete_name(&json!(false)), Value::Int(0));
        assert_eq!(delete_name(&json!("x")), Value::Str("x".into()));
        assert_eq!(delete_name(&json!(7)), Value::Int(7));
        assert_eq!(delete_name(&json!(null)), Value::Null);
    }

    #[test]
    fn opsi_default_seperti_upstream() {
        let o = DeleteOpts::default();
        assert!(o.ignore_missing);
        assert!(!o.force && !o.ignore_permissions && !o.ignore_on_trash && !o.delete_permanently);
        assert!(o.ignore_doctypes.is_empty());
    }

    #[test]
    fn nama_sama_dengan_doctype_hanya_str() {
        assert!(name_is_doctype("KT Single", &Value::from("KT Single")));
        assert!(!name_is_doctype("KT Single", &Value::from("kt single")));
        assert!(!name_is_doctype("5", &Value::Int(5)));
    }

    #[test]
    fn pesan_submitted() {
        assert_eq!(
            submitted_message("KT Submittable", "KTS-00008"),
            "KT Submittable KTS-00008: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."
        );
    }

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| (*x).to_owned()).collect()
    }

    /// `", ".join(undeleted_items)` (`reportview.py:delete_bulk` cabang `elif undeleted_items:`).
    #[test]
    fn join_item_bukan_str() {
        assert_eq!(py_join(&[json!("a"), json!("b")]).unwrap(), "a, b");
        assert_eq!(py_join(&[]).unwrap(), "");
        assert_eq!(
            py_join(&[json!(7), json!(3)])
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: sequence item 0: expected str instance, int found".into())
        );
        assert_eq!(
            py_join(&[json!("a"), json!(3)])
                .err()
                .map(|e| e.exception_line()),
            Some("TypeError: sequence item 1: expected str instance, int found".into())
        );
    }

    #[test]
    fn rencana_delete_bulk() {
        // Semua sukses.
        assert_eq!(bulk_next(&v(&["c", "b", "a"]), &[]), None);
        // Sebagian gagal: rekursi dengan yang gagal.
        assert_eq!(bulk_next(&v(&["c", "b", "a"]), &v(&["b"])), Some(v(&["b"])));
        // Semua gagal: berhenti, kembalikan yang gagal.
        assert_eq!(bulk_next(&v(&["b"]), &v(&["b"])), None);
        assert_eq!(bulk_next(&v(&["c", "b"]), &v(&["c", "b"])), None);
    }

    #[test]
    fn tabel_job_delete_dynamic_links() {
        let tables: Vec<&str> = DYNAMIC_LINK_DELETES.iter().map(|t| t.0).collect();
        assert_eq!(
            tables,
            [
                "Submission Queue",
                "ToDo",
                "Email Unsubscribe",
                "DocShare",
                "Version",
                "Comment",
                "View Log",
                "Document Follow",
                "Notification Log",
                "Communication Link"
            ]
        );
        assert_eq!(DYNAMIC_LINK_CLEARS[0].0, "Communication");
        assert_eq!(DYNAMIC_LINK_CLEARS[2].1, "timeline_doctype");
    }
}
