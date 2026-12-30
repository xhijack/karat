//! `timeline_links` of a Communication: the Contacts of sender and recipients with what is linked to those
//! Contacts, and the documents named in the addresses (`account+DocType+name@domain`, automatic linking).

use super::{LINKS, check_address_count, email_strings, fv, text};
use crate::validators::getaddresses;
use crate::{DocState, child, contact, error_log, lifecycle, pyval};
use karat_core::{Ctx, FrappeResult, Value};
use karat_perm::user_perm::unscrub;
use serde_json::{Map, json};
use std::collections::HashSet;
use std::hash::Hash;

/// `add_link(link_doctype, link_name)`.
pub async fn add_link(ctx: &mut Ctx, st: &mut DocState, link: &[Value; 2]) -> FrappeResult<()> {
    let title = crate::share::get_title(ctx, &pyval::cstr(&link[0]), &link[1]).await?;
    let row = json!({
        "link_doctype": link[0].to_json(),
        "link_name": link[1].to_json(),
        "link_title": title,
        "communication_date": fv(st, "communication_date").to_json(),
    });
    child::append(&mut st.doc, &st.metas, LINKS, Value::Json(row))?;
    Ok(())
}

/// There is an account with `enable_automatic_linking`.
async fn is_linking(ctx: &mut Ctx) -> FrappeResult<bool> {
    let sql = "SELECT `name` FROM `tabEmail Account` WHERE `enable_automatic_linking`=1 LIMIT 1";
    Ok(!karat_db::sql(&mut ctx.db, sql, &[]).await?.is_empty())
}

async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Option<Value>> {
    let table = karat_db::quote_ident(&karat_db::table_name(doctype));
    let sql = format!("SELECT `name` FROM {table} WHERE `name`=? LIMIT 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(rows.first().and_then(|r| r.get("name")).cloned())
}

/// `parse_email_for_timeline_links()`, then `set_timeline_links()`.
pub(super) async fn set_links(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let linking = is_linking(ctx).await?;
    if linking {
        let documents = ["recipients", "cc", "bcc"].map(|f| tagged(&text(st, f)));
        let documents = unique(documents.into_iter().flatten());
        check_address_count(ctx, documents.len())?;
        for (doctype, name) in &documents {
            link_tagged(ctx, st, doctype, name).await?;
        }
    }
    if text(st, "sent_or_received") == "Received" && already_sent(ctx, st).await? {
        return Ok(());
    }
    let sql = "SELECT `name` FROM `tabEmail Account` WHERE `name`=? AND `create_contact`=1";
    let account = fv(st, "email_account");
    let create = pyval::truthy(&account)
        && !karat_db::sql(&mut ctx.db, sql, &[account])
            .await?
            .is_empty();
    let mut emails = Vec::new();
    for list in email_strings(st) {
        emails.extend(getaddresses(&list)?.into_iter().map(|(_, email)| email));
    }
    if linking {
        emails.iter_mut().for_each(|email| *email = untagged(email));
    }
    // The same address and Contact once is enough: [`deduplicate`] drops the duplicate rows too.
    let emails = unique(emails);
    check_address_count(ctx, emails.len())?;
    let mut contacts = Vec::new();
    for email in &emails {
        let found = contact::get_contact_name(ctx, &Value::from(email.as_str())).await?;
        match found {
            Some(name) => contacts.push(name),
            None if create && !email.is_empty() => {
                contacts.extend(create_contact(ctx, email).await?);
            }
            None => {}
        }
    }
    for name in unique(contacts) {
        let name = Value::from(name);
        add_link(ctx, st, &[Value::from(contact::DOCTYPE), name.clone()]).await?;
        let sql = "SELECT `link_doctype`, `link_name` FROM `tabDynamic Link` \
                   WHERE `parenttype`='Contact' AND `parent`=? ORDER BY `creation` DESC";
        for row in karat_db::sql(&mut ctx.db, sql, &[name]).await? {
            let part = |f: &str| row.get(f).cloned().unwrap_or(Value::Null);
            add_link(ctx, st, &[part("link_doctype"), part("link_name")]).await?;
        }
    }
    Ok(())
}

/// Without duplicates, in order of appearance.
fn unique<T: Clone + Eq + Hash>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = HashSet::new();
    let items = items.into_iter();
    items.filter(|item| seen.insert(item.clone())).collect()
}

/// The received email is already recorded as an outgoing email of the same account.
async fn already_sent(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let sql = "SELECT `name` FROM `tabCommunication` WHERE `message_id`<=>? AND `email_account`<=>? \
               AND `sent_or_received`='Sent' LIMIT 1";
    let params = [fv(st, "message_id"), fv(st, "email_account")];
    Ok(!karat_db::sql(&mut ctx.db, sql, &params).await?.is_empty())
}

/// New Contact for an address that is not known yet (`Email Account.create_contact`). A failure is only logged.
async fn create_contact(ctx: &mut Ctx, email: &str) -> FrappeResult<Option<String>> {
    let mut parts = email.split('@');
    let first = unscrub(parts.next().unwrap_or_default());
    let name = match first.as_str() {
        "Contact" => format!("{first}-{}", parts.next().unwrap_or_default()),
        _ => first,
    };
    let mut values = Map::new();
    values.insert("doctype".into(), contact::DOCTYPE.into());
    values.insert("first_name".into(), name.as_str().into());
    values.insert("name".into(), name.as_str().into());
    let made: FrappeResult<String> = async {
        let mut st = DocState::from_dict(ctx, values).await?;
        contact::add_email(ctx, &mut st, &Value::from(email), true).await?;
        st.flags.ignore_permissions = true;
        Box::pin(lifecycle::insert(ctx, &mut st)).await?;
        Ok(st.doc.name().unwrap_or_default().to_owned())
    }
    .await;
    match made {
        Ok(name) => Ok(Some(name)),
        Err(mut e) => {
            ctx.absorb_pending_message(&mut e);
            let args = error_log::LogErrorArgs {
                title: Some("Unable to add contact"),
                exc: Some(&e),
                reference_doctype: Some(contact::DOCTYPE),
                reference_name: Some(&name),
                ..error_log::LogErrorArgs::default()
            };
            error_log::log_error_with(ctx, args).await?;
            Ok(None)
        }
    }
}

async fn link_tagged(
    ctx: &mut Ctx,
    st: &mut DocState,
    doctype: &str,
    name: &str,
) -> FrappeResult<()> {
    let sql = "SELECT `name` FROM `tabDocType` WHERE `name`=? AND `issingle`=0 AND `is_virtual`=0";
    for doctype in [doctype.to_owned(), unscrub(doctype)] {
        let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(doctype)]).await?;
        let Some(doctype) = rows.first().and_then(|r| r.get("name")).cloned() else {
            continue;
        };
        if let Some(name) = exists(ctx, &pyval::cstr(&doctype), name).await? {
            add_link(ctx, st, &[doctype.clone(), name.clone()]).await?;
            if !pyval::truthy(&fv(st, "reference_doctype")) {
                st.doc.set("reference_doctype", doctype);
                st.doc.set("reference_name", name);
            }
        }
        break;
    }
    Ok(())
}

/// Local part of the address, without quotes.
fn local_part(email: &str) -> &str {
    email
        .split('@')
        .next()
        .unwrap_or_default()
        .trim_matches('"')
}

/// `parse_email()`: (DocType, name) from an address of the form `account+DocType+name@..`,
/// `account+DocType=name@..`, or `DocType=name--account@..`.
fn tagged(emails: &str) -> Vec<(String, String)> {
    let decode = |s: &str| crate::file::ops::unquote(&s.replace('+', " "));
    let document = |email: &str| {
        let local = local_part(email);
        let detail = match local.split_once('+') {
            Some((_, detail)) => detail,
            None => local.rsplit_once("--")?.0,
        };
        let (doctype, name) = detail.split_once('=').or_else(|| detail.split_once('+'))?;
        Some((decode(doctype), decode(name)))
    };
    emails.split(',').filter_map(document).collect()
}

/// `get_email_without_link()`: the address without DocType and name.
fn untagged(email: &str) -> String {
    let Some(domain) = email.split('@').nth(1) else {
        return email.to_owned();
    };
    let local = local_part(email);
    let user = match local.split_once('+') {
        Some((user, _)) => user,
        None => local.split_once("--").map_or(local, |(_, user)| user),
    };
    format!("{user}@{domain}")
}

/// `deduplicate_timeline_links()`: the rows are rebuilt without duplicates, with the latest title and date.
pub(super) async fn deduplicate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let mut unique = HashSet::new();
    let mut links = Vec::new();
    for row in st.doc.children.shift_remove(LINKS).unwrap_or_default() {
        let part = |f: &str| row.get(f).cloned().unwrap_or(Value::Null);
        let link = [part("link_doctype"), part("link_name")];
        if unique.insert(json!([link[0].to_json(), link[1].to_json()]).to_string()) {
            links.push(link);
        }
    }
    st.doc.children.insert(LINKS.to_owned(), Vec::new());
    for link in &links {
        add_link(ctx, st, link).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{tagged, untagged};

    #[test]
    fn document_in_address() {
        let pair = |a: &str, b: &str| vec![(a.to_owned(), b.to_owned())];
        assert_eq!(tagged("admin+ToDo+abc@x.com"), pair("ToDo", "abc"));
        assert_eq!(tagged("\"admin+ToDo=a+b\"@x.com"), pair("ToDo", "a b"));
        assert_eq!(
            tagged("Sales%20Order=SO-1--admin@x.com, budi@x.com"),
            pair("Sales Order", "SO-1")
        );
        assert!(tagged("admin+ToDo@x.com, a@x.com,").is_empty());
    }

    #[test]
    fn address_without_document() {
        assert_eq!(untagged("admin+ToDo+abc@x.com"), "admin@x.com");
        assert_eq!(untagged("ToDo=abc--admin@x.com"), "admin@x.com");
        assert_eq!(untagged("budi@x.com"), "budi@x.com");
        assert_eq!(untagged("budi"), "budi");
    }
}
