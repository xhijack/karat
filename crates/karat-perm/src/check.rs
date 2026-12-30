//! Permission decisions (FR-PERM-1/2/4/6/7, docs/m2/perm.md 2.4–2.5 and 2.8):
//! `permissions.py:has_permission` (with the decorator `print_has_permission_check_logs`), `has_child_permission`,
//! `get_doc_permissions`, `has_controller_permissions`.
//!
//! The rejection log (`frappe.flags.has_permission_check_logs`) follows the upstream semantics exactly, including what
//! is visible from outside:
//!
//! - a call with `print_logs=True` empties the log at the start and drops it at the end, so a nested call
//!   (select -> read, child -> parent) replaces the log of the outer caller (perm.md pitfall 17);
//! - a call with `print_logs=False` inside a logging call still adds log lines to the outer list (e.g. "does not
//!   have doctype access via role permission" before "does not have access to this document");
//! - the messages are only sent (`msgprint`, `title: Message`, without an indicator) when the result is False and the
//!   user checks themselves.

use crate::user_perm::has_user_permission;
use crate::{ADMINISTRATOR, bold, cache, hooks, rights, role, share, sql};
use indexmap::IndexMap;
use karat_core::meta::value_truthy;
use karat_core::{BoxFuture, Ctx, DocMeta, Document, FrappeResult, MsgPrint, Value};
use sea_query::{Asterisk, Expr, ExprTrait, Order, Query};
use serde_json::{Map, Value as Json};
use std::borrow::Cow;

/// The document being checked (upstream `doc`): none, a name (`str | int`, loaded by `frappe.get_lazy_doc`), or
/// a document that the caller has already loaded (with its children).
#[derive(Debug, Clone, Copy)]
pub enum Target<'a> {
    None,
    Name(&'a str),
    Doc(&'a Document),
}

impl<'a> Target<'a> {
    fn is_some(&self) -> bool {
        !matches!(self, Target::None)
    }

    /// Python truthiness of `doc` (`permissions.py:has_permission` `if not doc ...`/`if doc:`): the name `""` means
    /// no document (M2 review finding PERM-1). Int `0` is already mapped to `None` by the caller (the name here is
    /// text, and the text `"0"` is truthy).
    fn truthy(self) -> Self {
        match self {
            Target::Name("") => Target::None,
            other => other,
        }
    }
}

/// Arguments of `permissions.py:has_permission(doctype, ptype, doc, user, *, parent_doctype, print_logs,
/// ignore_share_permissions)`.
#[derive(Debug, Clone, Copy)]
pub struct HasPerm<'a> {
    pub doctype: &'a str,
    pub ptype: &'a str,
    pub target: Target<'a>,
    /// `user=` (None = session user; also determines "the user checks themselves" for the messages).
    pub user: Option<&'a str>,
    pub parent_doctype: Option<&'a str>,
    pub print_logs: bool,
    pub ignore_share: bool,
}

impl<'a> HasPerm<'a> {
    /// Upstream defaults: no document, session user, `print_logs=True`.
    pub fn new(doctype: &'a str, ptype: &'a str) -> Self {
        Self {
            doctype,
            ptype,
            target: Target::None,
            user: None,
            parent_doctype: None,
            print_logs: true,
            ignore_share: false,
        }
    }

    pub fn doc(mut self, doc: &'a Document) -> Self {
        self.target = Target::Doc(doc);
        self
    }

    pub fn name(mut self, name: &'a str) -> Self {
        self.target = Target::Name(name);
        self
    }

    pub fn user(mut self, user: &'a str) -> Self {
        self.user = Some(user);
        self
    }

    pub fn parent(mut self, parent_doctype: Option<&'a str>) -> Self {
        self.parent_doctype = parent_doctype;
        self
    }

    /// `print_logs=False`.
    pub fn quiet(mut self) -> Self {
        self.print_logs = false;
        self
    }
}

/// `permissions.py:has_permission` with the decorator `print_has_permission_check_logs`.
pub fn has_permission<'a>(ctx: &'a mut Ctx, req: HasPerm<'a>) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let self_check = req.user.is_none_or(|u| u.is_empty() || u == ctx.user);
        if req.print_logs {
            cache::set_logs(ctx, Some(Vec::new()));
        }
        // The `has_permission` hook may check the referenced document (File, Comment), whose chain belongs to the user.
        ctx.enter_nested()?;
        let result = has_permission_inner(ctx, req).await;
        ctx.leave_nested();
        // Exceptions pass through the decorator without touching the log (as in Python).
        let result = result?;
        if req.print_logs {
            let logs = cache::take_logs(ctx);
            if !result
                && self_check
                && let Some(logs) = logs.filter(|l| !l.is_empty())
            {
                ctx.msgprint(MsgPrint::new(logs.join("<br>")))?;
            }
            cache::set_logs(ctx, None);
        }
        Ok(result)
    })
}

async fn has_permission_inner(ctx: &mut Ctx, req: HasPerm<'_>) -> FrappeResult<bool> {
    let user = req
        .user
        .filter(|u| !u.is_empty())
        .map_or_else(|| ctx.user.clone(), str::to_owned);
    if user == ADMINISTRATOR {
        return Ok(true);
    }
    let ptype = req.ptype;
    if ptype == "share" && ctx.system_settings.truthy("disable_document_sharing") {
        return Ok(false);
    }
    if karat_meta::is_table(ctx, req.doctype).await? {
        return has_child_permission(ctx, req, &user).await;
    }
    let meta = karat_meta::get_meta(ctx, req.doctype).await?;
    let mut target = req.target.truthy();
    if !target.is_some() && meta.issingle() && !meta.is_virtual() {
        target = Target::Name(&meta.name);
    }

    let loaded: Option<(Cow<'_, Document>, bool)> = match target {
        Target::None => None,
        Target::Name(name) => Some((Cow::Owned(get_lazy_doc(ctx, &meta, name).await?), true)),
        Target::Doc(d) => Some((Cow::Borrowed(d), false)),
    };

    let mut perm = if let Some((doc, lazy)) = &loaded {
        let doc_perms =
            get_doc_permissions_inner(ctx, doc, &meta, &user, Some(ptype), *lazy).await?;
        let perm = doc_perms.has(ptype);
        if !perm && cache::logs_empty(ctx) {
            let mut msg = format!("User {} does not have access to this document", bold(&user));
            if meta.issingle() {
                msg.push_str(&format!(": {}", doc.doctype));
            } else if has_permission(ctx, HasPerm::new(&doc.doctype, "read").quiet()).await? {
                let name = doc.get("name").map(sql::py_str).unwrap_or_default();
                msg.push_str(&format!(": {} - {name}", doc.doctype));
            }
            cache::push_log(ctx, msg);
        }
        perm
    } else {
        if ptype == "submit" && !meta.is_submittable() {
            cache::push_log(ctx, "Document Type is not submittable");
            return Ok(false);
        }
        if ptype == "import" && karat_core::meta::value_cint(meta.get("allow_import")) == 0 {
            cache::push_log(ctx, "Document Type is not importable");
            return Ok(false);
        }
        let role_perms = role::get_role_permissions(ctx, &meta, &user, false).await?;
        let perm = role_perms.has(ptype);
        if !perm {
            cache::push_log(
                ctx,
                format!(
                    "User {} does not have doctype access via role permission for document {}",
                    bold(&user),
                    bold(req.doctype)
                ),
            );
        }
        perm
    };

    if !perm && !req.ignore_share {
        perm = false_if_not_shared(
            ctx,
            req.doctype,
            ptype,
            &user,
            loaded.as_ref().map(|(d, _)| &**d),
        )
        .await?;
    }

    if !perm && ptype == "select" {
        // The same document; a lazy document is loaded again so that its children are still loaded when needed.
        let target = match (&loaded, target) {
            (Some((_, true)), Target::Name(name)) => Target::Name(name),
            (Some((doc, _)), _) => Target::Doc(doc),
            (None, _) => Target::None,
        };
        perm = has_permission(
            ctx,
            HasPerm {
                doctype: req.doctype,
                ptype: "read",
                target,
                user: Some(&user),
                parent_doctype: req.parent_doctype,
                print_logs: req.print_logs,
                ignore_share: req.ignore_share,
            },
        )
        .await?;
    }
    Ok(perm)
}

/// `false_if_not_shared()` inside `has_permission`.
async fn false_if_not_shared(
    ctx: &mut Ctx,
    doctype: &str,
    ptype: &str,
    user: &str,
    doc: Option<&Document>,
) -> FrappeResult<bool> {
    let share_rights = ["read", "write", "share", "submit", "email", "print"];
    let custom = rights::custom_rights(ctx, doctype).await?;
    if !share_rights.contains(&ptype) && !custom.iter().any(|c| c == ptype) {
        return Ok(false);
    }
    let right = if matches!(ptype, "email" | "print") {
        "read"
    } else {
        ptype
    };
    let name = doc.map(|d| {
        d.get("name")
            .map(sql::py_str)
            .unwrap_or_else(|| "None".into())
    });
    let shared = share::get_shared(ctx, doctype, user, &[right], name.as_deref(), Some(1)).await?;
    Ok(!shared.is_empty())
}

/// The child row that `has_child_permission` refers to: the caller's document, or the result of
/// `frappe.db.get_value(child, name, ("parent", "parenttype", "parentfield"), as_dict=True)`.
struct ChildRef {
    name: Option<String>,
    parent: Option<String>,
    parenttype: Option<String>,
    parentfield: Option<String>,
}

fn opt_text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(other) => Some(sql::py_str(other)),
    }
}

/// `permissions.py:has_child_permission`.
async fn has_child_permission(ctx: &mut Ctx, req: HasPerm<'_>, user: &str) -> FrappeResult<bool> {
    let child_doctype = req.doctype;
    let ptype = req.ptype;
    let child: Option<ChildRef> = match req.target {
        Target::None => None,
        Target::Doc(d) => Some(ChildRef {
            name: opt_text(d.get("name")),
            parent: opt_text(d.get("parent")),
            parenttype: opt_text(d.get("parenttype")),
            parentfield: opt_text(d.get("parentfield")),
        }),
        Target::Name(name) => {
            let stmt = Query::select()
                .columns(["parent", "parenttype", "parentfield"])
                .from(sql::table(child_doctype))
                .and_where(Expr::col("name").eq(name))
                .order_by("creation", Order::Desc)
                .limit(1)
                .to_owned();
            let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
            rows.into_iter().next().map(|r| ChildRef {
                // The dict from `get_value(as_dict=True)` has no `name`.
                name: None,
                parent: opt_text(r.get("parent")),
                parenttype: opt_text(r.get("parenttype")),
                parentfield: opt_text(r.get("parentfield")),
            })
        }
    };
    let parent_doctype: Option<String> = match &child {
        Some(c) => c.parenttype.clone(),
        None => req.parent_doctype.map(str::to_owned),
    }
    .filter(|p| !p.is_empty());
    let Some(parent_doctype) = parent_doctype else {
        cache::push_log(
            ctx,
            format!(
                "Please specify a valid parent DocType for {}",
                bold(child_doctype)
            ),
        );
        return Ok(false);
    };
    let parent_meta = karat_meta::get_meta(ctx, &parent_doctype).await?;
    // `get_table_fields(include_computed=True)`; the DocType `DocType` uses `DOCTYPE_TABLE_FIELDS`.
    let valid_parentfields: Vec<String> = parent_meta
        .table_doctypes(true)
        .into_iter()
        .filter(|(_, dt)| dt == child_doctype)
        .map(|(f, _)| f)
        .collect();
    if parent_meta.istable() || valid_parentfields.is_empty() {
        cache::push_log(
            ctx,
            format!(
                "{} is not a valid parent DocType for {}",
                bold(&parent_doctype),
                bold(child_doctype)
            ),
        );
        return Ok(false);
    }
    let parent_doc: Option<String> = if let Some(c) = &child {
        let Some(parentfield) = c.parentfield.clone().filter(|p| !p.is_empty()) else {
            cache::push_log(
                ctx,
                format!(
                    "Parentfield not specified in {}: {}",
                    bold(child_doctype),
                    bold(c.name.as_deref().unwrap_or("None"))
                ),
            );
            return Ok(false);
        };
        if !valid_parentfields.contains(&parentfield) {
            cache::push_log(
                ctx,
                format!(
                    "{} is not a valid parentfield for {}",
                    bold(&parentfield),
                    bold(child_doctype)
                ),
            );
            return Ok(false);
        }
        let permlevel = parent_meta
            .get_field(&parentfield)
            .map_or(0, |df| df.get_int("permlevel"));
        let access_ptype = if ptype == "select" { "read" } else { ptype };
        let accessible =
            crate::fields::permlevel_access(ctx, &parent_meta, access_ptype, None, user).await?;
        if permlevel > 0 && !accessible.contains(&Some(permlevel)) {
            cache::push_log(
                ctx,
                format!(
                    "Insufficient Permission Level for {}",
                    bold(&parent_doctype)
                ),
            );
            return Ok(false);
        }
        c.parent.clone()
    } else {
        None
    };
    let target = match &parent_doc {
        Some(n) => Target::Name(n),
        None => Target::None,
    };
    has_permission(
        ctx,
        HasPerm {
            doctype: &parent_doctype,
            ptype,
            target,
            user: Some(user),
            parent_doctype: None,
            print_logs: req.print_logs,
            ignore_share: false,
        },
    )
    .await
}

/// Result of `get_doc_permissions`: dict of effective rights (upstream key order). May hold `if_owner` (dict) and
/// `has_if_owner_enabled` (bool), only `if_owner` + `create`, `{ptype: 0}`, or be empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocPerms(pub Map<String, Json>);

impl DocPerms {
    /// `bool(permissions.get(ptype))`.
    pub fn has(&self, ptype: &str) -> bool {
        self.0.get(ptype).is_some_and(karat_core::pystr::truthy)
    }

    pub fn to_json(&self) -> Json {
        Json::Object(self.0.clone())
    }
}

/// `permissions.py:get_doc_permissions(doc, user, ptype)`. `ptype` None = `get_docinfo` (key `null` when a hook
/// rejects). Does **not** check DocShare (perm.md 2.5). The `has_permission` hooks are still called for
/// Administrator.
pub async fn get_doc_permissions(
    ctx: &mut Ctx,
    doc: &Document,
    user: Option<&str>,
    ptype: Option<&str>,
) -> FrappeResult<DocPerms> {
    let user = user
        .filter(|u| !u.is_empty())
        .map_or_else(|| ctx.user.clone(), str::to_owned);
    let meta = karat_meta::get_meta(ctx, &doc.doctype).await?;
    get_doc_permissions_inner(ctx, doc, &meta, &user, ptype, false).await
}

async fn get_doc_permissions_inner(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    user: &str,
    ptype: Option<&str>,
    lazy: bool,
) -> FrappeResult<DocPerms> {
    let owner = doc.get("owner").map(sql::py_str).unwrap_or_default();
    let owner = if value_truthy(doc.get("owner")) {
        owner
    } else {
        String::new()
    };
    let is_owner = owner.to_lowercase() == user.to_lowercase();

    if !has_controller_permissions(ctx, doc, ptype, user).await? {
        cache::push_log(ctx, "Not allowed via controller permission check");
        let mut m = Map::new();
        m.insert(ptype.unwrap_or("null").to_owned(), Json::from(0));
        return Ok(DocPerms(m));
    }

    let role_perms = role::get_role_permissions(ctx, meta, user, is_owner).await?;
    let mut perms = role_perms.to_json();
    if !meta.is_submittable() {
        perms.insert("submit".into(), Json::from(0));
    }
    if karat_core::meta::value_cint(meta.get("allow_import")) == 0 {
        perms.insert("import".into(), Json::from(0));
    }
    if role_perms.has_if_owner_enabled {
        for (k, v) in role_perms.if_owner() {
            perms.insert(k, Json::from(v));
        }
    }

    let children = if crate::user_perm::get_user_permissions(ctx, user)
        .await?
        .is_empty()
    {
        Vec::new()
    } else {
        crate::user_perm::children_for(ctx, doc, meta, lazy).await?
    };
    if !has_user_permission(ctx, doc, meta, &children, user, ptype, lazy).await? {
        if is_owner {
            let mut m: Map<String, Json> = role_perms
                .if_owner()
                .into_iter()
                .map(|(k, v)| (k, Json::from(v)))
                .collect();
            m.insert("create".into(), Json::from(0));
            perms = m;
        } else {
            perms = Map::new();
        }
    }
    Ok(DocPerms(perms))
}

/// `permissions.py:has_controller_permissions(doc, ptype, user)`: the `has_permission` hooks of the DocType and then
/// `*`, called in **reverse**; the first falsy result rejects. Hooks can only reject.
pub async fn has_controller_permissions(
    ctx: &mut Ctx,
    doc: &Document,
    ptype: Option<&str>,
    user: &str,
) -> FrappeResult<bool> {
    let methods = hooks::hook_paths(ctx, "has_permission", &doc.doctype).await?;
    for method in methods.iter().rev() {
        if !hooks::call_has_permission(ctx, method, doc, ptype.unwrap_or(""), user).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `frappe.get_lazy_doc(meta.name, name)` for permission checks: the document row without children (children are loaded
/// when needed, [`load_children`]). A Single from `tabSingles` whatever name is requested (`Document.load_from_db`
/// `if not is_doctype and self.meta.issingle`, M2 review finding PERM-2; empty: a new document owned by the session
/// user), named `meta.name`. Not there: `DoesNotExistError` "`<doctype> <name> not found`" with `doctype`.
pub(crate) async fn get_lazy_doc(
    ctx: &mut Ctx,
    meta: &DocMeta,
    name: &str,
) -> FrappeResult<Document> {
    if meta.is_virtual() {
        // STUB S-PERM-01: `controller.load_from_db` of a virtual DocType (permission check per document).
        return Err(ctx.not_implemented(format!(
            "document permission of virtual DocType {}",
            meta.name
        )));
    }
    let mut doc = Document::new(meta.name.clone());
    if meta.issingle() {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = ?",
            &[Value::from(meta.name.as_str())],
        )
        .await?;
        if rows.is_empty() {
            doc.set("owner", ctx.user.clone());
            doc.set("docstatus", 0i64);
        }
        for r in rows {
            if let Some(field) = r.get("field").and_then(Value::as_str) {
                let value = r.get("value").cloned().unwrap_or(Value::Null);
                doc.fields.insert(field.to_owned(), value);
            }
        }
        doc.set("name", meta.name.clone());
        return Ok(doc);
    }
    let stmt = Query::select()
        .column(Asterisk)
        .from(sql::table(&meta.name))
        .and_where(Expr::col("name").eq(name))
        .to_owned();
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(ctx
            .throw(
                karat_core::ExcType::DoesNotExistError,
                format!("{} {name} not found", meta.name),
            )
            .with_doctype(meta.name.clone()));
    };
    doc.fields = row;
    Ok(doc)
}

/// `Document._load_child_table_from_db` for all non-virtual Table fields (field order, `idx ASC`), per
/// fieldname.
pub(crate) async fn load_children_by_field(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
) -> FrappeResult<IndexMap<String, Vec<Document>>> {
    let parent = doc.get("name").map(sql::py_str).unwrap_or_default();
    let mut out = IndexMap::new();
    // `get_table_fields`: for the DocType `DocType` = `DOCTYPE_TABLE_FIELDS` (`table_doctypes`).
    let tables: Vec<(String, String)> = meta.table_doctypes(false).into_iter().collect();
    for (fieldname, child) in tables {
        let stmt = Query::select()
            .column(Asterisk)
            .from(sql::table(&child))
            .and_where(Expr::col("parent").eq(parent.as_str()))
            .and_where(Expr::col("parenttype").eq(doc.doctype.as_str()))
            .and_where(Expr::col("parentfield").eq(fieldname.as_str()))
            .order_by("idx", Order::Asc)
            .to_owned();
        let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
        let docs = rows
            .into_iter()
            .map(|r| Document {
                doctype: child.clone(),
                fields: r,
                ..Document::default()
            })
            .collect();
        out.insert(fieldname, docs);
    }
    Ok(out)
}

/// All child rows of the document (`get_all_children(include_computed=True)` for a lazily loaded document).
pub(crate) async fn load_children(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
) -> FrappeResult<Vec<Document>> {
    Ok(load_children_by_field(ctx, doc, meta)
        .await?
        .into_values()
        .flatten()
        .collect())
}

/// `frappe.get_doc(doctype, name)`, permission version: the document row (a Single from `tabSingles`) with its children
/// per Table field. Not there: `DoesNotExistError` with `doctype`. For callers that do not hold a document from
/// `karat-doc` yet (e.g. tests, `frappe.client.has_permission`).
pub async fn load_doc(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Document> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let mut doc = get_lazy_doc(ctx, &meta, name).await?;
    if !meta.issingle() {
        doc.children = load_children_by_field(ctx, &doc, &meta).await?;
    }
    Ok(doc)
}
