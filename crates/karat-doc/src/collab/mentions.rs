//! Mentions in Comment (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.10): `frappe/desk/notifications.py`
//! `extract_mentions` (507-524) and `notify_mentions` (460-504), called by the Comment controller in `after_insert`
//! and `on_update` ([`crate::comment`]).
//!
//! `extract_mentions` uses the BeautifulSoup `html.parser` port in [`karat_core::html::soup::find_all_class`]
//! (`soup.find_all(class_="mention")`: any tag, multiple classes match too). There is no read permission check for
//! the mentioned user, like upstream (timeline.md 6.2).

use crate::pyval;
use crate::share::{bold, fullname, get_title, get_title_html};
use indexmap::IndexSet;
use karat_core::html::soup;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// `mention["data-id"]` without the attribute: `KeyError: 'data-id'` (500, the transaction is aborted [O C2M]).
fn data_id(attrs: &[(String, String)]) -> FrappeResult<String> {
    attrs
        .iter()
        .find(|(k, _)| k == "data-id")
        .map(|(_, v)| v.clone())
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, "'data-id'"))
}

/// `extract_mentions(txt)`: `data-id` of every element with class `mention` in document order;
/// `data-is-group == "true"` -> members of the User Group
/// (`frappe.get_cached_doc("User Group", data-id).user_group_members[].user`, in `idx` order), a group that does
/// not exist (`DoesNotExistError`) is skipped after the message "User Group <id> not found" is recorded, once per
/// mention.
///
/// Every recipient appears once, at its first position. The upstream list contains repeats, but only
/// `notify_mentions` reads it, which filters it by name and then drops duplicates (`enqueue_create_notification`:
/// `set(users)`). This way a group needs to be read only once, and the list does not grow by mentions times
/// members.
pub async fn extract_mentions(ctx: &mut Ctx, txt: &str) -> FrappeResult<Vec<String>> {
    let mut emails = IndexSet::new();
    // Group `data-id`s already looked up and whether the group exists, then the names of the groups whose members are
    // already read: under the collation, several `data-id`s can point to the same group.
    let mut groups: HashMap<String, bool> = HashMap::new();
    let mut read = HashSet::new();
    for attrs in soup::find_all_class(txt, "mention")? {
        let is_group = attrs
            .iter()
            .any(|(k, v)| k == "data-is-group" && v == "true");
        let id = data_id(&attrs)?;
        if !is_group {
            emails.insert(id);
            continue;
        }
        let exists = match groups.get(&id) {
            Some(exists) => *exists,
            None => {
                let group = group_name(ctx, &id).await?;
                groups.insert(id.clone(), group.is_some());
                if let Some(group) = &group
                    && read.insert(pyval::cstr(group))
                {
                    emails.extend(group_members(ctx, group).await?);
                }
                group.is_some()
            }
        };
        if !exists {
            // `frappe.get_cached_doc` -> `Document.load_from_db` raises through `frappe.throw`, so the red message
            // "User Group <id> not found" is already in `message_log` before `except frappe.DoesNotExistError: pass`
            // swallows the exception (the message is still sent in `_server_messages`).
            let _swallowed = crate::load::not_found(ctx, "User Group", &id);
        }
    }
    Ok(emails.into_iter().collect())
}

/// The name of User Group `id` in the DB; None when it does not exist.
async fn group_name(ctx: &mut Ctx, id: &str) -> FrappeResult<Option<Value>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser Group` WHERE `name` = ?",
        &[Value::from(id)],
    )
    .await?;
    Ok(rows.first().and_then(|r| r.get("name")).cloned())
}

/// `[d.user for d in frappe.get_cached_doc("User Group", group).user_group_members]`.
async fn group_members(ctx: &mut Ctx, group: &Value) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `user` FROM `tabUser Group Member` WHERE `parent` = ? AND `parenttype` = 'User Group' \
         AND `parentfield` = 'user_group_members' ORDER BY `idx` ASC",
        std::slice::from_ref(group),
    )
    .await?;
    let user = |r: &karat_db::Row| r.get("user").map_or_else(|| "None".to_owned(), pyval::cstr);
    Ok(rows.iter().map(user).collect())
}

/// `[m for m in mentions if m not in previous_mentions]`, linear in the size of both.
fn not_in(mut mentions: Vec<String>, previous: Vec<String>) -> Vec<String> {
    let previous: HashSet<String> = previous.into_iter().collect();
    mentions.retain(|m| !previous.contains(m));
    mentions
}

/// Mention source (`source_doctype`, `source_name`) for Notification Log.
#[derive(Debug, Clone, Copy)]
pub struct MentionSource<'a> {
    pub doctype: &'a str,
    pub name: &'a Value,
}

/// `notify_mentions(ref_doctype, ref_name, content, source_doctype, source_name,
/// previous_content)`: without a reference or content -> nothing; `previous_content` truthy -> only mentions that
/// are not in the old content; recipients = `get_value("User", {enabled: 1, name, user_type: "System User",
/// allowed_in_mentions: 1}, "email")` per mention (a failed one is None, which matches no email in the job), then
/// `enqueue_create_notification` with type `Mention`.
pub async fn notify_mentions(
    ctx: &mut Ctx,
    ref_doctype: &Value,
    ref_name: &Value,
    content: &Value,
    source: MentionSource<'_>,
    previous_content: Option<&Value>,
) -> FrappeResult<()> {
    if !(pyval::truthy(ref_doctype) && pyval::truthy(ref_name) && pyval::truthy(content)) {
        return Ok(());
    }
    let content_s = text_of(content)?;
    let mut mentions = extract_mentions(ctx, &content_s).await?;
    if let Some(prev) = previous_content.filter(|p| pyval::truthy(p)) {
        let prev_s = text_of(prev)?;
        mentions = not_in(mentions, extract_mentions(ctx, &prev_s).await?);
    }
    if mentions.is_empty() {
        return Ok(());
    }
    let ref_doctype = pyval::cstr(ref_doctype);
    let sender_fullname = fullname(ctx, None).await?;
    let title = get_title(ctx, &ref_doctype, ref_name).await?;
    // Unique after the query too: names that differ only in case match the same User.
    let mut recipients = IndexSet::new();
    for name in &mentions {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `email` FROM `tabUser` WHERE `enabled` = 1 AND `name` = ? AND `user_type` = 'System User' \
             AND `allowed_in_mentions` = 1 LIMIT 1",
            &[Value::from(name.as_str())],
        )
        .await?;
        if let Some(email) = rows
            .first()
            .and_then(|r| r.get("email"))
            .filter(|v| !v.is_null())
        {
            recipients.insert(pyval::cstr(email));
        }
    }
    let message = format!(
        "{} mentioned you in a comment in {} {}",
        bold(&sender_fullname),
        bold(&ref_doctype),
        get_title_html(&title)
    );
    let doc = json!({
        "type": "Mention",
        "document_type": ref_doctype,
        "document_name": ref_name.to_json(),
        "source_doctype": source.doctype,
        "source_name": source.name.to_json(),
        "subject": message,
        "from_user": ctx.user.clone(),
        "email_content": content_s,
    });
    let recipients: Vec<String> = recipients.into_iter().collect();
    super::notification::enqueue_create_notification(ctx, &recipients, &doc).await
}

/// Comment content for BeautifulSoup: only `str` (`Text Editor` column); other values = bs4 `TypeError` (D-4 is not
/// needed: `Comment.validate` has already rejected/sanitised them through `sanitize_html` before `after_insert`).
fn text_of(v: &Value) -> FrappeResult<String> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "incoming markup is of an invalid type: {}. Markup must be a string, a bytestring, or an open filehandle.",
                pyval::cstr(other)
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_data_id_keyerror() {
        let e = data_id(&[("class".into(), "mention".into())]).unwrap_err();
        assert_eq!(e.exc, ExcType::KeyError);
        assert_eq!(
            data_id(&[("data-id".into(), "a@b.c".into())]).unwrap(),
            "a@b.c"
        );
    }

    #[test]
    fn non_str_content_typeerror() {
        assert!(text_of(&Value::from("x")).is_ok());
        assert_eq!(text_of(&Value::Int(1)).unwrap_err().exc, ExcType::TypeError);
    }

    /// Order and duplicates stay, and the cost is linear in the number of mentions (DEV-82).
    #[test]
    fn old_mentions_filtered_out() {
        let list = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let new = not_in(
            list(&["c", "a", "b", "c", "d", "a"]),
            list(&["a", "x", "a"]),
        );
        assert_eq!(new, ["c", "b", "c", "d"]);
        let many = |side: char| (0..100_000).map(|i| format!("user{i:06}{side}")).collect();
        let started = std::time::Instant::now();
        assert_eq!(not_in(many('a'), many('b')).len(), 100_000);
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    }

    /// A group is read once and every recipient appears once at its first position, however many mentions there are;
    /// the message for a group that does not exist is still recorded per mention.
    #[tokio::test]
    async fn repeated_groups_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let sites = karat_db::Sites::new(sites);
        let site = sites.get("karat.localhost").await.unwrap();
        let settings = karat_db::singles::get_detached(&site, "System Settings");
        let mut ctx = Ctx::new(
            site.clone(),
            karat_core::RequestHead::for_test("POST", "/api/method/uji", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            settings.await.unwrap(),
        );
        for sql in [
            "INSERT INTO `tabUser Group` (`name`) VALUES ('KT K1 Grup')",
            "INSERT INTO `tabUser Group Member` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `user`) VALUES \
             ('kt-k1-2', 'KT K1 Grup', 'User Group', 'user_group_members', 2, 'a@x'), \
             ('kt-k1-1', 'KT K1 Grup', 'User Group', 'user_group_members', 1, 'b@x')",
        ] {
            karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
        }
        let group = |id: &str| format!("<i class=mention data-is-group=true data-id='{id}'>x</i>");
        let text = format!(
            "{}<b class=mention data-id=a@x></b>{}{}<b class=mention data-id=c@x></b>",
            group("Tidak Ada"),
            group("KT K1 Grup"),
            group("kt k1 grup"),
        );
        for times in [1, 40] {
            let queries = karat_db::QueryCounter::new();
            let text = text.repeat(times);
            let found = queries.clone().scope(extract_mentions(&mut ctx, &text));
            let found = found.await.unwrap();
            assert_eq!(found, ["a@x", "b@x", "c@x"]);
            assert_eq!(queries.get(), 4, "three group `data-id`, one member list");
            assert_eq!(ctx.message_log.len(), times);
            ctx.clear_messages();
        }
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
