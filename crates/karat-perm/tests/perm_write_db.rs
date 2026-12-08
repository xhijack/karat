//! Permission jalur tulis Karat dibandingkan dengan oracle (FR-PERM jalur tulis, M3 S9, M3-D5, M3-D14).
//!
//! Fixture `tests/data/perm_write.oracle.json` dibangkitkan `tests/data/gen_perm_write_oracle.py` di konsol oracle
//! (nol tulis, rollback) untuk Administrator, `user_limited`, `user_perm`, `user_website`, `user_disabled`, dan Guest
//! atas data snapshot v3: matriks user × DocType KT × ptype untuk dokumen baru (`frappe.new_doc` sebagai user itu,
//! termasuk Link di luar User Permission dan baris child) dan dokumen snapshot (termasuk DocShare `write` terbatas,
//! dokumen batal/submit, Single, dan baris child): `has_permission(..., print_logs=False)`,
//! `Document.check_permission(ptype)` (exception, `message_log`, `flags.error_message`, `flags.disable_traceback`),
//! dan `Document.get_permlevel_access("write")`. Dokumen dibentuk dari `as_dict()` oracle.
//!
//! Setiap pemeriksaan dijalankan tiga kali (M3-D14): Redis dingin (kunci `roles`, `user_permissions`,
//! `masked_fields::*` site uji dihapus dulu; miss dibaca lewat `karat_db::detached`), Redis hangat (request baru
//! membaca isi Redis yang diisi putaran pertama), dan `karat_perm::cache::bypass` (baca di transaksi tanpa membaca atau
//! mengisi Redis). Ketiganya harus sama dengan oracle.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s09 cargo test -p karat-perm --test perm_write_db
//! ```
//!
//! Jangan jalankan bersamaan dengan `karat serve` yang sedang melayani request atas DB yang sama: proses itu mengisi
//! kunci `roles`/`user_permissions` prefix site yang sama, sehingga pemeriksaan "bypass tidak mengisi Redis" gagal.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, DocMeta, Document, RequestHead, Site, SystemClock, Value};
use karat_perm::check::HasPerm;
use karat_perm::{cache, fields, roles, user_perm};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

struct Env {
    site: Arc<Site>,
    ss: Arc<karat_core::SingleDoc>,
}

impl Env {
    async fn new() -> Option<Env> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(PathBuf::from(sites));
        let site = sites.get(SITE).await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        Some(Env { site, ss })
    }

    /// Request baru dengan session user `user` (`frappe.set_user`), cache request kosong.
    async fn ctx(&self, user: &str, mode: Mode) -> Ctx {
        let mut ctx = Ctx::new(
            self.site.clone(),
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(SystemClock),
            self.ss.clone(),
        );
        if mode == Mode::Bypass {
            cache::bypass(&mut ctx);
        }
        let user_type = if user == "Guest" {
            None
        } else {
            roles::user_type(&mut ctx, user).await.unwrap()
        };
        ctx.set_user(user, user_type);
        if mode == Mode::Bypass {
            cache::bypass(&mut ctx);
        } else {
            cache::clear(&mut ctx);
        }
        ctx
    }

    /// Hapus kunci cache permission lintas request milik site uji (prefix DB site ini saja).
    async fn flush(&self) {
        let c = &self.site.cache;
        c.delete(&["roles", "user_permissions"]).await.unwrap();
        c.delete_pattern("masked_fields::*").await.unwrap();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Cold,
    Warm,
    Bypass,
}

fn oracle() -> Vec<Json> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/perm_write.oracle.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Selisih yang terkumpul dan jumlah perbandingan (penjaga fixture kosong).
#[derive(Default)]
struct Diffs(Vec<String>, usize);

impl Diffs {
    fn eq(&mut self, what: impl std::fmt::Display, karat: &Json, oracle: &Json) {
        self.1 += 1;
        if serde_json::to_string(karat).unwrap() == serde_json::to_string(oracle).unwrap() {
            return;
        }
        self.0
            .push(format!("{what}\n  karat : {karat}\n  oracle: {oracle}"));
    }

    fn check(&mut self, what: impl std::fmt::Display, ok: bool) {
        if !ok {
            self.0.push(what.to_string());
        }
    }
}

fn s(v: &Json) -> &str {
    v.as_str().unwrap_or_default()
}

/// Nilai `as_dict()` (JSON `default=str`) sebagai [`Value`] Karat.
fn value(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Int(i64::from(*b)),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap()),
        },
        Json::String(t) => Value::Str(t.clone()),
        other => Value::Json(other.clone()),
    }
}

/// `Document` dari `as_dict()` oracle: field Table (menurut meta, termasuk Table MultiSelect) menjadi baris child.
async fn document(ctx: &mut Ctx, d: &Map<String, Json>) -> Document {
    let doctype = s(&d["doctype"]).to_owned();
    let meta: Arc<DocMeta> = karat_meta::get_meta(ctx, &doctype).await.unwrap();
    let tables: HashMap<String, String> = meta.table_doctypes(true).into_iter().collect();
    let mut doc = Document::new(doctype);
    for (k, v) in d {
        if k == "doctype" {
            continue;
        }
        if let Some(child_dt) = tables.get(k) {
            let mut rows = Vec::new();
            for row in v.as_array().cloned().unwrap_or_default() {
                let row = row.as_object().unwrap();
                let mut child = Document::new(child_dt.clone());
                for (rk, rv) in row {
                    if rk != "doctype" {
                        child.set(rk.clone(), value(rv));
                    }
                }
                rows.push(child);
            }
            doc.children.insert(k.clone(), rows);
            continue;
        }
        doc.set(k.clone(), value(v));
    }
    doc
}

/// Bentuk `as_user` generator untuk `Document.check_permission(ptype)`.
async fn check_outcome(ctx: &mut Ctx, doc: &Document, ptype: &str) -> Json {
    ctx.message_log.clear();
    ctx.flags.error_message = None;
    ctx.flags.disable_traceback = false;
    let r = karat_perm::check_permission(ctx, doc, ptype).await;
    let err = r
        .err()
        .map(|e| json!({"exc": e.exc.name(), "message": e.message}));
    let messages: Vec<Json> = ctx
        .message_log
        .iter()
        .map(|m| {
            let mut j = m.to_json();
            if let Json::Object(o) = &mut j {
                o.shift_remove("__frappe_exc_id");
            }
            j
        })
        .collect();
    let out = json!({
        "value": Json::Null,
        "err": err,
        "messages": messages,
        "error_message": ctx.flags.error_message.clone(),
        "disable_traceback": ctx.flags.disable_traceback,
    });
    ctx.message_log.clear();
    ctx.flags.error_message = None;
    ctx.flags.disable_traceback = false;
    out
}

/// `has`, `check`, dan `permlevel_write` satu dokumen untuk session user `ctx`.
async fn compare_doc(
    ctx: &mut Ctx,
    diffs: &mut Diffs,
    what: &str,
    doc: &Document,
    expected: &Json,
    ptypes: &[&str],
) {
    let user = ctx.user.clone();
    for pt in ptypes {
        let has = match karat_perm::has_permission(
            ctx,
            HasPerm::new(&doc.doctype, pt).doc(doc).user(&user).quiet(),
        )
        .await
        {
            Ok(b) => json!(b),
            Err(e) => json!({"exc": e.exc.name(), "message": e.message}),
        };
        diffs.eq(format!("{what} has {pt}"), &has, &expected["has"][*pt]);
        let check = check_outcome(ctx, doc, pt).await;
        diffs.eq(
            format!("{what} check {pt}"),
            &check,
            &expected["check"][*pt],
        );
    }
    let meta = karat_meta::get_meta(ctx, &doc.doctype).await.unwrap();
    let levels = match fields::doc_permlevel_access(ctx, doc, &meta, "write").await {
        Ok(v) => json!(v),
        Err(e) => json!({"exc": e.exc.name(), "message": e.message}),
    };
    diffs.eq(
        format!("{what} permlevel_write"),
        &levels,
        &expected["permlevel_write"],
    );
}

async fn check_user(
    env: &Env,
    u: &Json,
    docs: &HashMap<(String, String), Map<String, Json>>,
    mode: Mode,
    diffs: &mut Diffs,
) {
    let user = s(&u["user"]).to_owned();
    let tag = format!("[{mode:?}] {user}");
    let mut ctx = env.ctx(&user, mode).await;

    let roles = roles::get_roles(&mut ctx, &user).await.unwrap();
    diffs.eq(format!("{tag} roles"), &json!(*roles), &u["roles"]);
    let up = user_perm::get_user_permissions(&mut ctx, &user)
        .await
        .unwrap();
    diffs.eq(
        format!("{tag} user_permissions"),
        &up.to_json(),
        &u["user_permissions"],
    );

    for case in u["new"].as_array().unwrap() {
        let mut c = env.ctx(&user, mode).await;
        let doc = document(&mut c, case["doc"].as_object().unwrap()).await;
        let what = format!(
            "{tag} baru {} {}",
            s(&case["doctype"]),
            serde_json::to_string(&case["values"]).unwrap()
        );
        compare_doc(&mut c, diffs, &what, &doc, case, &["create", "write"]).await;
    }

    for case in u["existing"].as_array().unwrap() {
        let key = (s(&case["doctype"]).to_owned(), s(&case["name"]).to_owned());
        let mut c = env.ctx(&user, mode).await;
        let doc = document(&mut c, &docs[&key]).await;
        let what = format!("{tag} {} {}", key.0, key.1);
        compare_doc(
            &mut c,
            diffs,
            &what,
            &doc,
            case,
            &["write", "create", "submit", "cancel", "delete", "amend"],
        )
        .await;
    }
}

/// Kunci Redis `roles`/`user_permissions` user ini terisi (`Some`) atau kosong (`None`).
async fn cached(env: &Env, user: &str) -> (bool, bool) {
    let c = &env.site.cache;
    let roles = c.hget::<Json>("roles", user).await.unwrap().is_some();
    let up = c
        .hget::<Json>("user_permissions", user)
        .await
        .unwrap()
        .is_some();
    (roles, up)
}

#[tokio::test]
async fn permission_tulis_sama_dengan_oracle_di_tiga_mode_cache() {
    let Some(env) = Env::new().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let data = oracle();
    let docs: HashMap<(String, String), Map<String, Json>> = data[0]["docs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                (s(&d["doctype"]).to_owned(), s(&d["name"]).to_owned()),
                d["doc"].as_object().unwrap().clone(),
            )
        })
        .collect();
    let users = &data[1..];
    let mut diffs = Diffs::default();

    // Redis dingin lalu hangat: putaran pertama mengisi `roles`/`user_permissions` (kecuali Guest; Administrator
    // hanya `roles`), putaran kedua membacanya.
    env.flush().await;
    for u in users {
        check_user(&env, u, &docs, Mode::Cold, &mut diffs).await;
    }
    for u in users {
        let user = s(&u["user"]);
        let (roles, up) = cached(&env, user).await;
        let expect_up = user != "Administrator" && user != "Guest";
        diffs.check(
            format!(
                "{user}: Redis roles terisi = {roles}, harusnya {}",
                user != "Guest"
            ),
            roles == (user != "Guest"),
        );
        diffs.check(
            format!("{user}: Redis user_permissions terisi = {up}, harusnya {expect_up}"),
            up == expect_up,
        );
    }
    for u in users {
        check_user(&env, u, &docs, Mode::Warm, &mut diffs).await;
    }

    // bypass: baca di transaksi, Redis tidak diisi.
    env.flush().await;
    for u in users {
        check_user(&env, u, &docs, Mode::Bypass, &mut diffs).await;
    }
    for u in users {
        let user = s(&u["user"]);
        let (roles, up) = cached(&env, user).await;
        diffs.check(
            format!("{user}: bypass mengisi Redis (roles {roles}, user_permissions {up})"),
            !roles && !up,
        );
    }
    env.flush().await;

    // Per user per mode: roles, user_permissions, dokumen baru x (2 ptype x 2 + permlevel), dokumen snapshot x
    // (6 ptype x 2 + permlevel).
    let expected: usize = users
        .iter()
        .map(|u| {
            2 + u["new"].as_array().unwrap().len() * 5
                + u["existing"].as_array().unwrap().len() * 13
        })
        .sum::<usize>()
        * 3;
    eprintln!("{} perbandingan", diffs.1);
    assert!(
        users.len() == 6 && expected > 10_000,
        "fixture terlalu kecil: {expected}"
    );
    assert_eq!(diffs.1, expected, "jumlah perbandingan");
    if !diffs.0.is_empty() {
        let n = diffs.0.len();
        for d in diffs.0.iter().take(60) {
            eprintln!("{d}");
        }
        panic!("{n} selisih permission jalur tulis dengan oracle");
    }
}
