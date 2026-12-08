//! Keputusan permission (FR-PERM-1/2/4/6/7, docs/m2/perm.md 2.4–2.5 dan 2.8):
//! `permissions.py:has_permission` (dengan dekorator `print_has_permission_check_logs`), `has_child_permission`,
//! `get_doc_permissions`, `has_controller_permissions`.
//!
//! Log penolakan (`frappe.flags.has_permission_check_logs`) mengikuti semantik upstream persis, termasuk yang
//! terlihat dari luar:
//!
//! - panggilan `print_logs=True` mengosongkan log di awal dan membuangnya di akhir, jadi panggilan bertingkat
//!   (select -> read, child -> parent) mengganti log pemanggil luar (perm.md jebakan 17);
//! - panggilan `print_logs=False` di dalam panggilan ber-log tetap menambah log ke daftar luar (mis. "does not
//!   have doctype access via role permission" sebelum "does not have access to this document");
//! - pesan hanya dikirim (`msgprint`, `title: Message`, tanpa indicator) bila hasilnya False dan user memeriksa
//!   dirinya sendiri.

use crate::user_perm::has_user_permission;
use crate::{ADMINISTRATOR, bold, cache, hooks, rights, role, share, sql};
use indexmap::IndexMap;
use karat_core::meta::value_truthy;
use karat_core::{BoxFuture, Ctx, DocMeta, Document, FrappeResult, MsgPrint, Value};
use sea_query::{Asterisk, Expr, ExprTrait, Order, Query};
use serde_json::{Map, Value as Json};
use std::borrow::Cow;

/// Dokumen yang diperiksa (`doc` upstream): tidak ada, nama (`str | int`, dimuat `frappe.get_lazy_doc`), atau
/// dokumen yang sudah dimuat pemanggil (beserta child-nya).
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

    /// Truthiness Python `doc` (`permissions.py:has_permission` `if not doc ...`/`if doc:`): nama `""` berarti
    /// tanpa dokumen (temuan review M2 PERM-1). Int `0` sudah dipetakan ke `None` oleh pemanggil (nama di sini
    /// teks, dan teks `"0"` truthy).
    fn truthy(self) -> Self {
        match self {
            Target::Name("") => Target::None,
            other => other,
        }
    }
}

/// Argumen `permissions.py:has_permission(doctype, ptype, doc, user, *, parent_doctype, print_logs,
/// ignore_share_permissions)`.
#[derive(Debug, Clone, Copy)]
pub struct HasPerm<'a> {
    pub doctype: &'a str,
    pub ptype: &'a str,
    pub target: Target<'a>,
    /// `user=` (None = session user; juga menentukan "user memeriksa dirinya sendiri" untuk pesan).
    pub user: Option<&'a str>,
    pub parent_doctype: Option<&'a str>,
    pub print_logs: bool,
    pub ignore_share: bool,
}

impl<'a> HasPerm<'a> {
    /// Default upstream: tanpa dokumen, session user, `print_logs=True`.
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

/// `permissions.py:has_permission` beserta dekorator `print_has_permission_check_logs`.
pub fn has_permission<'a>(ctx: &'a mut Ctx, req: HasPerm<'a>) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let self_check = req.user.is_none_or(|u| u.is_empty() || u == ctx.user);
        if req.print_logs {
            cache::set_logs(ctx, Some(Vec::new()));
        }
        // Exception menembus dekorator tanpa menyentuh log (seperti Python).
        let result = has_permission_inner(ctx, req).await?;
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
        // Dokumen yang sama; dokumen lazy dimuat ulang supaya child-nya tetap dimuat saat dibutuhkan.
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

/// `false_if_not_shared()` di dalam `has_permission`.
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

/// Baris child yang dirujuk `has_child_permission`: dokumen pemanggil, atau hasil `frappe.db.get_value(child,
/// name, ("parent", "parenttype", "parentfield"), as_dict=True)`.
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
                // dict hasil `get_value(as_dict=True)` tidak punya `name`.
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
    // `get_table_fields(include_computed=True)`; DocType `DocType` memakai `DOCTYPE_TABLE_FIELDS`.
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

/// Hasil `get_doc_permissions`: dict hak efektif (urutan key upstream). Bisa berisi `if_owner` (dict) dan
/// `has_if_owner_enabled` (bool), hanya `if_owner` + `create`, `{ptype: 0}`, atau kosong.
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

/// `permissions.py:get_doc_permissions(doc, user, ptype)`. `ptype` None = `get_docinfo` (key `null` bila hook
/// menolak). **Tidak** memeriksa DocShare (perm.md 2.5). Hook `has_permission` tetap dipanggil untuk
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

/// `permissions.py:has_controller_permissions(doc, ptype, user)`: hook `has_permission` DocType itu lalu `*`,
/// dipanggil **terbalik**; hasil falsy pertama menolak. Hook hanya bisa menolak.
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

/// `frappe.get_lazy_doc(meta.name, name)` untuk pemeriksaan permission: baris dokumen tanpa child (child dimuat
/// saat dibutuhkan, [`load_children`]). Single dari `tabSingles` apa pun nama yang diminta (`Document.load_from_db`
/// `if not is_doctype and self.meta.issingle`, temuan review M2 PERM-2; kosong: dokumen baru milik session user),
/// bernama `meta.name`. Tidak ada: `DoesNotExistError` "`<doctype> <name> not found`" ber-`doctype`.
pub(crate) async fn get_lazy_doc(
    ctx: &mut Ctx,
    meta: &DocMeta,
    name: &str,
) -> FrappeResult<Document> {
    if meta.is_virtual() {
        // STUB S-PERM-01: `controller.load_from_db` DocType virtual (pemeriksaan permission per dokumen).
        return Err(
            ctx.not_implemented(format!("permission dokumen DocType virtual {}", meta.name))
        );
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

/// `Document._load_child_table_from_db` untuk semua field Table non-virtual (urutan field, `idx ASC`), per
/// fieldname.
pub(crate) async fn load_children_by_field(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
) -> FrappeResult<IndexMap<String, Vec<Document>>> {
    let parent = doc.get("name").map(sql::py_str).unwrap_or_default();
    let mut out = IndexMap::new();
    // `get_table_fields`: untuk DocType `DocType` = `DOCTYPE_TABLE_FIELDS` (`table_doctypes`).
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

/// Semua baris child dokumen (`get_all_children(include_computed=True)` untuk dokumen yang dimuat lazy).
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

/// `frappe.get_doc(doctype, name)` versi permission: baris dokumen (Single dari `tabSingles`) beserta child per
/// field Table. Tidak ada: `DoesNotExistError` ber-`doctype`. Dipakai pemanggil yang belum memegang dokumen dari
/// `karat-doc` (mis. uji, `frappe.client.has_permission`).
pub async fn load_doc(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Document> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let mut doc = get_lazy_doc(ctx, &meta, name).await?;
    if !meta.issingle() {
        doc.children = load_children_by_field(ctx, &doc, &meta).await?;
    }
    Ok(doc)
}
