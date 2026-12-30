//! Narrow `Ported` Contact controller (M5 S17, M5-D12; ADR 0004 variant D+):
//! `frappe/contacts/doctype/contact/contact.py` `autoname` and `validate` (manifest: only those two hooks), the
//! document methods `add_email`/`add_phone`, and the User job `create_contact` (`frappe/core/doctype/user/user.py`
//! 1626-1689) with `get_contact_name` (contact.py 480-486).
//!
//! `validate_primary_contact` locks the linked documents (`FOR UPDATE`, stable order), then removes
//! `is_primary_contact` from other Contacts that share a link; `set_link_title` loads the linked document through
//! [`crate::load::get_doc`] and `get_title()` (`Meta.get_title_field`).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, pyval};
use karat_core::pystr::{PyInt, cint_str_big};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Contact";

/// Claimed events (Contact manifest: `autoname`, `validate`).
pub const EVENTS: &[Event] = &[Event::Autoname, Event::Validate];

/// Controller Contact.
pub struct ContactController;

/// Register Contact as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ContactController));
}

impl DocController for ContactController {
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
                Event::Autoname => autoname(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "ContactController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Json(Json::String(s))) => Some(s.clone()),
        _ => None,
    }
}

/// `get_full_name(first, middle, last, company)` (contact.py 514-524):
/// `" ".join(filter(None, [cstr(f).strip() ...]))`, then `company` when empty.
pub fn get_full_name(
    first: Option<&Value>,
    middle: Option<&Value>,
    last: Option<&Value>,
    company: Option<&Value>,
) -> String {
    let parts: Vec<String> = [first, middle, last]
        .into_iter()
        .map(|v| v.map(pyval::cstr).unwrap_or_default().trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let full = parts.join(" ");
    if full.is_empty()
        && let Some(c) = company.filter(|v| pyval::truthy(v))
    {
        return pyval::cstr(c);
    }
    full
}

fn own_full_name(doc: &Document) -> String {
    get_full_name(
        doc.get("first_name"),
        doc.get("middle_name"),
        doc.get("last_name"),
        doc.get("company_name"),
    )
}

/// Python 3.7+ `re.escape` (`_special_chars_map`: `()[]{}?*+-|^$\.&~#`, space, and ASCII whitespace).
pub fn py_re_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "()[]{}?*+-|^$\\.&~# \t\n\r\u{0b}\u{0c}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub(crate) async fn exists_name(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name` = ? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    Ok(!karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)])
        .await?
        .is_empty())
}

/// `append_number_if_name_exists(doctype, value)` (`model/naming.py` 531-558) for `fieldname="name"`,
/// `separator="-"`.
pub async fn append_number_if_name_exists(
    ctx: &mut Ctx,
    doctype: &str,
    value: &str,
) -> FrappeResult<String> {
    if !exists_name(ctx, doctype, value).await? {
        return Ok(value.to_owned());
    }
    let regex = format!("^{}-\\d+$", py_re_escape(value));
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name` REGEXP ? ORDER BY length(name) DESC, `name` DESC LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let last = karat_db::sql(&mut ctx.db, &sql, &[Value::Str(regex)]).await?;
    // `cint(...) + 1` on an unbounded Python int: an existing suffix may be larger than i64.
    let mut count = match last.first().and_then(|r| r.get("name")) {
        Some(v) => {
            let s = pyval::cstr(v);
            cint_str_big(s.rsplit_once('-').map_or("", |(_, t)| t)).plus_one()
        }
        None => PyInt::Small(1),
    };
    loop {
        let name = format!("{value}-{}", count.text());
        if !exists_name(ctx, doctype, &name).await? {
            return Ok(name);
        }
        count = count.plus_one();
    }
}

/// `autoname` (54-63): name = `_get_full_name()`, plus `-<link_name>` of the first link, then
/// `append_number_if_name_exists` when it already exists. Called by `naming::set_new_name_with_autoname` at the
/// upstream position (after Document Naming Rule, only when the name is still empty; K-M5-45 b); `validate_name`
/// and the names of child rows are handled by the general naming afterwards.
async fn autoname(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let mut name = own_full_name(&st.doc);
    if let Some(link) = st.doc.children.get("links").and_then(|rows| rows.first()) {
        let link_name = link.get("link_name").map(pyval::cstr).unwrap_or_default();
        name = format!("{name}-{}", link_name.trim());
    }
    let name = if exists_name(ctx, DOCTYPE, &name).await? {
        append_number_if_name_exists(ctx, DOCTYPE, &name).await?
    } else {
        name
    };
    st.doc.set("name", Value::Str(name));
    Ok(())
}

/// `validate` (65-78).
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let full = own_full_name(&st.doc);
    st.doc.set("full_name", Value::Str(full));
    set_primary_email(ctx, st)?;
    set_primary(ctx, st, "phone")?;
    set_primary(ctx, st, "mobile_no")?;
    set_user(ctx, st).await?;
    set_link_title(ctx, st).await?;
    deduplicate_dynamic_links(st)?;
    validate_primary_contact(ctx, st).await?;
    if st
        .doc
        .get("sync_with_google_contacts")
        .is_some_and(pyval::truthy)
        && !st.doc.get("google_contacts").is_some_and(pyval::truthy)
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Select Google Contacts to which contact should be synced.",
        ));
    }
    Ok(())
}

fn rows<'a>(st: &'a DocState, table: &str) -> &'a [Document] {
    st.doc.children.get(table).map_or(&[][..], Vec::as_slice)
}

fn int_of(row: &Document, field: &str) -> i64 {
    karat_core::meta::value_cint(row.get(field))
}

/// `set_primary_email` (172-191).
fn set_primary_email(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let emails = rows(st, "email_ids");
    if emails.is_empty() {
        st.doc.set("email_id", Value::Str(String::new()));
        return Ok(());
    }
    if emails
        .iter()
        .filter(|r| int_of(r, "is_primary") != 0)
        .count()
        > 1
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!(
                "Only one {} can be set as primary.",
                crate::share::bold("Email ID")
            ),
        ));
    }
    if emails.len() == 1
        && let Some(row) = st
            .doc
            .children
            .get_mut("email_ids")
            .and_then(|r| r.first_mut())
    {
        row.set("is_primary", Value::Int(1));
    }
    let primary = rows(st, "email_ids")
        .iter()
        .find(|r| int_of(r, "is_primary") == 1)
        .map(|r| r.get("email_id").map(pyval::cstr).unwrap_or_default());
    let email = primary.map(|e| e.trim().to_owned()).unwrap_or_default();
    st.doc.set("email_id", Value::Str(email));
    Ok(())
}

/// `set_primary(fieldname)` (193-219) for `phone` and `mobile_no`.
fn set_primary(ctx: &mut Ctx, st: &mut DocState, fieldname: &str) -> FrappeResult<()> {
    let phones = rows(st, "phone_nos");
    if phones.is_empty() {
        st.doc.set(fieldname, Value::Str(String::new()));
        return Ok(());
    }
    let flag = format!("is_primary_{fieldname}");
    if phones
        .iter()
        .filter(|r| r.get(&flag).is_some_and(pyval::truthy))
        .count()
        > 1
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!(
                "Only one {} can be set as primary.",
                crate::share::bold(&karat_perm::user_perm::unscrub(fieldname))
            ),
        ));
    }
    let value = phones
        .iter()
        .find(|r| int_of(r, &flag) == 1)
        .and_then(|r| r.get("phone").cloned())
        .unwrap_or(Value::Str(String::new()));
    st.doc.set(fieldname, value);
    Ok(())
}

/// `set_user` (130-132): without `user` and with `email_id` -> `frappe.db.get_value("User", {"email": email_id})`.
async fn set_user(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.doc.get("user").is_some_and(pyval::truthy) {
        return Ok(());
    }
    let Some(email) = st.doc.get("email_id").filter(|v| pyval::truthy(v)).cloned() else {
        return Ok(());
    };
    let found = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `email` = ? ORDER BY `creation` DESC LIMIT 1",
        &[email],
    )
    .await?;
    let user = found
        .first()
        .and_then(|r| r.get("name").cloned())
        .unwrap_or(Value::Null);
    st.doc.set("user", user);
    Ok(())
}

/// May change document `name` while `st` (same DocType) is being saved.
pub(crate) async fn may_write(ctx: &mut Ctx, st: &DocState, name: &str) -> FrappeResult<bool> {
    if st.flags.ignore_permissions {
        return Ok(true);
    }
    let perm = HasPerm::new(&st.doc.doctype, "write").name(name).quiet();
    karat_perm::has_permission(ctx, perm).await
}

/// `set_link_title(doc)` (`contacts/address_and_contact.py` 197-204): the title of the linked document
/// (`get_title()`) for a user who may read it; otherwise, or when the title is empty, `link_name`.
pub(crate) async fn set_link_title(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let n = rows(st, "links").len();
    for i in 0..n {
        let (doctype, name) = {
            let row = &rows(st, "links")[i];
            (
                row.get("link_doctype").map(pyval::cstr).unwrap_or_default(),
                row.get("link_name").cloned().unwrap_or(Value::Null),
            )
        };
        let name_s = pyval::cstr(&name);
        let Some(loaded) = crate::load::get_doc(ctx, &doctype, &name_s, false).await? else {
            return Err(crate::load::not_found(ctx, &doctype, &name_s));
        };
        let perm = HasPerm::new(&doctype, "read").doc(&loaded.doc).quiet();
        let title = if karat_perm::has_permission(ctx, perm).await? {
            let title_field = loaded.metas.parent.title_field();
            loaded.doc.get(&title_field).cloned().unwrap_or(Value::Null)
        } else {
            name.clone()
        };
        if let Some(row) = st.doc.children.get_mut("links").and_then(|r| r.get_mut(i)) {
            let current = row.get("link_title").cloned().unwrap_or(Value::Null);
            if !pyval::py_eq(&current, &title) {
                let value = if pyval::truthy(&title) { title } else { name };
                row.set("link_title", value);
            }
        }
    }
    Ok(())
}

/// `deduplicate_dynamic_links(doc)` (`core/doctype/dynamic_link/dynamic_link.py` 32-44): duplicate links
/// `(link_doctype, link_name)` -> the `links` table is rebuilt with only those two columns.
pub(crate) fn deduplicate_dynamic_links(st: &mut DocState) -> FrappeResult<()> {
    let mut seen: Vec<(Value, Value)> = Vec::new();
    let mut duplicate = false;
    for row in rows(st, "links") {
        let t = (
            row.get("link_doctype").cloned().unwrap_or(Value::Null),
            row.get("link_name").cloned().unwrap_or(Value::Null),
        );
        if seen
            .iter()
            .any(|(d, n)| pyval::py_eq(d, &t.0) && pyval::py_eq(n, &t.1))
        {
            duplicate = true;
        } else {
            seen.push(t);
        }
    }
    if duplicate {
        st.doc.children.insert("links".to_owned(), Vec::new());
        for (d, n) in seen {
            let mut m = Map::new();
            m.insert("link_doctype".into(), d.to_json());
            m.insert("link_name".into(), n.to_json());
            crate::child::append(
                &mut st.doc,
                &st.metas,
                "links",
                Value::Json(Json::Object(m)),
            )?;
        }
    }
    Ok(())
}

/// `validate_primary_contact` (80-128): `is_primary_contact` with links -> lock the linked documents per DocType
/// (ordered by DocType name, then name, `FOR UPDATE`), then other primary Contacts that share a link are set to
/// `is_primary_contact = 0` (`frappe.db.set_value` with filter `name in (...)`). If the user may not write one of
/// them, all of them stay and the flag on this contact is dropped instead.
async fn validate_primary_contact(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.doc.get("is_primary_contact").is_some_and(pyval::truthy) {
        return Ok(());
    }
    let mut links: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    for row in rows(st, "links") {
        let d = row.get("link_doctype").map(pyval::cstr).unwrap_or_default();
        let n = row.get("link_name").map(pyval::cstr).unwrap_or_default();
        links.entry(d).or_default().insert(n);
    }
    if links.is_empty() {
        return Ok(());
    }
    for (doctype, names) in &links {
        let marks = vec!["?"; names.len()].join(", ");
        let sql = format!(
            "SELECT `name` FROM {} WHERE `name` IN ({marks}) ORDER BY `name` FOR UPDATE",
            karat_db::quote_ident(&karat_db::table_name(doctype))
        );
        let params: Vec<Value> = names.iter().map(|n| Value::from(n.as_str())).collect();
        karat_db::sql(&mut ctx.db, &sql, &params).await?;
    }
    let mut conds = Vec::new();
    let mut params = Vec::new();
    for (doctype, names) in &links {
        for n in names {
            conds.push("(dl.`link_doctype` = ? AND dl.`link_name` = ?)");
            params.push(Value::from(doctype.as_str()));
            params.push(Value::from(n.as_str()));
        }
    }
    let me = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let sql = format!(
        "SELECT DISTINCT c.`name` FROM `tabContact` c JOIN `tabDynamic Link` dl ON dl.`parent` = c.`name` \
         WHERE c.`is_primary_contact` = 1 AND c.`name` != ? AND dl.`parenttype` = 'Contact' \
         AND dl.`parentfield` = 'links' AND ({})",
        conds.join(" OR ")
    );
    let mut all = vec![me];
    all.extend(params);
    let primaries = karat_db::sql(&mut ctx.db, &sql, &all).await?;
    let names: Vec<Value> = primaries
        .iter()
        .filter_map(|r| r.get("name").cloned())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    for name in &names {
        if !may_write(ctx, st, &pyval::cstr(name)).await? {
            st.doc.set("is_primary_contact", Value::Int(0));
            return Ok(());
        }
    }
    // `frappe.db.set_value("Contact", {"name": ["in", ...]}, "is_primary_contact", 0)`: `modified` is updated too.
    let marks = vec!["?"; names.len()].join(", ");
    let now = crate::defaults::now_str(ctx)?;
    let mut p = vec![Value::Str(now), Value::from(ctx.user.as_str())];
    p.extend(names);
    karat_db::execute(
        &mut ctx.db,
        &format!(
            "UPDATE `tabContact` SET `is_primary_contact` = 0, `modified` = ?, `modified_by` = ? \
             WHERE `name` IN ({marks})"
        ),
        &p,
    )
    .await?;
    Ok(())
}

/// `get_contact_name(email_id)` (480-486): `parent` of the first Contact Email (`parenttype` Contact) whose Contact
/// document exists.
pub async fn get_contact_name(ctx: &mut Ctx, email_id: &Value) -> FrappeResult<Option<String>> {
    let parents = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent` FROM `tabContact Email` WHERE `email_id` = ? AND `parenttype` = 'Contact' \
         ORDER BY `creation` DESC",
        std::slice::from_ref(email_id),
    )
    .await?;
    for row in parents {
        let parent = row.get("parent").map(pyval::cstr).unwrap_or_default();
        if exists_name(ctx, DOCTYPE, &parent).await? {
            return Ok(Some(parent));
        }
    }
    Ok(None)
}

/// `frappe.db.exists(child, {field: value, "parent": self.name})`; a `parent` of None becomes `IS NULL`.
async fn child_exists(
    ctx: &mut Ctx,
    child: &str,
    field: &str,
    value: &Value,
    parent: &Value,
) -> FrappeResult<bool> {
    let table = karat_db::quote_ident(&karat_db::table_name(child));
    let (sql, params) = if parent.is_null() {
        (
            format!("SELECT `name` FROM {table} WHERE `{field}` = ? AND `parent` IS NULL LIMIT 1"),
            vec![value.clone()],
        )
    } else {
        (
            format!("SELECT `name` FROM {table} WHERE `{field}` = ? AND `parent` = ? LIMIT 1"),
            vec![value.clone(), parent.clone()],
        )
    };
    Ok(!karat_db::sql(&mut ctx.db, &sql, &params).await?.is_empty())
}

/// `add_email(email_id, is_primary=0)` (153-158) without `autosave`.
pub async fn add_email(
    ctx: &mut Ctx,
    st: &mut DocState,
    email_id: &Value,
    is_primary: bool,
) -> FrappeResult<()> {
    let parent = st.doc.get("name").cloned().unwrap_or(Value::Null);
    if child_exists(ctx, "Contact Email", "email_id", email_id, &parent).await? {
        return Ok(());
    }
    let mut m = Map::new();
    m.insert("email_id".into(), email_id.to_json());
    m.insert("is_primary".into(), Json::from(i64::from(is_primary)));
    crate::child::append(
        &mut st.doc,
        &st.metas,
        "email_ids",
        Value::Json(Json::Object(m)),
    )?;
    Ok(())
}

/// `add_phone(phone, is_primary_phone=0, is_primary_mobile_no=0)` (160-170) without `autosave`.
pub async fn add_phone(
    ctx: &mut Ctx,
    st: &mut DocState,
    phone: &Value,
    is_primary_phone: bool,
    is_primary_mobile_no: bool,
) -> FrappeResult<()> {
    let parent = st.doc.get("name").cloned().unwrap_or(Value::Null);
    if child_exists(ctx, "Contact Phone", "phone", phone, &parent).await? {
        return Ok(());
    }
    let mut m = Map::new();
    m.insert("phone".into(), phone.to_json());
    m.insert(
        "is_primary_phone".into(),
        Json::from(i64::from(is_primary_phone)),
    );
    m.insert(
        "is_primary_mobile_no".into(),
        Json::from(i64::from(is_primary_mobile_no)),
    );
    crate::child::append(
        &mut st.doc,
        &st.metas,
        "phone_nos",
        Value::Json(Json::Object(m)),
    )?;
    Ok(())
}

/// `create_contact(user, ignore_links=False, ignore_mandatory=False)` (`user.py` 1626-1689). `user` holds the User
/// fields that `on_update` sends (`crate::user::update::CONTACT_FIELDS`).
pub async fn create_contact(
    ctx: &mut Ctx,
    user: &Map<String, Json>,
    ignore_links: bool,
    ignore_mandatory: bool,
) -> FrappeResult<()> {
    let get = |k: &str| user.get(k).map_or(Value::Null, pyval::from_json);
    let name = get("name");
    if text(Some(&name)).is_some_and(|n| n == "Administrator" || n == "Guest") {
        return Ok(());
    }
    let email = get("email");
    let phone = get("phone");
    let mobile = get("mobile_no");
    match get_contact_name(ctx, &email).await? {
        None => {
            let mut m = Map::new();
            m.insert("doctype".into(), Json::from(DOCTYPE));
            m.insert("first_name".into(), get("first_name").to_json());
            m.insert("last_name".into(), get("last_name").to_json());
            m.insert("user".into(), name.to_json());
            m.insert("gender".into(), get("gender").to_json());
            let res: FrappeResult<()> = async {
                let mut contact = DocState::from_dict(ctx, m).await?;
                if pyval::truthy(&email) {
                    add_email(ctx, &mut contact, &email, true).await?;
                }
                if pyval::truthy(&phone) {
                    add_phone(ctx, &mut contact, &phone, true, false).await?;
                }
                if pyval::truthy(&mobile) {
                    add_phone(ctx, &mut contact, &mobile, false, true).await?;
                }
                contact.flags.ignore_permissions = true;
                contact.flags.ignore_links = ignore_links;
                contact.flags.ignore_mandatory = ignore_mandatory;
                Box::pin(crate::lifecycle::insert(ctx, &mut contact)).await
            }
            .await;
            match res {
                // `except frappe.DuplicateEntryError: pass` (a `db_insert` error without msgprint).
                Err(e) if e.exc == ExcType::DuplicateEntryError => Ok(()),
                other => other,
            }
        }
        Some(contact_name) => {
            let res: FrappeResult<()> = async {
                let Some(loaded) = crate::load::get_doc(ctx, DOCTYPE, &contact_name, false).await?
                else {
                    return Err(crate::load::not_found(ctx, DOCTYPE, &contact_name));
                };
                let mut contact = DocState::from_loaded(loaded.doc, loaded.metas);
                contact.doc.set("first_name", get("first_name"));
                contact.doc.set("last_name", get("last_name"));
                contact.doc.set("gender", get("gender"));
                let has_phone = |st: &DocState, p: &Value| {
                    rows(st, "phone_nos")
                        .iter()
                        .any(|r| pyval::py_eq(r.get("phone").unwrap_or(&Value::Null), p))
                };
                if pyval::truthy(&phone) && !has_phone(&contact, &phone) {
                    let primary = !rows(&contact, "phone_nos")
                        .iter()
                        .any(|r| int_of(r, "is_primary_phone") == 1);
                    add_phone(ctx, &mut contact, &phone, primary, false).await?;
                }
                if pyval::truthy(&mobile) && !has_phone(&contact, &mobile) {
                    let primary = !rows(&contact, "phone_nos")
                        .iter()
                        .any(|r| int_of(r, "is_primary_mobile_no") == 1);
                    add_phone(ctx, &mut contact, &mobile, false, primary).await?;
                }
                contact.flags.ignore_permissions = true;
                Box::pin(crate::lifecycle::save(ctx, &mut contact)).await
            }
            .await;
            match res {
                Err(e) if e.exc == ExcType::TimestampMismatchError => Err(FrappeError::new(
                    ExcType::RetryBackgroundJobError,
                    String::new(),
                )),
                other => other,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_name_like_get_full_name() {
        let v = |s: &str| Value::from(s);
        assert_eq!(
            get_full_name(Some(&v(" Ana ")), None, Some(&v("Bui")), None),
            "Ana Bui"
        );
        assert_eq!(
            get_full_name(Some(&v(" ")), Some(&Value::Null), None, Some(&v("PT X"))),
            "PT X"
        );
        assert_eq!(get_full_name(None, None, None, None), "");
    }

    #[test]
    fn re_escape_like_python() {
        assert_eq!(py_re_escape("a.b-c d"), "a\\.b\\-c\\ d");
        assert_eq!(py_re_escape("x@y_z"), "x@y_z");
        assert_eq!(py_re_escape("(1)+[2]"), "\\(1\\)\\+\\[2\\]");
    }

    #[test]
    fn registry_claims_autoname_and_validate() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(ContactController.events(), EVENTS);
    }
}
