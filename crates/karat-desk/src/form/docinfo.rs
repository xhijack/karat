//! `frappe/desk/form/load.py:get_docinfo` (FR-DESK-3): 23 key `docinfo` dalam urutan upstream, dihitung dari
//! query nyata (document.md §2.4, §4.1). Bagian yang butuh kode Python yang belum di-port (Comment dengan hook
//! permission dan `markdown()`, Communication beserta lampirannya, hook `additional_timeline_content`, hook
//! `has_permission`) dijawab D-4 hanya bila tabelnya berisi baris untuk dokumen itu (STUB S-DOC-10).

use karat_core::{Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use karat_doc::pyval;
use serde_json::{Map, Value as Json};

/// `permissions.py:std_rights`.
const STD_RIGHTS: [&str; 14] = [
    "select", "read", "write", "create", "delete", "submit", "cancel", "amend", "print", "email",
    "report", "import", "export", "share",
];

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

/// `get_communication_data(doctype, name, start=0, limit=21)`: CTE `tabCommunication` + `tabCommunication Link`.
async fn communications(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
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
            Value::Int(21),
            Value::from(doctype),
            Value::from(name),
            Value::Int(21),
            Value::Int(21),
            Value::Int(0),
        ],
    )
    .await
}

/// `permissions.py:get_doc_permissions(doc)` untuk Administrator: `allow_everything` (`std_rights` + hak kustom
/// `tabPermission Type`), `submit=0` bila tidak submittable, `import=0` bila `allow_import` mati.
async fn doc_permissions(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<Json> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(hp) = hooks.dict("has_permission")
        && (hp.contains_key(&meta.name) || hp.contains_key("*"))
    {
        // STUB S-DOC-10: has_controller_permissions (hook has_permission Python).
        return Err(FrappeError::not_implemented(format!(
            "has_permission controller {}",
            meta.name
        )));
    }
    if ctx.user != "Administrator" {
        // STUB S-DOC-02: get_role_permissions/has_user_permission untuk user lain (FR-PERM, M2).
        return Err(FrappeError::not_implemented(
            "docinfo.permissions untuk user selain Administrator",
        ));
    }
    let rows = query(
        ctx,
        "SELECT `perm_type`, `doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC",
        &[],
    )
    .await?;
    let mut perms = Map::new();
    for r in STD_RIGHTS {
        perms.insert(r.to_owned(), Json::from(1));
    }
    for r in rows {
        if r.get("doc_type").map(pyval::cstr).as_deref() == Some(meta.name.as_str()) {
            let p = r.get("perm_type").map(pyval::cstr).unwrap_or_default();
            perms.entry(p).or_insert(Json::from(1));
        }
    }
    if !meta.is_submittable() {
        perms.insert("submit".into(), Json::from(0));
    }
    if !meta.truthy("allow_import") {
        perms.insert("import".into(), Json::from(0));
    }
    Ok(Json::Object(perms))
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

    let all_communications = communications(ctx, &doctype, &name).await?;
    if !all_communications.is_empty() {
        // STUB S-DOC-10: komunikasi (lampiran per Communication, `json.dumps`) belum di-port.
        return Err(FrappeError::not_implemented(
            "docinfo.communications berisi baris",
        ));
    }

    // add_comments: `get_document_comments` -> tipe komentar ada -> hook has_permission Comment + markdown().
    let comment_types = query(
        ctx,
        "SELECT DISTINCT `comment_type` FROM `tabComment` WHERE `reference_doctype` = ? AND `reference_name` = ?",
        &[dt.clone(), dn.clone()],
    )
    .await?;
    if !comment_types.is_empty() {
        // STUB S-DOC-10: Comment (hook has_permission Comment, `markdown()`).
        return Err(FrappeError::not_implemented(
            "docinfo.comments berisi baris",
        ));
    }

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
    let permissions = doc_permissions(ctx, meta).await?;
    let shared = rows_json(
        query(
            ctx,
            "SELECT * FROM `tabDocShare` WHERE `share_doctype` = ? AND `share_name` = ? ORDER BY `creation` DESC",
            &[dt.clone(), dn.clone()],
        )
        .await?,
    );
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
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(h) = hooks.dict("additional_timeline_content")
        && [doctype.as_str(), "*"]
            .iter()
            .any(|k| h.get(*k).is_some_and(karat_core::pystr::truthy))
    {
        // STUB S-DOC-10: hook additional_timeline_content.
        return Err(FrappeError::not_implemented(
            "hook additional_timeline_content",
        ));
    }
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

    // update_user_info: owner, modified_by, lalu pemilik baris setiap list.
    let mut users: Vec<String> = Vec::new();
    for field in ["owner", "modified_by"] {
        if let Some(v) = doc.get(field).filter(|v| pyval::truthy(v)) {
            let u = pyval::cstr(v);
            if !users.contains(&u) {
                users.push(u);
            }
        }
    }
    collect(&shared, "user", &mut users);
    collect(&assignments, "owner", &mut users);
    collect(&views, "owner", &mut users);
    collect(&versions, "owner", &mut users);
    let info = user_info(ctx, &users).await?;

    let mut d = Map::new();
    d.insert("user_info".into(), Json::Object(info));
    for key in [
        "comments",
        "share_logs",
        "assignment_logs",
        "attachment_logs",
        "info_logs",
        "like_logs",
        "workflow_logs",
    ] {
        d.insert(key.into(), Json::Array(Vec::new()));
    }
    d.insert("doctype".into(), Json::String(doctype));
    d.insert(
        "name".into(),
        doc.get("name").map_or(Json::Null, Value::to_json),
    );
    d.insert("attachments".into(), Json::Array(attachments));
    d.insert("communications".into(), Json::Array(Vec::new()));
    d.insert("automated_messages".into(), Json::Array(Vec::new()));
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
    Ok(Json::Object(d))
}
