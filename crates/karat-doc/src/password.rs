//! `Document.get_password` and `Document.is_dummy_password` (FR-AUTH-6 decryption, M5 S8;
//! `frappe/model/document.py` 3497-3506, `docs/m5/auth.md` 2.2).
//!
//! Storing Password fields (`_save_passwords`, including `flags.ignore_save_passwords`) is in
//! `crate::validate::save_passwords`; this module is only the read side.

use crate::pyval;
use karat_auth::crypto::{self, Decrypted};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};

/// `Document.is_dummy_password(pwd)`: `"".join(set(pwd)) == "*"` for text (`""` is not a dummy: `set("")` is empty).
pub fn is_dummy_password(pwd: &str) -> bool {
    !pwd.is_empty() && pwd.chars().all(|c| c == '*')
}

/// `Document.get_password(fieldname="password", raise_exception=True)`: when the column value is truthy and not a
/// dummy, **that column value** is returned as is (even a field that is not a Password is readable, as upstream);
/// otherwise `get_decrypted_password(doctype, name, fieldname, raise_exception)`.
///
/// A truthy column value that is not text: `set(pwd)` fails with `TypeError` (`'int' object is not iterable`) as
/// upstream. With `raise_exception=false`, a missing row and `InvalidToken` become `None` (the `InvalidToken` message
/// stays in `message_log`); a key that is not in Fernet format is still a `ValueError` (upstream only catches
/// `ValidationError`).
pub async fn get_password(
    ctx: &mut Ctx,
    doc: &Document,
    fieldname: &str,
    raise_exception: bool,
) -> FrappeResult<Option<String>> {
    let value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
    if pyval::truthy(&value) {
        match pyval::as_str(&value) {
            Some(s) if !is_dummy_password(s) => return Ok(Some(s.to_owned())),
            Some(_) => {}
            None => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not iterable", pyval::py_type_name(&value)),
                ));
            }
        }
    }
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    if raise_exception {
        return crypto::get_decrypted_password_strict(ctx, &doc.doctype, &name, fieldname)
            .await
            .map(Some);
    }
    let name_text = pyval::cstr(&name);
    match crypto::get_decrypted_password(ctx, &doc.doctype, &name_text, fieldname).await? {
        Ok(plain) => Ok(Some(plain)),
        Err(Decrypted::None) => Ok(None),
        Err(Decrypted::ValueError) => Err(FrappeError::new(
            ExcType::ValueError,
            "Fernet key must be 32 url-safe base64-encoded bytes.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dummy_password_like_python_set() {
        assert!(is_dummy_password("*"));
        assert!(is_dummy_password("*********"));
        assert!(!is_dummy_password(""));
        assert!(!is_dummy_password("*a*"));
        assert!(!is_dummy_password("Rahasia#1"));
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use crate::{DocState, lifecycle};
        use karat_core::{RequestHead, SystemClock};
        use serde_json::{Value as Json, json};
        use std::path::PathBuf;
        use std::sync::Arc;

        async fn ctx() -> Option<Ctx> {
            let sites = std::env::var("KARAT_TEST_SITES").ok()?;
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site,
                RequestHead::for_test("POST", "/api/method/x", &[]),
                Arc::new(SystemClock),
                ss,
            );
            ctx.set_user("Administrator", Some("System User".into()));
            Some(ctx)
        }

        async fn loaded(ctx: &mut Ctx, name: &str) -> Document {
            crate::get_doc(ctx, "KT Types", name, false)
                .await
                .unwrap()
                .expect("the document exists")
                .doc
        }

        async fn auth_rows(ctx: &mut Ctx, name: &str) -> i64 {
            let rows = karat_db::sql(
                &mut ctx.db,
                "select count(*) as n from `__Auth` where `doctype` = 'KT Types' and `name` = ?",
                &[Value::from(name)],
            )
            .await
            .unwrap();
            rows[0].get("n").and_then(Value::as_i64).unwrap()
        }

        /// Oracle shapes of `docs/m5/auth.md` 3.1 (`get_password` of KT Types `ktt-001`/`ktt-002`/`title`/`nofield`),
        /// without `raise_exception`, and `ignore_save_passwords` (`True` and a list) on insert. All inside a
        /// transaction that is rolled back.
        #[tokio::test]
        async fn get_password_and_ignore_save_passwords() {
            let Some(mut ctx) = ctx().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let d1 = loaded(&mut ctx, "ktt-001").await;
            assert_eq!(
                get_password(&mut ctx, &d1, "password", true).await.unwrap(),
                Some("Rahasia#1".into())
            );
            assert_eq!(
                get_password(&mut ctx, &d1, "title", true).await.unwrap(),
                Some("Types 001".into())
            );
            let e = get_password(&mut ctx, &d1, "nofield", true)
                .await
                .err()
                .unwrap();
            assert_eq!(e.exc, ExcType::ValidationError);
            assert_eq!(e.message, "Password not found for KT Types ktt-001 nofield");
            assert_eq!(
                get_password(&mut ctx, &d1, "nofield", false).await.unwrap(),
                None
            );
            let d2 = loaded(&mut ctx, "ktt-002").await;
            let e = get_password(&mut ctx, &d2, "password", true)
                .await
                .err()
                .unwrap();
            assert_eq!(
                e.message,
                "Password not found for KT Types ktt-002 password"
            );
            // A truthy value that is not text: TypeError (`set(pwd)`).
            // count 0 is falsy -> decryption path (no `__Auth` row).
            let e = get_password(&mut ctx, &d1, "count", true)
                .await
                .err()
                .unwrap();
            assert_eq!(e.message, "Password not found for KT Types ktt-001 count");
            let mut d3 = d1.clone();
            d3.set("count", Value::Int(5));
            let e = get_password(&mut ctx, &d3, "count", true)
                .await
                .err()
                .unwrap();
            assert_eq!(e.exc, ExcType::TypeError);
            assert_eq!(e.message, "'int' object is not iterable");

            // `ignore_save_passwords`: True = no field is stored; a list = those fields are skipped (the column value
            // stays the original text, `__Auth` is not written). Default: Fernet into `__Auth`, asterisks in the
            // column.
            for (case, flag) in [
                ("all", crate::flags::IgnoreSavePasswords::All),
                (
                    "list",
                    crate::flags::IgnoreSavePasswords::Fields(vec!["password".into()]),
                ),
                (
                    "other",
                    crate::flags::IgnoreSavePasswords::Fields(vec!["title".into()]),
                ),
                ("no", crate::flags::IgnoreSavePasswords::No),
            ] {
                let name = format!("e2e-s08-isp-{case}");
                let Json::Object(m) = json!({
                    "doctype": "KT Types", "name": name, "title": name, "password": "Rahasia#9"
                }) else {
                    panic!()
                };
                let mut st = DocState::from_dict(&mut ctx, m).await.unwrap();
                st.flags.ignore_save_passwords = flag.clone();
                lifecycle::insert(&mut ctx, &mut st).await.unwrap();
                let skipped = matches!(case, "all" | "list");
                let stored = st
                    .doc
                    .get("password")
                    .and_then(pyval::as_str)
                    .map(str::to_owned);
                assert_eq!(
                    stored.as_deref(),
                    Some(if skipped { "Rahasia#9" } else { "*********" }),
                    "{case}"
                );
                assert_eq!(
                    auth_rows(&mut ctx, &name).await,
                    i64::from(!skipped),
                    "{case}"
                );
                let d = loaded(&mut ctx, &name).await;
                assert_eq!(
                    get_password(&mut ctx, &d, "password", true).await.unwrap(),
                    Some("Rahasia#9".into()),
                    "{case}: text column or decryption"
                );
            }

            // `InvalidToken` (the equivalent of fixture v5 `kt5-badtoken`): a token from another Fernet key -> 417 with
            // the long message; without `raise_exception` -> None with the message still in `message_log`.
            let other_key = "a2FyYXQtZml4dHVyZS12NS1vdGhlci1mZXJuZXRrZXk=";
            let token =
                karat_auth::crypto::fernet_encrypt(b"rahasia", other_key, 1_764_633_600).unwrap();
            karat_db::execute(
                &mut ctx.db,
                "insert into `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
                 values ('KT Types', 'ktt-002', 'password', ?, 1)",
                &[Value::Str(token)],
            )
            .await
            .unwrap();
            let e = get_password(&mut ctx, &d2, "password", true)
                .await
                .err()
                .unwrap();
            assert_eq!(e.exc, ExcType::ValidationError);
            assert!(
                e.message
                    .starts_with("Failed to decrypt key KT Types.ktt-002.password<br><br>Encryption key is invalid!"),
                "{}",
                e.message
            );
            ctx.message_log.clear();
            assert_eq!(
                get_password(&mut ctx, &d2, "password", false)
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                ctx.message_log.len(),
                1,
                "the InvalidToken message stays in message_log"
            );
            ctx.db.rollback_and_chain().await.unwrap();
        }
    }
}
