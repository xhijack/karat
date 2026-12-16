//! Mention di Comment (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.10): `frappe/desk/notifications.py`
//! `extract_mentions` (507-524) dan `notify_mentions` (460-504), dipanggil controller Comment `after_insert` dan
//! `on_update` ([`crate::comment`]).
//!
//! `extract_mentions` memakai port BeautifulSoup `html.parser` di [`karat_core::html::soup::find_all_class`]
//! (`soup.find_all(class_="mention")`: tag apa pun, kelas berganda ikut cocok). Tidak ada cek izin baca bagi user yang
//! di-mention, seperti upstream (timeline.md 6.2).

use crate::pyval;
use crate::share::{bold, fullname, get_title, get_title_html};
use karat_core::html::soup;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::json;

/// `mention["data-id"]` tanpa atribut: `KeyError: 'data-id'` (500, transaksi batal [O C2M]).
fn data_id(attrs: &[(String, String)]) -> FrappeResult<String> {
    attrs
        .iter()
        .find(|(k, _)| k == "data-id")
        .map(|(_, v)| v.clone())
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, "'data-id'"))
}

/// `extract_mentions(txt)`: `data-id` tiap elemen ber-kelas `mention` dalam urutan dokumen; `data-is-group == "true"`
/// -> anggota User Group (`frappe.get_cached_doc("User Group", data-id).user_group_members[].user`, urut `idx`),
/// grup yang tidak ada (`DoesNotExistError`) dilewati sesudah pesan "User Group <id> not found" tercatat.
pub async fn extract_mentions(ctx: &mut Ctx, txt: &str) -> FrappeResult<Vec<String>> {
    let mut emails = Vec::new();
    for attrs in soup::find_all_class(txt, "mention") {
        let is_group = attrs
            .iter()
            .any(|(k, v)| k == "data-is-group" && v == "true");
        let id = data_id(&attrs)?;
        if !is_group {
            emails.push(id);
            continue;
        }
        let exists = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabUser Group` WHERE `name` = ?",
            &[Value::from(id.as_str())],
        )
        .await?;
        let Some(group) = exists.first().and_then(|r| r.get("name")).cloned() else {
            // `frappe.get_cached_doc` -> `Document.load_from_db` melempar lewat `frappe.throw`, jadi pesan merah
            // "User Group <id> not found" sudah masuk `message_log` sebelum `except frappe.DoesNotExistError: pass`
            // menelan exception-nya (pesan tetap terkirim di `_server_messages`).
            let _swallowed = crate::load::not_found(ctx, "User Group", &id);
            continue;
        };
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `user` FROM `tabUser Group Member` WHERE `parent` = ? AND `parenttype` = 'User Group' \
             AND `parentfield` = 'user_group_members' ORDER BY `idx` ASC",
            &[group],
        )
        .await?;
        emails.extend(rows.iter().map(|r| {
            r.get("user")
                .map(pyval::cstr)
                .unwrap_or_else(|| "None".to_owned())
        }));
    }
    Ok(emails)
}

/// Sumber mention (`source_doctype`, `source_name`) untuk Notification Log.
#[derive(Debug, Clone, Copy)]
pub struct MentionSource<'a> {
    pub doctype: &'a str,
    pub name: &'a Value,
}

/// `notify_mentions(ref_doctype, ref_name, content, source_doctype, source_name, previous_content)`: tanpa rujukan
/// atau isi -> tidak ada apa-apa; `previous_content` truthy -> hanya mention yang belum ada di isi lama; penerima =
/// `get_value("User", {enabled: 1, name, user_type: "System User", allowed_in_mentions: 1}, "email")` per mention
/// (yang gagal None, tidak cocok dengan email mana pun di job), lalu `enqueue_create_notification` tipe `Mention`.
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
        let previous = extract_mentions(ctx, &prev_s).await?;
        mentions.retain(|m| !previous.contains(m));
    }
    if mentions.is_empty() {
        return Ok(());
    }
    let ref_doctype = pyval::cstr(ref_doctype);
    let sender_fullname = fullname(ctx, None).await?;
    let title = get_title(ctx, &ref_doctype, ref_name).await?;
    let mut recipients = Vec::new();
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
            recipients.push(pyval::cstr(email));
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
    super::notification::enqueue_create_notification(ctx, &recipients, &doc).await
}

/// Isi Comment untuk BeautifulSoup: hanya `str` (kolom `Text Editor`); nilai lain = `TypeError` bs4 (D-4 tidak
/// diperlukan: `Comment.validate` sudah menolak/menyanitasi lewat `sanitize_html` sebelum `after_insert`).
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
    fn data_id_hilang_keyerror() {
        let e = data_id(&[("class".into(), "mention".into())]).unwrap_err();
        assert_eq!(e.exc, ExcType::KeyError);
        assert_eq!(
            data_id(&[("data-id".into(), "a@b.c".into())]).unwrap(),
            "a@b.c"
        );
    }

    #[test]
    fn isi_bukan_str_typeerror() {
        assert!(text_of(&Value::from("x")).is_ok());
        assert_eq!(text_of(&Value::Int(1)).unwrap_err().exc, ExcType::TypeError);
    }
}
