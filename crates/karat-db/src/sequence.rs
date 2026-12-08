//! Sequence MariaDB untuk DocType `autoincrement` (FR-DOC-7): port `database/sequence.py:get_next_val` dan
//! `set_next_val`, dipanggil lewat `Database.get_next_sequence_val`/`set_next_sequence_val`
//! (`database/database.py` 1605–1615).
//!
//! Nama sequence `scrub(doctype + "_id_seq")` (mis. `kt_autoinc_id_seq`), dibuat `create_sequence` saat DocType
//! dibuat (`CREATE SEQUENCE ... nocache nocycle`). Sequence MariaDB tidak transaksional: `nextval` yang
//! transaksinya di-rollback tetap terpakai (celah nomor), sama dengan oracle.

use crate::{Result, Tx, execute, quote_ident, sql};
use karat_core::Value;

/// Akhiran nama sequence bawaan (`slug="_id_seq"`).
pub const SLUG: &str = "_id_seq";

/// `frappe.scrub(doctype + slug)`: spasi dan `-` menjadi `_`, huruf kecil.
pub fn sequence_name(doctype: &str) -> String {
    format!("{doctype}{SLUG}")
        .replace([' ', '-'], "_")
        .to_lowercase()
}

/// `get_next_val(doctype)`: `SELECT nextval(\`<seq>\`)` di transaksi request, nilai int.
pub async fn get_next_val(tx: &mut Tx, doctype: &str) -> Result<Option<i64>> {
    let query = format!("SELECT nextval({})", quote_ident(&sequence_name(doctype)));
    let rows = sql(tx, &query, &[]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.values().next())
        .and_then(|v| match v {
            Value::Int(i) => Some(*i),
            Value::Str(s) => s.parse().ok(),
            _ => None,
        }))
}

/// `set_next_val(doctype, next_val, is_val_used=...)`: `SELECT SETVAL(\`<seq>\`, n, true|false)`. Nilai dan
/// flag disisipkan ke teks SQL seperti upstream (`SETVAL` tidak menerima placeholder untuk argumen pertama).
pub async fn set_next_val(
    tx: &mut Tx,
    doctype: &str,
    next_val: i64,
    is_val_used: bool,
) -> Result<()> {
    let query = format!(
        "SELECT SETVAL({}, {next_val}, {})",
        quote_ident(&sequence_name(doctype)),
        if is_val_used { "true" } else { "false" }
    );
    // `db.multisql` menjalankan SELECT; hasilnya tidak dipakai.
    execute(tx, &query, &[]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nama_sequence_seperti_scrub() {
        assert_eq!(sequence_name("KT AutoInc"), "kt_autoinc_id_seq");
        assert_eq!(
            sequence_name("Web Form List Column"),
            "web_form_list_column_id_seq"
        );
        assert_eq!(sequence_name("A-B C"), "a_b_c_id_seq");
    }
}
