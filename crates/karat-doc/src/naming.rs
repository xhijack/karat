//! Penamaan dokumen baru: port `model/naming.py:set_new_name`, `make_autoname("hash")`,
//! `_get_timestamp_prefix`, `_generate_random_string`, dan `validate_name` (FR-DOC-3).

use crate::pyval;
use karat_core::pystr::py_strip;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use time::OffsetDateTime;

/// Alfabet `base64.b32hexencode` huruf kecil.
const BASE32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";

/// `frappe.model.log_types`: diabaikan oleh Document Naming Rule.
const LOG_TYPES: [&str; 14] = [
    "Version",
    "Error Log",
    "Scheduled Job Log",
    "Event Sync Log",
    "Event Update Log",
    "Access Log",
    "View Log",
    "Activity Log",
    "Energy Point Log",
    "Notification Log",
    "Email Queue",
    "DocShare",
    "Document Follow",
    "Console Log",
];

/// `_get_timestamp_prefix()` tanpa `request_part`: `ts = int(time.time() * 10) % 32**4`, lalu tiga karakter
/// terakhir `b32hexencode(ts.to_bytes(5, "big"))` = digit base32hex dari 15 bit terbawah.
pub fn timestamp_prefix(now_utc: OffsetDateTime) -> String {
    let deciseconds = now_utc.unix_timestamp_nanos().div_euclid(100_000_000);
    let ts = deciseconds.rem_euclid(32_i128.pow(4));
    [(ts >> 10) & 31, (ts >> 5) & 31, ts & 31]
        .iter()
        .map(|&i| char::from(BASE32HEX[usize::try_from(i).unwrap_or(0)]))
        .collect()
}

/// `_generate_random_string(length)`: `b32hexencode(token_bytes(length))[:length]`, huruf kecil. Setiap karakter
/// adalah 5 bit acak seragam; diambil dari CSPRNG OS lewat `generate_hash` (hex, 4 bit per karakter).
pub fn random_string(length: usize) -> FrappeResult<String> {
    let hex = karat_core::random::generate_hash(length.saturating_mul(5).div_ceil(4))
        .map_err(FrappeError::internal)?;
    let mut bits: u64 = 0;
    let mut nbits = 0u32;
    let mut out = String::with_capacity(length);
    for c in hex.chars() {
        let Some(d) = c.to_digit(16) else { continue };
        bits = (bits << 4) | u64::from(d);
        nbits += 4;
        while nbits >= 5 && out.len() < length {
            nbits -= 5;
            let idx = ((bits >> nbits) & 31) as usize;
            out.push(char::from(BASE32HEX[idx]));
        }
        bits &= (1u64 << nbits) - 1;
    }
    Ok(out)
}

/// `make_autoname("hash")` = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`. `request_part`
/// (karakter terakhir trace id `monitor`) selalu kosong: `monitor` tidak didukung Karat M1 (S-HTTP-13).
pub fn hash_name(now_utc: OffsetDateTime, random7: &str) -> String {
    let mut s = timestamp_prefix(now_utc);
    s.push_str(random7);
    s.chars().take(10).collect()
}

/// `make_autoname("hash")` dengan jam `ctx`.
pub fn make_hash(ctx: &Ctx) -> FrappeResult<String> {
    Ok(hash_name(ctx.clock.now_utc(), &random_string(7)?))
}

/// `naming.set_new_name(doc)` untuk cabang yang didukung M1: autoname `hash` atau kosong (fallback hash), dan
/// Single (`name = doctype`).
pub async fn set_new_name(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    let autoname = meta.get_str("autoname").unwrap_or_default().to_owned();
    let lower = autoname.to_lowercase();
    if !matches!(lower.as_str(), "prompt" | "uuid") {
        doc.set("name", Value::Null);
    }
    if !meta.issingle() && autoname == "autoincrement" {
        // STUB S-DOC-03: sequence `autoincrement`.
        return Err(FrappeError::not_implemented("autoname autoincrement"));
    }
    if autoname == "UUID" || doc.get("amended_from").is_some_and(pyval::truthy) {
        // STUB S-DOC-03: UUID dan nama amendment.
        return Err(FrappeError::not_implemented(format!(
            "penamaan {} (UUID atau amended_from)",
            meta.name
        )));
    }
    if meta.issingle() {
        doc.set("name", Value::from(meta.name.as_str()));
    }
    if !has_name(doc) && !LOG_TYPES.contains(&meta.name.as_str()) && !is_doctype_family(&meta.name)
    {
        let rules = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabDocument Naming Rule` WHERE `document_type` = ? AND `disabled` = 0 LIMIT 1",
            &[Value::from(meta.name.as_str())],
        )
        .await?;
        if !rules.is_empty() {
            // STUB S-DOC-03: Document Naming Rule.
            return Err(FrappeError::not_implemented(format!(
                "Document Naming Rule untuk {}",
                meta.name
            )));
        }
    }
    if !has_name(doc) && !autoname.is_empty() {
        let is_hash_like = lower == "hash";
        if !is_hash_like
            && (lower.starts_with("field:")
                || lower.starts_with("naming_series:")
                || lower.starts_with("prompt")
                || lower.starts_with("format:")
                || autoname.contains('#'))
        {
            // STUB S-DOC-03: `set_name_from_naming_options` (field, naming series, prompt, format, `#`).
            return Err(FrappeError::not_implemented(format!(
                "autoname {autoname} ({})",
                meta.name
            )));
        }
    }
    if !has_name(doc) {
        doc.set("name", Value::Str(make_hash(ctx)?));
    }
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    let validated = validate_name(&meta.name, meta.issingle(), &name)?;
    doc.set("name", Value::Str(validated));
    Ok(())
}

fn has_name(doc: &Document) -> bool {
    doc.get("name").is_some_and(pyval::truthy)
}

fn is_doctype_family(doctype: &str) -> bool {
    karat_core::meta::DOCTYPES_FOR_DOCTYPE.contains(&doctype)
        || matches!(doctype, "DefaultValue" | "Patch Log")
}

/// `naming.validate_name(doctype, name)`.
pub fn validate_name(doctype: &str, issingle: bool, name: &Value) -> FrappeResult<String> {
    if !pyval::truthy(name) {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            format!("No Name Specified for {doctype}"),
        ));
    }
    let Some(text) = pyval::as_str(name) else {
        // STUB S-DOC-03: nama int (autoincrement).
        return Err(FrappeError::not_implemented("nama dokumen bertipe int"));
    };
    if text.starts_with(&format!("New {doctype}")) {
        return Err(FrappeError::throw(
            ExcType::NameError,
            "There were some errors setting the name, please contact the administrator",
        ));
    }
    let trimmed = py_strip(text).to_owned();
    if !issingle && doctype == trimmed && trimmed != "DocType" {
        return Err(FrappeError::throw(
            ExcType::NameError,
            format!("Name of {doctype} cannot be {trimmed}"),
        ));
    }
    if trimmed.contains(['<', '>']) {
        return Err(FrappeError::throw(
            ExcType::NameError,
            "Name cannot contain special characters like '<', '>'",
        ));
    }
    Ok(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    /// document.md §2.7: insert pukul 03:51:00.80-03:51:00.85 UTC menghasilkan prefix `grg` (`grg0st7bd1`).
    #[test]
    fn prefix_waktu_seperti_oracle() {
        assert_eq!(
            timestamp_prefix(datetime!(2026-12-07 03:51:00.85 UTC)),
            "grg"
        );
        assert_eq!(
            timestamp_prefix(datetime!(2026-12-07 03:51:00.80 UTC)),
            "grg"
        );
        // gaps V6: `d6135g609s` pukul 04:39:21.77 UTC.
        assert_eq!(
            timestamp_prefix(datetime!(2026-12-07 04:39:21.77 UTC)),
            "d61"
        );
    }

    #[test]
    fn hash_sepuluh_karakter_base32hex() {
        let name = hash_name(datetime!(2026-12-07 03:51:00.85 UTC), "0st7bd1");
        assert_eq!(name, "grg0st7bd1");
        let r = random_string(7).unwrap();
        assert_eq!(r.len(), 7);
        assert!(r.bytes().all(|b| BASE32HEX.contains(&b)));
        assert_ne!(random_string(7).unwrap(), random_string(7).unwrap());
    }

    #[test]
    fn validate_name_seperti_upstream() {
        assert_eq!(
            validate_name("KT Simple", false, &Value::from(" abc ")).unwrap(),
            "abc"
        );
        let e = validate_name("KT Simple", false, &Value::from("KT Simple")).unwrap_err();
        assert_eq!(e.exc, ExcType::NameError);
        assert_eq!(e.message, "Name of KT Simple cannot be KT Simple");
        let e = validate_name("KT Simple", false, &Value::from("a<b")).unwrap_err();
        assert_eq!(
            e.message,
            "Name cannot contain special characters like '<', '>'"
        );
        let e = validate_name("KT Simple", false, &Value::from("New KT Simple 1")).unwrap_err();
        assert_eq!(e.exc, ExcType::NameError);
        let e = validate_name("KT Simple", false, &Value::Null).unwrap_err();
        assert_eq!(e.message, "No Name Specified for KT Simple");
        assert!(validate_name("KT Single", true, &Value::from("KT Single")).is_ok());
    }
}
