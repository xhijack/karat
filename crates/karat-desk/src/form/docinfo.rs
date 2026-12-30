//! `frappe/desk/form/load.py:get_docinfo` (FR-DESK-3): the 23 `docinfo` keys in upstream order, computed from real
//! queries (document.md §2.4, §4.1). `permissions` and `shared` come from `karat-perm` (FR-PERM, M2 S9). Comments are
//! divided by `add_comments` (141-175) through `core/doctype/comment/comment.py:get_document_comments` (181-219) with
//! the `has_permission` hook of Comment (`karat_perm::hooks::comment`, M4 S13). Since M5 S19, Comments of type
//! `Comment` go through `frappe.utils.markdown` ([`karat_core::markdown::markdown`]; syntax outside the subset is D-4
//! S-DESK-09), and Communications with their attachments (`_get_communications`, also the method `get_communications`)
//! are real. The `additional_timeline_content` hook of other apps stays D-4 only if it is registered (STUB S-DOC-10).
//!
//! The whitelisted method `frappe.desk.form.load.get_docinfo` ([`register`]) loads the document through
//! `frappe.get_lazy_doc(doctype, name, check_permission=True)` (`model/document.py:get_lazy_doc` 380-391), then puts
//! the result in `frappe.response["docinfo"]` (response `{"docinfo": ...}` without `message`).

use karat_core::{BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::pyval;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::time::{Duration, Instant};

fn row_json(row: karat_db::Row) -> Json {
    Json::Object(row.into_iter().map(|(k, v)| (k, v.to_json())).collect())
}

fn rows_json(rows: Vec<karat_db::Row>) -> Vec<Json> {
    rows.into_iter().map(row_json).collect()
}

/// Static `frappe.get_all(dt, fields, filters)`: fixed SQL with bind parameters (D-6), with the same order and columns
/// as the oracle's query (document.md §4.1).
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

/// `_get_communications(doctype, name, start, limit)` (`load.py` 287-300): every `Communication`/`Automated
/// Message` row gets `attachments = json.dumps(frappe.get_all("File", fields=["file_url", "is_private"], filters=
/// {"attached_to_doctype": "Communication", "attached_to_name": c.name}))` (default order of File `creation desc`).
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

/// `get_document_email(doctype, name)`: `<local>+<quote(doctype)>=<quote(name)>@<domain>`.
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

/// `frappe.utils.add_user_info(users, user_info)`: `get_all("User", {"name": ("in", users)}, [...])` ordered by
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

/// Collect the values of `key` from JSON rows (`d.owner for d in docinfo.versions`).
fn collect(rows: &[Json], key: &str, users: &mut Vec<String>) {
    for r in rows {
        if let Some(Json::String(s)) = r.get(key)
            && !users.contains(s)
        {
            users.push(s.clone());
        }
    }
}

/// `get_docinfo(doc)` -> the value of `frappe.response["docinfo"]`. `ready`: the result of [`get_docinfo_d4_precheck`]
/// in this request, or empty.
pub async fn get_docinfo(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    ready: CommentHtml,
) -> FrappeResult<Json> {
    let doctype = doc.doctype.clone();
    let name = pyval::cstr(doc.get("name").unwrap_or(&Value::Null));
    let dt = Value::from(doctype.as_str());
    let dn = Value::from(name.as_str());

    let all_communications = get_communications_rows(ctx, &doctype, &name, 0, 21).await?;
    let is_auto =
        |m: &Json| m.get("communication_type").and_then(Json::as_str) == Some("Automated Message");
    let (automated_messages, communications): (Vec<Json>, Vec<Json>) =
        all_communications.into_iter().partition(is_auto);

    // `docinfo = frappe._dict(user_info={})`, then `add_comments(doc, docinfo)` (seven log keys), then `update`.
    let mut d = Map::new();
    d.insert("user_info".into(), Json::Object(Map::new()));
    add_comments(ctx, doc, &mut d, ready).await?;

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
    // `get_doc_permissions(doc)` (`has_permission` hooks through `karat-perm`: a frappe port or D-4 S-PERM-01) and
    // `share._get_users(doc)` (empty if the session user may not read the document).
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

    // update_user_info: owner, modified_by, then the row owners of every list (`set`; the result order comes from the
    // User query).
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

/// The `docinfo` key per Comment type in `load.py:add_comments` (141-175), in upstream's initialisation order.
const LOG_KEYS: [&str; 7] = [
    "comments",
    "share_logs",
    "assignment_logs",
    "attachment_logs",
    "info_logs",
    "like_logs",
    "workflow_logs",
];

/// The `fields` columns that `add_comments` requests from `get_document_comments`.
const COMMENT_FIELDS: &str = "`name`, `creation`, `content`, `owner`, `comment_type`, `published`";

/// The `add_comments` log key for one `comment_type` (`match c.comment_type`); None = not part of docinfo
/// (Created, Submitted, Cancelled, Updated, Deleted, Bot, Relinked, or another type).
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

/// `core/doctype/comment/comment.py:get_document_comments(reference_doctype, reference_name, fields)` (181-219) for the
/// session user, with the `add_comments` columns:
///
/// 1. `comment_types = frappe.get_all("Comment", filters, pluck="comment_type", distinct=True)`;
/// 2. every type is checked with `permissions.py:has_controller_permissions(probe, "read")` and the probe
///    `{doctype: Comment, name: None, reference_doctype, reference_name, comment_type}` (the Comment hook
///    `karat_perm::hooks::comment`, then the `*` hooks); no type that passes -> `[]`;
/// 3. `frappe.get_all("Comment", fields, filters + comment_type IN allowed)` in the default order of Comment
///    (`creation DESC`, sort_field of DocType Comment).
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
    // `comment_type IN (..., None)` never matches NULL: only text types take part in the filter.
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

/// Content of the Comments of type `Comment` and its HTML, per Comment name. Built by [`get_docinfo_d4_precheck`] and
/// reused by [`get_docinfo`] in the same request as long as the content has not changed: the conversion can be heavy,
/// and a second decision can differ because the HTML cost budget is summed per request (DEV-82).
#[derive(Default)]
pub struct CommentHtml(HashMap<String, (Option<String>, String)>);

/// `c.content = frappe.utils.markdown(c.content)` ([`karat_core::markdown::markdown`]) for Comments of type `Comment`
/// in `comments`; content that is not text becomes `None`. One document can have thousands of Comments, so this worker
/// is handed to another request every time it has been used for `TURN`.
async fn comments_html(
    comments: &[karat_db::Row],
    mut ready: CommentHtml,
) -> FrappeResult<CommentHtml> {
    const TURN: Duration = Duration::from_millis(10);
    let mut started = Instant::now();
    let mut html = HashMap::new();
    for c in comments {
        let get = |key: &str| c.get(key).map(pyval::cstr).unwrap_or_default();
        if log_key(&get("comment_type")) != Some("comments") {
            continue;
        }
        let content = match c.get("content").map(Value::to_json) {
            Some(Json::String(s)) => Some(s),
            _ => None,
        };
        let name = get("name");
        let converted = match ready.0.remove(&name) {
            Some((before, html)) if before == content => html,
            _ => karat_core::markdown::markdown(content.as_deref())?,
        };
        html.insert(name, (content, converted));
        if started.elapsed() >= TURN {
            karat_core::markdown::give_way().await;
            started = Instant::now();
        }
    }
    Ok(CommentHtml(html))
}

/// `load.py:add_comments(doc, docinfo)` (141-175): the seven log lists are filled again from [`get_document_comments`]
/// by [`log_key`]. Content of type `Comment` goes through [`comments_html`].
pub async fn add_comments(
    ctx: &mut Ctx,
    doc: &Document,
    docinfo: &mut Map<String, Json>,
    ready: CommentHtml,
) -> FrappeResult<()> {
    for key in LOG_KEYS {
        docinfo.insert(key.into(), Json::Array(Vec::new()));
    }
    let name = pyval::cstr(doc.get("name").unwrap_or(&Value::Null));
    let comments = get_document_comments(ctx, &doc.doctype, &name).await?;
    let mut html = comments_html(&comments, ready).await?;
    for mut c in comments {
        let get = |key: &str| c.get(key).map(pyval::cstr).unwrap_or_default();
        let (comment_type, name) = (get("comment_type"), get("name"));
        let Some(key) = log_key(&comment_type) else {
            continue;
        };
        if let Some((_, html)) = html.0.remove(&name) {
            c.insert("content".into(), Value::Str(html));
        }
        if let Some(Json::Array(list)) = docinfo.get_mut(key) {
            list.push(row_json(c));
        }
    }
    Ok(())
}

/// `additional_timeline_content` hook for `doctype` or `*` (STUB S-DOC-10).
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

/// D-4 precheck of [`get_docinfo`] that depends on document data or hooks, without side effects (K-M5-63 b, the rule of
/// ADR 0003 K-M5-52): markdown content of Comments of type `Comment` (S-DESK-09, [`add_comments`]) and the hook
/// `additional_timeline_content` (S-DOC-10). Called by `getdoc` before a `run_onload` that commits in the middle of the
/// request (`ErrorLog.onload` `seen=1`), so that this error does not come after a write that is already committed. The
/// result is for [`get_docinfo`] after the commit.
pub async fn get_docinfo_d4_precheck(ctx: &mut Ctx, doc: &Document) -> FrappeResult<CommentHtml> {
    let name = pyval::cstr(doc.get("name").unwrap_or(&Value::Null));
    let comments = get_document_comments(ctx, &doc.doctype, &name).await?;
    let html = comments_html(&comments, CommentHtml::default()).await?;
    additional_timeline_content_d4(ctx, &doc.doctype).await?;
    Ok(html)
}

/// `frappe.desk.form.load.get_docinfo`.
const GET_DOCINFO: &str = "frappe.desk.form.load.get_docinfo";

/// Typed parameters of `get_docinfo` except `doc` (`doctype: str | None`, `name: str | int | None`), validated by
/// [`MethodSpec::call_bind`] after `doc`, so that the message order of `transform_parameter_types` is the same.
const TYPED_PARAMS: [Param; 3] = [
    Param::optional("doc", ParamType::Any),
    Param::optional("doctype", ParamType::Str),
    Param::optional("name", ParamType::StrOrInt),
];

/// `doc: Document | dict | str | None`: from JSON only strings, objects, and null pass pydantic (a Document never
/// comes from a client). Anything else is a `FrappeTypeError` with the type name of the value (`typing_validations.py:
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
        // `transform_parameter_types`: skipped if there are no arguments; signature order doc, doctype, name.
        if !raw.is_empty()
            && let Some(doc) = raw.get("doc")
        {
            check_doc_type(doc)?;
        }
        let args = MethodSpec::new(GET_DOCINFO, get_docinfo_method)
            .params(&TYPED_PARAMS)
            .call_bind(Vec::new(), &raw)?;
        match args.get("doc") {
            // `doc.doctype` on a truthy str/dict: AttributeError (500).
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
        // ("DocType None not found", 403 for a user without the right to read DocType).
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
        let info = get_docinfo(ctx, &doc, &meta, CommentHtml::default()).await?;
        ctx.set_response("docinfo", info);
        Ok(None)
    })
}

/// Register `frappe.desk.form.load.get_docinfo` (all parameters are validated in the handler, see [`TYPED_PARAMS`]) and
/// `frappe.desk.form.load.get_communications`.
const GET_COMMUNICATIONS: &str = "frappe.desk.form.load.get_communications";

/// `@frappe.whitelist() def get_communications(doctype: str, name: str | int, start: str | int = 0, limit: str | int =
/// 20)` (`load.py` 236-241): `frappe.get_lazy_doc(doctype, name).check_permission()` (read), then
/// `_get_communications(doctype, name, cint(start), cint(limit))`.
fn get_communications_method<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let doc = crate::rest::get_lazy_doc(ctx, &doctype, &name).await?;
        karat_perm::check_permission(ctx, &doc, "read").await?;
        let start = args.get("start").map_or(0, karat_core::pystr::cint);
        let limit = args.get("limit").map_or(20, karat_core::pystr::cint);
        // `str(name)` in `get_communication_data`.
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
    fn log_key_per_comment_type() {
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

    /// `doc` is only str/dict/None; the message uses the Python type name of the JSON value.
    #[test]
    fn doc_type_validation() {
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

    /// `doctype`/`name` are validated after `doc` through [`MethodSpec::call_bind`] (pydantic type messages).
    #[test]
    fn doctype_and_name_type_validation() {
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

    fn comment(name: &str, comment_type: &str, content: Value) -> karat_db::Row {
        [
            ("name", Value::from(name)),
            ("comment_type", Value::from(comment_type)),
            ("content", content),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .into()
    }

    /// The precheck result is reused as long as the content is still the same; only the type `Comment` is converted.
    #[tokio::test]
    async fn comment_html_is_reused() {
        let rows = [
            comment("c1", "Comment", Value::from("*a*")),
            comment("c2", "Comment", Value::from("*b*")),
            comment("c3", "Info", Value::from("a | b\n--- | ---")),
            comment("c4", "Comment", Value::Null),
        ];
        let mut ready = comments_html(&rows, CommentHtml::default()).await.unwrap();
        let html =
            |ready: &CommentHtml, name: &str| ready.0.get(name).map(|(_, html)| html.clone());
        assert_eq!(html(&ready, "c1").unwrap(), "<p><em>a</em></p>\n");
        assert_eq!(html(&ready, "c3"), None);
        for (content, html) in ready.0.values_mut() {
            *html = "siap".into();
            *content = content.take().filter(|c| c != "*b*");
        }
        let again = comments_html(&rows, ready).await.unwrap();
        assert_eq!(html(&again, "c1").unwrap(), "siap");
        assert_eq!(html(&again, "c2").unwrap(), "<p><em>b</em></p>\n");
        assert_eq!(html(&again, "c4").unwrap(), "siap");
    }

    /// A document with many heavy Comments does not hold the worker until all of them are finished.
    #[tokio::test]
    async fn comment_conversion_yields_turns() {
        let rows: Vec<_> = (0..20)
            .map(|i| comment(&format!("c{i}"), "Comment", Value::from("[".repeat(1_500))))
            .collect();
        let other = tokio::spawn(async {});
        comments_html(&rows, CommentHtml::default()).await.unwrap();
        assert!(other.is_finished());
    }

    /// Private DB Ctx (`KARAT_TEST_SITES`) as Administrator.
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

    /// `load.py:add_comments` (141-175) on synthetic Comments in a transaction that is rolled back: every type goes
    /// into its log list in the order `creation desc` with the columns
    /// `name, creation, content, owner, comment_type, published`; types outside the `match` (Created, Bot) and a NULL
    /// `comment_type` do not; the type `Comment` goes through markdown.
    #[tokio::test]
    async fn add_comments_per_type_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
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
        add_comments(&mut ctx, &doc, &mut d, CommentHtml::default())
            .await
            .unwrap();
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
        // Comments of type `Comment` go through `frappe.utils.markdown` (M5 S19); NULL content -> `md_to_html("")`,
        // syntax outside the subset is D-4 S-DESK-09.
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
        add_comments(&mut ctx, &doc, &mut d, CommentHtml::default())
            .await
            .unwrap();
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
        let e = add_comments(&mut ctx, &doc, &mut Map::new(), CommentHtml::default())
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::NotImplementedError);
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
