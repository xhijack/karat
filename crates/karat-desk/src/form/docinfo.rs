//! `frappe/desk/form/load.py:get_docinfo` (FR-DESK-3): 23 key `docinfo` dalam urutan upstream, dihitung dari
//! query nyata (document.md §2.4, §4.1). `permissions` dan `shared` dari `karat-perm` (FR-PERM, M2 S9). Comment
//! dibagi `add_comments` (141-175) lewat `core/doctype/comment/comment.py:get_document_comments` (181-219) dengan hook
//! `has_permission` Comment (`karat_perm::hooks::comment`, M4 S13). Sejak M5 S19 Comment tipe `Comment` lewat
//! `frappe.utils.markdown` ([`karat_core::markdown::markdown`]; sintaks di luar subset D-4 S-DESK-09) dan
//! Communication beserta lampirannya (`_get_communications`, juga method `get_communications`) nyata. Hook
//! `additional_timeline_content` app lain tetap D-4 hanya bila terdaftar (STUB S-DOC-10).
//!
//! Method whitelisted `frappe.desk.form.load.get_docinfo` ([`register`]) memuat dokumen lewat
//! `frappe.get_lazy_doc(doctype, name, check_permission=True)` (`model/document.py:get_lazy_doc` 380-391) lalu menaruh
//! hasilnya di `frappe.response["docinfo"]` (respons `{"docinfo": ...}` tanpa `message`).

use karat_core::{BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::pyval;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

fn row_json(row: karat_db::Row) -> Json {
    Json::Object(row.into_iter().map(|(k, v)| (k, v.to_json())).collect())
}

fn rows_json(rows: Vec<karat_db::Row>) -> Vec<Json> {
    rows.into_iter().map(row_json).collect()
}

/// `frappe.get_all(dt, fields, filters)` statis: SQL tetap dengan parameter bind (D-6), urutan dan kolom sama
/// dengan query oracle (document.md §4.1).
async fn query(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<karat_db::Row>> {
    Ok(karat_db::sql(&mut ctx.db, sql, params).await?)
}

/// `get_communication_data(doctype, name, start, limit)`: CTE `tabCommunication` + `tabCommunication Link`
/// (`cte_limit = limit + start`).
async fn communication_data(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    start: i64,
    limit: i64,
) -> FrappeResult<Vec<karat_db::Row>> {
    const FIELDS: &str = "C.name, C.communication_type, C.communication_medium, C.communication_date, C.content, \
        C.sender, C.sender_full_name, C.cc, C.bcc, C.creation AS creation, C.subject, C.delivery_status, \
        C._liked_by, C.reference_doctype, C.reference_name, C.read_by_recipient, C.recipients";
    let user_cond = if doctype == "User" {
        " AND NOT (C.reference_doctype='User' AND C.communication_type='Communication')"
    } else {
        ""
    };
    let sql = format!(
        "WITH part1 AS (SELECT {FIELDS} FROM `tabCommunication` as C \
         WHERE C.communication_type IN ('Communication', 'Automated Message') \
         AND (C.reference_doctype = ? AND C.reference_name = ?){user_cond} \
         ORDER BY C.communication_date DESC LIMIT ?), \
         part2 AS (SELECT {FIELDS} FROM `tabCommunication` as C \
         INNER JOIN `tabCommunication Link` ON C.name=`tabCommunication Link`.parent \
         WHERE C.communication_type IN ('Communication', 'Automated Message') \
         AND `tabCommunication Link`.link_doctype = ? AND `tabCommunication Link`.link_name = ?{user_cond} \
         ORDER BY `tabCommunication Link`.communication_date DESC LIMIT ?) \
         SELECT * FROM (SELECT * FROM part1 UNION SELECT * FROM part2) AS combined \
         ORDER BY communication_date DESC LIMIT ? OFFSET ?"
    );
    query(
        ctx,
        &sql,
        &[
            Value::from(doctype),
            Value::from(name),
            Value::Int(limit.saturating_add(start)),
            Value::from(doctype),
            Value::from(name),
            Value::Int(limit.saturating_add(start)),
            Value::Int(limit),
            Value::Int(start),
        ],
    )
    .await
}

/// `_get_communications(doctype, name, start, limit)` (`load.py` 287-300): setiap baris `Communication`/`Automated
/// Message` diberi `attachments = json.dumps(frappe.get_all("File", fields=["file_url", "is_private"], filters=
/// {"attached_to_doctype": "Communication", "attached_to_name": c.name}))` (urut default File `creation desc`).
pub async fn get_communications_rows(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    start: i64,
    limit: i64,
) -> FrappeResult<Vec<Json>> {
    let rows = communication_data(ctx, doctype, name, start, limit).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let typ = row.get("communication_type").map(pyval::cstr);
        let cname = row.get("name").cloned().unwrap_or(Value::Null);
        let mut obj = match row_json(row) {
            Json::Object(m) => m,
            _ => Map::new(),
        };
        if matches!(typ.as_deref(), Some("Communication" | "Automated Message")) {
            let files = rows_json(
                query(
                    ctx,
                    "SELECT `file_url`, `is_private` FROM `tabFile` WHERE `attached_to_doctype` = 'Communication' \
                     AND `attached_to_name` = ? ORDER BY `creation` DESC",
                    &[cname],
                )
                .await?,
            );
            obj.insert(
                "attachments".into(),
                Json::String(karat_core::json::py_json_dumps(&Json::Array(files))),
            );
        }
        out.push(Json::Object(obj));
    }
    Ok(out)
}

/// `get_document_email(doctype, name)`: `<lokal>+<quote(doctype)>=<quote(name)>@<domain>`.
async fn document_email(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Json> {
    let rows = query(
        ctx,
        "SELECT `email_id` FROM `tabEmail Account` WHERE `enable_incoming` = 1 AND `enable_automatic_linking` = 1 \
         ORDER BY `creation` DESC LIMIT 1",
        &[],
    )
    .await?;
    let Some(email) = rows
        .first()
        .and_then(|r| r.get("email_id"))
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
    else {
        return Ok(Json::Null);
    };
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    let quote = crate::www::urlparse::quote;
    Ok(Json::String(format!(
        "{local}+{}={}@{domain}",
        quote(doctype, ""),
        quote(name, "")
    )))
}

/// `frappe.utils.add_user_info(users, user_info)`: `get_all("User", {"name": ("in", users)}, [...])` urut
/// `creation desc`.
async fn user_info(ctx: &mut Ctx, users: &[String]) -> FrappeResult<Map<String, Json>> {
    let mut out = Map::new();
    if users.is_empty() {
        return Ok(out);
    }
    let placeholders = vec!["?"; users.len()].join(", ");
    let sql = format!(
        "SELECT `full_name`, `user_image`, `name`, `email`, `time_zone` FROM `tabUser` \
         WHERE `name` IN ({placeholders}) ORDER BY `creation` DESC"
    );
    let params: Vec<Value> = users.iter().map(|u| Value::from(u.as_str())).collect();
    for r in query(ctx, &sql, &params).await? {
        let get = |k: &str| r.get(k).cloned().unwrap_or(Value::Null);
        let name = get("name");
        let fullname = if pyval::truthy(&get("full_name")) {
            get("full_name")
        } else {
            name.clone()
        };
        let mut info = Map::new();
        info.insert("fullname".into(), fullname.to_json());
        info.insert("image".into(), get("user_image").to_json());
        info.insert("name".into(), name.to_json());
        info.insert("email".into(), get("email").to_json());
        info.insert("time_zone".into(), get("time_zone").to_json());
        let key = pyval::cstr(&name);
        match out.get_mut(&key) {
            Some(Json::Object(existing)) => existing.extend(info),
            _ => {
                out.insert(key, Json::Object(info));
            }
        }
    }
    Ok(out)
}

/// Kumpulkan nilai `key` dari baris JSON (`d.owner for d in docinfo.versions`).
fn collect(rows: &[Json], key: &str, users: &mut Vec<String>) {
    for r in rows {
        if let Some(Json::String(s)) = r.get(key)
            && !users.contains(s)
        {
            users.push(s.clone());
        }
    }
}

/// `get_docinfo(doc)` -> nilai `frappe.response["docinfo"]`.
pub async fn get_docinfo(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<Json> {
    let doctype = doc.doctype.clone();
    let name = pyval::cstr(doc.get("name").unwrap_or(&Value::Null));
    let dt = Value::from(doctype.as_str());
    let dn = Value::from(name.as_str());

    let all_communications = get_communications_rows(ctx, &doctype, &name, 0, 21).await?;
    let is_auto =
        |m: &Json| m.get("communication_type").and_then(Json::as_str) == Some("Automated Message");
    let (automated_messages, communications): (Vec<Json>, Vec<Json>) =
        all_communications.into_iter().partition(is_auto);

    // `docinfo = frappe._dict(user_info={})`, lalu `add_comments(doc, docinfo)` (tujuh key log), lalu `update`.
    let mut d = Map::new();
    d.insert("user_info".into(), Json::Object(Map::new()));
    add_comments(ctx, doc, &mut d).await?;

    let attachments = rows_json(
        query(
            ctx,
            "SELECT `name`, `file_name`, `file_url`, `file_type`, `file_size`, `is_private`, `attached_to_field`, \
             `folder` FROM `tabFile` WHERE `attached_to_name` = ? AND `attached_to_doctype` = ? ORDER BY `creation` DESC",
            &[dn.clone(), dt.clone()],
        )
        .await?,
    );
    let versions = if meta.truthy("track_changes") {
        rows_json(
            query(
                ctx,
                "SELECT `name`, `owner`, `creation`, `data` FROM `tabVersion` WHERE `ref_doctype` = ? AND `docname` = ? \
                 ORDER BY `creation` DESC LIMIT 10",
                &[dt.clone(), dn.clone()],
            )
            .await?,
        )
    } else {
        Vec::new()
    };
    let assignments = rows_json(
        query(
            ctx,
            "SELECT `name`, `allocated_to` AS `owner`, `description`, `status` FROM `tabToDo` \
             WHERE `reference_type` = ? AND `reference_name` = ? AND IFNULL(`status`, '') NOT IN ('Cancelled', 'Closed') \
             AND IFNULL(`allocated_to`, '') != '' ORDER BY `creation` DESC",
            &[dt.clone(), dn.clone()],
        )
        .await?,
    );
    // `get_doc_permissions(doc)` (hook `has_permission` lewat `karat-perm`: port frappe atau D-4 S-PERM-01) dan
    // `share._get_users(doc)` (kosong bila session user tidak boleh membaca dokumen).
    let permissions = karat_perm::get_doc_permissions(ctx, doc, None, None)
        .await?
        .to_json();
    let shared = rows_json(karat_perm::share::get_users(ctx, doc).await?);
    let views = if meta.truthy("track_views") {
        rows_json(
            query(
                ctx,
                "SELECT `name`, `creation`, `owner` FROM `tabView Log` WHERE `reference_doctype` = ? \
                 AND `reference_name` = ? ORDER BY `creation` DESC",
                &[dt.clone(), dn.clone()],
            )
            .await?,
        )
    } else {
        Vec::new()
    };
    additional_timeline_content_d4(ctx, &doctype).await?;
    let milestones = rows_json(
        query(
            ctx,
            "SELECT `name`, `creation`, `owner`, `track_field`, `value` FROM `tabMilestone` \
             WHERE `reference_type` = ? AND `reference_name` = ? ORDER BY `creation` DESC",
            &[dt.clone(), dn.clone()],
        )
        .await?,
    );
    let followed = query(
        ctx,
        "SELECT `name` FROM `tabDocument Follow` WHERE `ref_doctype` = ? AND `ref_docname` = ? AND `user` = ? LIMIT 1",
        &[dt.clone(), dn.clone(), Value::from(ctx.user.as_str())],
    )
    .await?
    .into_iter()
    .next()
    .and_then(|r| r.get("name").map(Value::to_json))
    .unwrap_or(Json::Null);
    let has_tags = !query(
        ctx,
        "SELECT `name` FROM `tabTag Link` WHERE `document_type` = ? LIMIT 1",
        std::slice::from_ref(&dt),
    )
    .await?
    .is_empty();
    let tags = if has_tags {
        query(
            ctx,
            "SELECT `tag` FROM `tabTag Link` WHERE `document_type` = ? AND `document_name` = ? ORDER BY `creation` DESC",
            &[dt.clone(), dn.clone()],
        )
        .await?
        .iter()
        .map(|r| r.get("tag").map(pyval::cstr).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(",")
    } else {
        String::new()
    };
    let document_email = document_email(ctx, &doctype, &name).await?;

    d.insert("doctype".into(), Json::String(doctype));
    d.insert(
        "name".into(),
        doc.get("name").map_or(Json::Null, Value::to_json),
    );
    d.insert("attachments".into(), Json::Array(attachments));
    d.insert("communications".into(), Json::Array(communications));
    d.insert("automated_messages".into(), Json::Array(automated_messages));
    d.insert("versions".into(), Json::Array(versions));
    d.insert("assignments".into(), Json::Array(assignments));
    d.insert("permissions".into(), permissions);
    d.insert("shared".into(), Json::Array(shared));
    d.insert("views".into(), Json::Array(views));
    d.insert(
        "additional_timeline_content".into(),
        Json::Array(Vec::new()),
    );
    d.insert("milestones".into(), Json::Array(milestones));
    d.insert("is_document_followed".into(), followed);
    d.insert("tags".into(), Json::String(tags));
    d.insert("document_email".into(), document_email);

    // update_user_info: owner, modified_by, lalu pemilik baris setiap list (`set`; urutan hasil dari query User).
    let mut users: Vec<String> = Vec::new();
    for field in ["owner", "modified_by"] {
        if let Some(v) = doc.get(field).filter(|v| pyval::truthy(v)) {
            let u = pyval::cstr(v);
            if !users.contains(&u) {
                users.push(u);
            }
        }
    }
    for (list, key) in [
        ("shared", "user"),
        ("assignments", "owner"),
        ("views", "owner"),
        ("workflow_logs", "owner"),
        ("like_logs", "owner"),
        ("info_logs", "owner"),
        ("attachment_logs", "owner"),
        ("assignment_logs", "owner"),
        ("comments", "owner"),
        ("versions", "owner"),
    ] {
        if let Some(Json::Array(rows)) = d.get(list) {
            collect(rows, key, &mut users);
        }
    }
    let info = user_info(ctx, &users).await?;
    d.insert("user_info".into(), Json::Object(info));
    Ok(Json::Object(d))
}

/// Kunci `docinfo` per tipe Comment di `load.py:add_comments` (141-175), dalam urutan inisialisasi upstream.
const LOG_KEYS: [&str; 7] = [
    "comments",
    "share_logs",
    "assignment_logs",
    "attachment_logs",
    "info_logs",
    "like_logs",
    "workflow_logs",
];

/// Kolom `fields` yang diminta `add_comments` dari `get_document_comments`.
const COMMENT_FIELDS: &str = "`name`, `creation`, `content`, `owner`, `comment_type`, `published`";

/// Kunci log `add_comments` untuk satu `comment_type` (`match c.comment_type`); None = tidak masuk docinfo
/// (Created, Submitted, Cancelled, Updated, Deleted, Bot, Relinked, atau tipe lain).
pub fn log_key(comment_type: &str) -> Option<&'static str> {
    Some(match comment_type {
        "Comment" => "comments",
        "Shared" | "Unshared" => "share_logs",
        "Assignment Completed" | "Assigned" => "assignment_logs",
        "Attachment" | "Attachment Removed" => "attachment_logs",
        "Info" | "Edit" | "Label" => "info_logs",
        "Like" => "like_logs",
        "Workflow" => "workflow_logs",
        _ => return None,
    })
}

/// `core/doctype/comment/comment.py:get_document_comments(reference_doctype, reference_name, fields)` (181-219) untuk
/// session user, dengan kolom `add_comments`:
///
/// 1. `comment_types = frappe.get_all("Comment", filters, pluck="comment_type", distinct=True)`;
/// 2. setiap tipe diperiksa `permissions.py:has_controller_permissions(probe, "read")` dengan probe
///    `{doctype: Comment, name: None, reference_doctype, reference_name, comment_type}` (hook Comment
///    `karat_perm::hooks::comment`, lalu hook `*`); tanpa tipe yang lolos -> `[]`;
/// 3. `frappe.get_all("Comment", fields, filters + comment_type IN allowed)` urut default Comment
///    (`creation DESC`, sort_field DocType Comment).
pub async fn get_document_comments(
    ctx: &mut Ctx,
    reference_doctype: &str,
    reference_name: &str,
) -> FrappeResult<Vec<karat_db::Row>> {
    let dt = Value::from(reference_doctype);
    let dn = Value::from(reference_name);
    let types: Vec<Option<String>> = query(
        ctx,
        "SELECT DISTINCT `comment_type` FROM `tabComment` WHERE `reference_doctype` = ? AND `reference_name` = ?",
        &[dt.clone(), dn.clone()],
    )
    .await?
    .iter()
    .map(|r| match r.get("comment_type") {
        None | Some(Value::Null) => None,
        Some(v) => Some(pyval::cstr(v)),
    })
    .collect();
    let user = ctx.user.clone();
    let mut allowed: Vec<Option<String>> = Vec::new();
    for comment_type in types {
        let mut probe = Document::new("Comment");
        probe.set("name", Value::Null);
        probe.set("reference_doctype", dt.clone());
        probe.set("reference_name", dn.clone());
        probe.set(
            "comment_type",
            comment_type.clone().map_or(Value::Null, Value::from),
        );
        if karat_perm::check::has_controller_permissions(ctx, &probe, Some("read"), &user).await? {
            allowed.push(comment_type);
        }
    }
    // `comment_type IN (..., None)` tidak pernah cocok dengan NULL: hanya tipe teks yang ikut disaring.
    let named: Vec<Value> = allowed.into_iter().flatten().map(Value::from).collect();
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; named.len()].join(", ");
    let sql = format!(
        "SELECT {COMMENT_FIELDS} FROM `tabComment` WHERE `reference_doctype` = ? AND `reference_name` = ? \
         AND `comment_type` IN ({placeholders}) ORDER BY `creation` DESC"
    );
    let mut params = vec![dt, dn];
    params.extend(named);
    query(ctx, &sql, &params).await
}

/// `load.py:add_comments(doc, docinfo)` (141-175): tujuh list log diisi ulang dari [`get_document_comments`] menurut
/// [`log_key`]. Tipe `Comment`: `c.content = frappe.utils.markdown(c.content)` ([`karat_core::markdown::markdown`]).
pub async fn add_comments(
    ctx: &mut Ctx,
    doc: &Document,
    docinfo: &mut Map<String, Json>,
) -> FrappeResult<()> {
    for key in LOG_KEYS {
        docinfo.insert(key.into(), Json::Array(Vec::new()));
    }
    let name = pyval::cstr(doc.get("name").unwrap_or(&Value::Null));
    let comments = get_document_comments(ctx, &doc.doctype, &name).await?;
    for c in comments {
        let comment_type = c.get("comment_type").map(pyval::cstr).unwrap_or_default();
        let Some(key) = log_key(&comment_type) else {
            continue;
        };
        let mut row = row_json(c);
        if key == "comments"
            && let Json::Object(m) = &mut row
        {
            let content = match m.get("content") {
                Some(Json::String(s)) => Some(s.clone()),
                _ => None,
            };
            let html = karat_core::markdown::markdown(content.as_deref())?;
            m.insert("content".into(), Json::String(html));
        }
        if let Some(Json::Array(list)) = docinfo.get_mut(key) {
            list.push(row);
        }
    }
    Ok(())
}

/// Hook `additional_timeline_content` untuk `doctype` atau `*` (STUB S-DOC-10).
async fn additional_timeline_content_d4(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(h) = hooks.dict("additional_timeline_content")
        && [doctype, "*"]
            .iter()
            .any(|k| h.get(*k).is_some_and(karat_core::pystr::truthy))
    {
        // STUB S-DOC-10: hook additional_timeline_content.
        return Err(FrappeError::not_implemented(
            "hook additional_timeline_content",
        ));
    }
    Ok(())
}

/// Prapemeriksaan D-4 [`get_docinfo`] yang bergantung pada data dokumen atau hook, tanpa efek samping (K-M5-63 b,
/// aturan ADR 0003 K-M5-52): markdown isi Comment tipe `Comment` (S-DESK-09, [`add_comments`]) dan hook
/// `additional_timeline_content` (S-DOC-10). Dipanggil `getdoc` sebelum `run_onload` yang meng-commit di tengah
/// request (`ErrorLog.onload` `seen=1`), supaya 501 tidak menyusul tulisan yang sudah ter-commit.
pub async fn get_docinfo_d4_precheck(ctx: &mut Ctx, doc: &Document) -> FrappeResult<()> {
    let name = pyval::cstr(doc.get("name").unwrap_or(&Value::Null));
    for c in get_document_comments(ctx, &doc.doctype, &name).await? {
        let comment_type = c.get("comment_type").map(pyval::cstr).unwrap_or_default();
        if log_key(&comment_type) != Some("comments") {
            continue;
        }
        // Sama dengan [`add_comments`]: hanya isi teks yang diteruskan, selain itu `None`.
        let content = match c.get("content").map(Value::to_json) {
            Some(Json::String(s)) => Some(s),
            _ => None,
        };
        karat_core::markdown::markdown(content.as_deref())?;
    }
    additional_timeline_content_d4(ctx, &doc.doctype).await
}

/// `frappe.desk.form.load.get_docinfo`.
const GET_DOCINFO: &str = "frappe.desk.form.load.get_docinfo";

/// Parameter bertipe `get_docinfo` kecuali `doc` (`doctype: str | None`, `name: str | int | None`), divalidasi
/// [`MethodSpec::call_bind`] sesudah `doc` supaya urutan pesan `transform_parameter_types` sama.
const TYPED_PARAMS: [Param; 3] = [
    Param::optional("doc", ParamType::Any),
    Param::optional("doctype", ParamType::Str),
    Param::optional("name", ParamType::StrOrInt),
];

/// `doc: Document | dict | str | None`: dari JSON hanya string, objek, dan null yang lolos pydantic (Document tidak
/// pernah datang dari klien). Selain itu `FrappeTypeError` dengan nama tipe nilai (`typing_validations.py:
/// raise_type_error`).
fn check_doc_type(v: &Json) -> FrappeResult<()> {
    let got = match v {
        Json::Null | Json::String(_) | Json::Object(_) => return Ok(()),
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::Array(_) => "list",
    };
    Err(FrappeError::new(
        ExcType::FrappeTypeError,
        format!(
            "Argument 'doc' in '{GET_DOCINFO}' should be of type 'frappe.model.document.Document | dict | str | None' \
             but got '{got}' instead."
        ),
    ))
}

/// `@frappe.whitelist() def get_docinfo(doc=None, doctype=None, name=None)` (`load.py` 93-138).
fn get_docinfo_method<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let raw = args.into_map();
        // `transform_parameter_types`: dilewati bila tidak ada argumen; urutan signature doc, doctype, name.
        if !raw.is_empty()
            && let Some(doc) = raw.get("doc")
        {
            check_doc_type(doc)?;
        }
        let args = MethodSpec::new(GET_DOCINFO, get_docinfo_method)
            .params(&TYPED_PARAMS)
            .call_bind(Vec::new(), &raw)?;
        match args.get("doc") {
            // `doc.doctype` pada str/dict yang truthy: AttributeError (500).
            Some(Json::String(s)) if !s.is_empty() => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'str' object has no attribute 'doctype'",
                ));
            }
            Some(Json::Object(m)) if !m.is_empty() => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'dict' object has no attribute 'doctype'",
                ));
            }
            _ => {}
        }
        // `frappe.get_lazy_doc(doctype, name, check_permission=True)`: doctype None -> `get_meta(None)`
        // ("DocType None not found", 403 untuk user tanpa hak baca DocType).
        let doctype = match args.get("doctype") {
            Some(Json::String(s)) => s.clone(),
            _ => "None".to_owned(),
        };
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let doc = crate::rest::get_lazy_doc(ctx, &doctype, &name).await?;
        karat_perm::check_permission(ctx, &doc, "read").await?;
        let meta = karat_meta::get_meta(ctx, &doc.doctype)
            .await
            .map_err(FrappeError::from)?;
        let info = get_docinfo(ctx, &doc, &meta).await?;
        ctx.set_response("docinfo", info);
        Ok(None)
    })
}

/// Daftarkan `frappe.desk.form.load.get_docinfo` (semua parameter divalidasi di handler, lihat [`TYPED_PARAMS`]).
/// `frappe.desk.form.load.get_communications`.
const GET_COMMUNICATIONS: &str = "frappe.desk.form.load.get_communications";

/// `@frappe.whitelist() def get_communications(doctype: str, name: str | int, start: str | int = 0, limit: str | int =
/// 20)` (`load.py` 236-241): `frappe.get_lazy_doc(doctype, name).check_permission()` (read), lalu
/// `_get_communications(doctype, name, cint(start), cint(limit))`.
fn get_communications_method<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let doc = crate::rest::get_lazy_doc(ctx, &doctype, &name).await?;
        karat_perm::check_permission(ctx, &doc, "read").await?;
        let start = args.get("start").map_or(0, karat_core::pystr::cint);
        let limit = args.get("limit").map_or(20, karat_core::pystr::cint);
        // `str(name)` di `get_communication_data`.
        let name_s = match &name {
            Json::String(s) => s.clone(),
            other => other.to_string(),
        };
        let rows = get_communications_rows(ctx, &doctype, &name_s, start, limit).await?;
        Ok(Some(Json::Array(rows)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(GET_DOCINFO, get_docinfo_method).params(&[
        Param::optional("doc", ParamType::Any),
        Param::optional("doctype", ParamType::Any),
        Param::optional("name", ParamType::Any),
    ]));
    reg.method(
        MethodSpec::new(GET_COMMUNICATIONS, get_communications_method).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", ParamType::StrOrInt),
            Param::optional("start", ParamType::StrOrInt),
            Param::optional("limit", ParamType::StrOrInt),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kunci_log_per_tipe_comment() {
        assert_eq!(log_key("Comment"), Some("comments"));
        assert_eq!(log_key("Shared"), Some("share_logs"));
        assert_eq!(log_key("Unshared"), Some("share_logs"));
        assert_eq!(log_key("Assigned"), Some("assignment_logs"));
        assert_eq!(log_key("Assignment Completed"), Some("assignment_logs"));
        assert_eq!(log_key("Attachment"), Some("attachment_logs"));
        assert_eq!(log_key("Attachment Removed"), Some("attachment_logs"));
        for t in ["Info", "Edit", "Label"] {
            assert_eq!(log_key(t), Some("info_logs"));
        }
        assert_eq!(log_key("Like"), Some("like_logs"));
        assert_eq!(log_key("Workflow"), Some("workflow_logs"));
        for t in [
            "Created",
            "Submitted",
            "Cancelled",
            "Updated",
            "Deleted",
            "Bot",
            "Relinked",
            "",
        ] {
            assert_eq!(log_key(t), None, "{t}");
        }
    }

    /// `doc` hanya str/dict/None; pesan memakai nama tipe Python nilai JSON.
    #[test]
    fn validasi_tipe_doc() {
        for v in [
            json!(null),
            json!(""),
            json!("x"),
            json!({}),
            json!({"a": 1}),
        ] {
            assert!(check_doc_type(&v).is_ok(), "{v}");
        }
        for (v, t) in [
            (json!(1), "int"),
            (json!(1.5), "float"),
            (json!(false), "bool"),
            (json!([1]), "list"),
        ] {
            let e = check_doc_type(&v).unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError);
            assert_eq!(
                e.message,
                format!(
                    "Argument 'doc' in 'frappe.desk.form.load.get_docinfo' should be of type \
                     'frappe.model.document.Document | dict | str | None' but got '{t}' instead."
                )
            );
        }
    }

    /// `doctype`/`name` divalidasi sesudah `doc` lewat [`MethodSpec::call_bind`] (pesan tipe pydantic).
    #[test]
    fn validasi_tipe_doctype_dan_name() {
        let spec = MethodSpec::new(GET_DOCINFO, get_docinfo_method).params(&TYPED_PARAMS);
        let bind = |v: Json| {
            let Json::Object(m) = v else { unreachable!() };
            spec.call_bind(Vec::new(), &m)
        };
        let e = bind(json!({"doctype": 5, "name": "x"})).unwrap_err();
        assert_eq!(
            e.message,
            "Argument 'doctype' in 'frappe.desk.form.load.get_docinfo' should be of type 'str | None' but got \
             'int' instead."
        );
        let e = bind(json!({"doctype": "KT Simple", "name": 1.5})).unwrap_err();
        assert_eq!(
            e.message,
            "Argument 'name' in 'frappe.desk.form.load.get_docinfo' should be of type 'str | int | None' but got \
             'float' instead."
        );
        let ok = bind(json!({"doctype": "KT Simple", "name": 5, "doc": {"x": 1}})).unwrap();
        assert_eq!(ok.get("name"), Some(&json!(5)));
        assert_eq!(ok.get("doc"), Some(&json!({"x": 1})));
    }

    /// Ctx DB pribadi (`KARAT_TEST_SITES`) sebagai Administrator.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    /// `load.py:add_comments` (141-175) atas Comment sintetis di transaksi yang di-rollback: setiap tipe masuk list
    /// lognya dengan urutan `creation desc` dan kolom `name, creation, content, owner, comment_type, published`;
    /// tipe di luar `match` (Created, Bot) dan `comment_type` NULL tidak masuk; tipe `Comment` lewat markdown.
    #[tokio::test]
    async fn add_comments_per_tipe_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let types = [
            Some("Info"),
            Some("Edit"),
            Some("Label"),
            Some("Like"),
            Some("Workflow"),
            Some("Unshared"),
            Some("Assignment Completed"),
            Some("Attachment Removed"),
            Some("Info"),
            Some("Created"),
            Some("Bot"),
            None,
        ];
        for (i, t) in types.iter().enumerate() {
            karat_db::sql(
                &mut ctx.db,
                "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `comment_type`, \
                 `reference_doctype`, `reference_name`, `content`, `published`) \
                 VALUES (?, ?, ?, 'Administrator', ?, 'KT Simple', 'kt-simple-seed-1', ?, 0)",
                &[
                    Value::from(format!("s13-ac-{i:02}")),
                    Value::from(format!("2031-01-01 00:00:{i:02}.000000")),
                    Value::from(format!("2031-01-01 00:00:{i:02}.000000")),
                    t.map_or(Value::Null, Value::from),
                    Value::from(format!("isi {i}")),
                ],
            )
            .await
            .unwrap();
        }
        let mut doc = Document::new("KT Simple");
        doc.set("name", "kt-simple-seed-1");
        let mut d = Map::new();
        add_comments(&mut ctx, &doc, &mut d).await.unwrap();
        let names = |key: &str| -> Vec<String> {
            d[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["name"].as_str().unwrap().to_owned())
                .filter(|n| n.starts_with("s13-ac-"))
                .collect()
        };
        assert_eq!(
            d.keys().collect::<Vec<_>>(),
            LOG_KEYS.iter().collect::<Vec<_>>()
        );
        assert_eq!(names("comments"), Vec::<String>::new());
        assert_eq!(
            names("info_logs"),
            ["s13-ac-08", "s13-ac-02", "s13-ac-01", "s13-ac-00"]
        );
        assert_eq!(names("like_logs"), ["s13-ac-03"]);
        assert_eq!(names("workflow_logs"), ["s13-ac-04"]);
        assert_eq!(names("share_logs"), ["s13-ac-05"]);
        assert_eq!(names("assignment_logs"), ["s13-ac-06"]);
        assert_eq!(names("attachment_logs"), ["s13-ac-07"]);
        let row = d["info_logs"][0].as_object().unwrap();
        assert_eq!(
            row.keys().collect::<Vec<_>>(),
            [
                "name",
                "creation",
                "content",
                "owner",
                "comment_type",
                "published"
            ]
        );
        assert_eq!(row["content"], json!("isi 8"));
        // Comment tipe `Comment` lewat `frappe.utils.markdown` (M5 S19); isi NULL -> `md_to_html("")`, sintaks di
        // luar subset D-4 S-DESK-09.
        karat_db::sql(
            &mut ctx.db,
            "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `comment_type`, `reference_doctype`, \
             `reference_name`, `content`) VALUES ('s13-ac-md', NOW(6), NOW(6), 'Comment', 'KT Simple', \
             'kt-simple-seed-1', 'Paragraf *miring*'), ('s13-ac-md0', NOW(6), NOW(6), 'Comment', 'KT Simple', \
             'kt-simple-seed-1', NULL)",
            &[],
        )
        .await
        .unwrap();
        let mut d = Map::new();
        add_comments(&mut ctx, &doc, &mut d).await.unwrap();
        let by_name = |n: &str| {
            d["comments"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == json!(n))
                .map(|r| r["content"].clone())
        };
        assert_eq!(
            by_name("s13-ac-md"),
            Some(json!("<p>Paragraf <em>miring</em></p>\n"))
        );
        assert_eq!(
            by_name("s13-ac-md0"),
            Some(json!(karat_core::markdown::markdown(None).unwrap()))
        );
        karat_db::sql(
            &mut ctx.db,
            "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `comment_type`, `reference_doctype`, \
             `reference_name`, `content`) VALUES ('s13-ac-tbl', NOW(6), NOW(6), 'Comment', 'KT Simple', \
             'kt-simple-seed-1', 'a | b\n--- | ---\n1 | 2')",
            &[],
        )
        .await
        .unwrap();
        let e = add_comments(&mut ctx, &doc, &mut Map::new())
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::NotImplementedError);
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
