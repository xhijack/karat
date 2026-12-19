//! Satu pintu DDL (M5-D10 b): `frappe/database/database.py:Database.sql_ddl` (471-478) = `commit()` lalu DDL, tanpa
//! commit eksplisit sesudahnya.
//!
//! `Database.commit` (1224-1244): `before_rollback`/`after_rollback` di-reset, `before_commit.run()`, `COMMIT`,
//! `begin()` (`START TRANSACTION`), `value_cache.clear()`, lalu `after_commit` dijalankan. Padanan Karat:
//! [`karat_core::Tx::commit_and_chain`] (COMMIT, `value_cache` dikosongkan, antrean after-commit siap dan antrean
//! after-rollback dibuang) lalu [`karat_core::Ctx::flush_after_commit`] (invalidasi, enqueue, realtime dijalankan saat
//! commit itu; `Job` in-process tetap di akhir request, DEV-29). Karat tidak punya antrean `before_commit`.
//!
//! DDL MariaDB meng-commit implisit transaksi yang terbuka. Upstream (mysqlclient `autocommit=False`) membuka
//! transaksi implisit baru pada statement berikutnya; koneksi sqlx ber-`autocommit=1` dengan `BEGIN` eksplisit, jadi
//! sesudah DDL (berhasil maupun gagal) `BEGIN` dikirim lagi di koneksi yang sama supaya statement sesudahnya tetap di
//! dalam transaksi yang bisa di-rollback, seperti upstream. `BEGIN` itu bukan statement upstream, jadi tidak
//! dihitung sebagai query dan tidak direkam [`karat_core::tx::TxEvent`]; DDL-nya direkam sebagai
//! `TxEvent::Statement { write: true }`.

use crate::DbError;
use karat_core::{Ctx, FrappeResult};
use sqlx::Executor;
use std::time::Instant;

/// `frappe.db.sql_ddl(query)`: commit (dengan after-commit), lalu DDL di transaksi baru tanpa commit sesudahnya.
/// Galat DDL menjadi exception mysqlclient (`From<DbError>`).
pub async fn sql_ddl(ctx: &mut Ctx, sql: &str) -> FrappeResult<()> {
    sql_ddl_raw(ctx, sql).await.map_err(Into::into)
}

/// [`sql_ddl`] dengan galat DB mentah (nomor error MariaDB tetap terbaca untuk `run_alter`).
pub async fn sql_ddl_raw(ctx: &mut Ctx, sql: &str) -> Result<(), DbError> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    let started = Instant::now();
    let res = ctx
        .db
        .conn()
        .await?
        .execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned())))
        .await;
    ctx.db.record_query(sql, started.elapsed(), true);
    crate::counter::note_query();
    // Transaksi implisit sesudah DDL (lihat dok modul).
    let reopen = ctx.db.conn().await?.execute(sqlx::raw_sql("BEGIN")).await;
    res?;
    reopen?;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! Pemindai "tidak ada DDL di luar `sql_ddl`" (syarat selesai S12, plan bagian 3.2; M5-D10 b; G2B-2 review G2).
    //! Padanan upstream: `frappe/database/database.py:Database.check_implicit_commit` (`IMPLICIT_COMMIT_QUERY_TYPES`
    //! `start`/`alter`/`drop`/`create`/`begin`/`truncate`) yang menolak DDL di tengah transaksi bertulisan.
    //!
    //! Sumber Rust dileksikal per byte (kode, komentar `//`/`/* */` bersarang, literal string/char termasuk raw
    //! `r#".."#` dan byte `b".."`), lalu setiap item ber-`#[cfg(test)]` dibuang sampai `;` atau kurung kurawal
    //! penutupnya (penghitung kurung kurawal hanya di kode, bukan di string/char/komentar). Bentuk `#[cfg(test)]` yang
    //! tidak dikenal menggagalkan uji (bukan dibuang diam-diam). Pola DDL dicocokkan atas teks kode + string di seluruh
    //! berkas (DDL lintas baris, sambungan `\` di akhir baris, `\n` di dalam string, dan potongan `concat!` ikut
    //! tertangkap). Baris (awal cocokan) yang memuat `sql_ddl(`/`sql_ddl_raw(` atau penanda komentar
    //! [`MARKER`] (teks DDL yang disusun di baris lain lalu dijalankan lewat `sql_ddl`) diizinkan. Satu-satunya crate
    //! yang dikecualikan: `karat-difftest` (harness: `reset-db`, klona pristine, bukan jalur request). `ALTER SCHEMA`
    //! (sinonim `ALTER DATABASE`) tidak dipola karena bentrok dengan teks log upstream "Failed to alter schema using
    //! query" (`mariadb/schema.py:run_alter`); `CREATE`/`DROP SCHEMA` tetap.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::path::{Path, PathBuf};

    /// Penanda komentar di baris yang menyusun teks DDL untuk `sql_ddl`/`sql_ddl_raw` di baris lain.
    const MARKER: &str = "ddl: lewat sql_ddl";

    /// Berkas yang DDL-nya dikirim ke biner klien `mariadb` (stdin, `karat_cli::mariadb::run_sql`) sebagai root, di
    /// luar `Tx` Karat dan pipeline request: `karat restore` (S21 M5; dicatat G3) dan `karat drop-site` (S22 M5,
    /// `frappe/database/mariadb/setup_db.py:drop_user_and_database` di koneksi root). Padanan upstream juga tidak lewat
    /// `Database.sql_ddl`: `frappe/database/mariadb/setup_db.py:setup_database` (`DbManager.create_user`,
    /// `drop_database`, `create_database`, `grant_all_privileges` di koneksi root) dan `install_db` ->
    /// `frappe/database/mariadb/database.py:create_auth_table`, `create_global_search_table`,
    /// `create_user_settings_table`. Berkas ini tidak dipindai, tetapi tidak boleh menjalankan SQL tulis atau DDL lewat
    /// `Tx` Karat (dicek [`tidak_ada_ddl_di_luar_sql_ddl`]: tanpa `karat_db::sql`, `karat_db::execute`, `sql_ddl`).
    const CLIENT_DDL_FILES: [&str; 2] = [
        "karat-cli/src/restore.rs",
        "karat-cli/src/admin/drop_site.rs",
    ];

    /// Pemisah antarkata DDL: spasi/baris baru, escape `\n`/`\r`/`\t` di dalam string, sambungan `\` di akhir baris,
    /// dan batas potongan string `"..", ".."` (`concat!`).
    const SEP: &str = r#"(?:\s|\\[nrt]|\\|"\s*,\s*")+"#;

    fn ddl_pattern() -> regex::Regex {
        let s = SEP;
        let pat = [
            format!(
                r"\bcreate{s}(?:or{s}replace{s})?(?:(?:unique|fulltext|spatial|temporary){s})?(?:table|index|sequence|database|schema|view|user|role|trigger|procedure|function|event|server)\b"
            ),
            format!(
                r"\balter{s}(?:(?:online|ignore){s})*(?:table|database|sequence|view|user|event|function|procedure|server)\b"
            ),
            format!(
                r"\bdrop{s}(?:temporary{s})?(?:table|tables|index|sequence|database|schema|view|user|role|trigger|procedure|function|event|server|column)\b"
            ),
            format!(r"\brename{s}(?:table|column|user|index)\b"),
            format!(r"\btruncate{s}(?:table{s})?[`\w{{]"),
            format!(
                r"\b(?:optimize|analyze|repair){s}(?:(?:no_write_to_binlog|local){s})?tables?\b"
            ),
            format!(r"\b(?:un)?lock{s}tables?\b"),
        ]
        .join("|");
        regex::Regex::new(&format!("(?i){pat}")).unwrap()
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Class {
        Code,
        Comment,
        Str,
    }

    fn is_ident(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    /// Panjang raw string yang mulai di `i` (`r"`, `r#"`, `br#"`, `cr"`), atau None.
    fn raw_string_len(b: &[u8], i: usize) -> Option<usize> {
        if i > 0 && is_ident(b[i - 1]) {
            return None;
        }
        let mut j = i;
        if matches!(b.get(j), Some(b'b' | b'c')) {
            j += 1;
        }
        if b.get(j) != Some(&b'r') {
            return None;
        }
        j += 1;
        let hashes = b[j..].iter().take_while(|&&c| c == b'#').count();
        j += hashes;
        if b.get(j) != Some(&b'"') {
            return None;
        }
        j += 1;
        while j < b.len() {
            if b[j] == b'"'
                && b[j + 1..]
                    .iter()
                    .take(hashes)
                    .filter(|&&c| c == b'#')
                    .count()
                    == hashes
            {
                return Some(j + 1 + hashes - i);
            }
            j += 1;
        }
        Some(b.len() - i)
    }

    /// Kelas setiap byte `src`.
    fn classify(src: &str) -> Vec<Class> {
        let b = src.as_bytes();
        let mut out = vec![Class::Code; b.len()];
        let mut i = 0;
        let mark = |out: &mut Vec<Class>, from: usize, to: usize, c: Class| {
            for x in &mut out[from..to.min(b.len())] {
                *x = c;
            }
        };
        while i < b.len() {
            if b[i..].starts_with(b"//") {
                let end = b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |p| i + p);
                mark(&mut out, i, end, Class::Comment);
                i = end;
            } else if b[i..].starts_with(b"/*") {
                let (mut j, mut depth) = (i + 2, 1usize);
                while j < b.len() && depth > 0 {
                    if b[j..].starts_with(b"/*") {
                        depth += 1;
                        j += 2;
                    } else if b[j..].starts_with(b"*/") {
                        depth -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                mark(&mut out, i, j, Class::Comment);
                i = j;
            } else if let Some(n) = raw_string_len(b, i) {
                mark(&mut out, i, i + n, Class::Str);
                i += n;
            } else if b[i] == b'"' {
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                mark(&mut out, i, j + 1, Class::Str);
                i = j + 1;
            } else if b[i] == b'\'' {
                // Literal char (`'a'`, `'\''`, `'{'`, `'é'`) atau lifetime/label (`'a`, `'static`).
                let end = if b.get(i + 1) == Some(&b'\\') {
                    b[i + 2..]
                        .iter()
                        .position(|&c| c == b'\'')
                        .map(|p| i + 2 + p + 1)
                } else {
                    let ch_len = src[i + 1..].chars().next().map_or(1, char::len_utf8);
                    (b.get(i + 1 + ch_len) == Some(&b'\'')).then_some(i + 2 + ch_len)
                };
                match end {
                    Some(e) => {
                        mark(&mut out, i, e, Class::Str);
                        i = e;
                    }
                    None => i += 1,
                }
            } else {
                i += 1;
            }
        }
        out
    }

    /// Awal item yang boleh diberi `#[cfg(test)]` (sesudah atribut lain dan spasi).
    const ITEM_HEADS: [&str; 16] = [
        "mod ",
        "fn ",
        "pub ",
        "pub(",
        "use ",
        "impl ",
        "impl<",
        "struct ",
        "enum ",
        "const ",
        "static ",
        "async ",
        "type ",
        "trait ",
        "let ",
        "macro_rules!",
    ];

    /// Teks pindaian: kode dan string apa adanya; komentar dan item ber-`#[cfg(test)]` diganti spasi (baris baru
    /// dipertahankan supaya nomor baris tetap). Galat untuk bentuk `#[cfg(test)]` yang tidak dikenal.
    fn production_text(src: &str) -> Result<String, String> {
        let b = src.as_bytes();
        let class = classify(src);
        let mut blank = vec![false; b.len()];
        for (i, c) in class.iter().enumerate() {
            blank[i] = *c == Class::Comment;
        }
        let attr = b"#[cfg(test)]";
        let mut i = 0;
        while let Some(p) = src[i..].find("#[cfg(test)]") {
            let start = i + p;
            if class[start..start + attr.len()]
                .iter()
                .any(|c| *c != Class::Code)
            {
                i = start + attr.len();
                continue;
            }
            // Lewati spasi, komentar, dan atribut lain sampai kepala item.
            let mut j = start + attr.len();
            loop {
                while j < b.len() && (b[j].is_ascii_whitespace() || class[j] == Class::Comment) {
                    j += 1;
                }
                if b[j..].starts_with(b"#[") {
                    let mut depth = 0i32;
                    while j < b.len() {
                        if class[j] == Class::Code {
                            match b[j] {
                                b'[' => depth += 1,
                                b']' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        j += 1;
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        j += 1;
                    }
                    continue;
                }
                break;
            }
            if !ITEM_HEADS.iter().any(|h| src[j..].starts_with(h)) {
                let line = src[..start].matches('\n').count() + 1;
                let head: String = src[j..].chars().take(40).collect();
                return Err(format!(
                    "baris {line}: bentuk #[cfg(test)] tidak dikenal: {head:?}"
                ));
            }
            // Ujung item: `;` atau kurung kurawal penutup pada kedalaman () [] nol, hanya di kode.
            let (mut paren, mut end) = (0i32, None);
            while j < b.len() {
                if class[j] == Class::Code {
                    match b[j] {
                        b'(' | b'[' => paren += 1,
                        b')' | b']' => paren -= 1,
                        b';' if paren == 0 => {
                            end = Some(j + 1);
                            break;
                        }
                        b'{' if paren == 0 => {
                            let mut depth = 0i32;
                            while j < b.len() {
                                if class[j] == Class::Code {
                                    match b[j] {
                                        b'{' => depth += 1,
                                        b'}' => {
                                            depth -= 1;
                                            if depth == 0 {
                                                break;
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                j += 1;
                            }
                            end = Some(j + 1);
                            break;
                        }
                        _ => {}
                    }
                }
                j += 1;
            }
            let Some(end) = end else {
                let line = src[..start].matches('\n').count() + 1;
                return Err(format!("baris {line}: item #[cfg(test)] tanpa ujung"));
            };
            let end = end.min(b.len());
            for x in &mut blank[start..end] {
                *x = true;
            }
            i = end;
        }
        // Satu byte sumber = satu karakter ASCII (byte non-ASCII tidak pernah bagian pola), jadi offset dan nomor baris
        // tetap sama dengan sumber.
        Ok(b.iter()
            .zip(&blank)
            .map(|(&c, &bl)| match c {
                b'\n' => '\n',
                _ if bl || !c.is_ascii() => ' ',
                _ => c as char,
            })
            .collect())
    }

    /// Cocokan DDL di kode produksi `src` (berkas `rel`) yang tidak lewat `sql_ddl`.
    fn scan(rel: &str, src: &str, pat: &regex::Regex) -> Result<Vec<String>, String> {
        let text = production_text(src).map_err(|e| format!("{rel}: {e}"))?;
        let lines: Vec<&str> = src.lines().collect();
        let mut hits = Vec::new();
        for m in pat.find_iter(&text) {
            let n = text[..m.start()].matches('\n').count();
            let line = lines.get(n).copied().unwrap_or_default();
            if line.contains("sql_ddl(") || line.contains("sql_ddl_raw(") || line.contains(MARKER) {
                continue;
            }
            hits.push(format!("{rel}:{}: {}", n + 1, line.trim()));
        }
        Ok(hits)
    }

    fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rs_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Syarat selesai S12 (plan bagian 3.2, M5-D10 b): tidak ada DDL di kode produksi `crates/*/src/**/*.rs` di luar
    /// `sql_ddl`, termasuk kode sesudah `#[cfg(test)]` pertama dan modul `karat_db::schema` (lihat dok modul).
    #[test]
    fn tidak_ada_ddl_di_luar_sql_ddl() {
        let pat = ddl_pattern();
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&crates).unwrap() {
            let dir = entry.unwrap().path();
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            if name == "karat-difftest" || !dir.join("src").is_dir() {
                continue;
            }
            rs_files(&dir.join("src"), &mut files);
        }
        assert!(
            files.len() > 100,
            "pemindai menemukan {} berkas",
            files.len()
        );
        let mut hits = Vec::new();
        let mut errors = Vec::new();
        for f in files {
            let rel = f
                .strip_prefix(&crates)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let src = std::fs::read_to_string(&f).unwrap();
            if CLIENT_DDL_FILES.contains(&rel.as_str()) {
                let text = production_text(&src).unwrap();
                for bad in ["karat_db::sql(", "karat_db::execute(", "sql_ddl"] {
                    if text.contains(bad) {
                        hits.push(format!(
                            "{rel}: berkas DDL klien mariadb memakai {bad} (Tx Karat)"
                        ));
                    }
                }
                continue;
            }
            match scan(&rel, &src, &pat) {
                Ok(h) => hits.extend(h),
                Err(e) => errors.push(e),
            }
        }
        assert!(errors.is_empty(), "pemindai gagal:\n{}", errors.join("\n"));
        assert!(hits.is_empty(), "DDL di luar sql_ddl:\n{}", hits.join("\n"));
    }

    /// Uji negatif (G2B-2): pola menangkap bentuk DDL yang dulu lolos, dan kata biasa tidak tertangkap.
    #[test]
    fn pola_ddl_menangkap() {
        let pat = ddl_pattern();
        for line in [
            r#"sql(tx, "ALTER TABLE `tabX` ADD COLUMN `y` int")"#,
            r#"format!("create table if not exists x (id int)")"#,
            r#""truncate `tabError Log`""#,
            r#""DROP INDEX `a` ON t" ; "drop  table x""#,
            r#""CREATE UNIQUE INDEX u ON t (a)""#,
            r#""create fulltext index f on t (a)""#,
            r#""create or replace table t (a int)""#,
            r#""CREATE TEMPORARY TABLE t (a int)""#,
            r#""OPTIMIZE TABLE `tabX`""#,
            r#""analyze no_write_to_binlog table t""#,
            r#""truncate tabX""#,
            r#""TRUNCATE TABLE tabX""#,
            r#"format!("truncate {table}")"#,
            r#""LOCK TABLES `tabX` WRITE""#,
            r#""alter ignore table t add unique (a)""#,
            r#""ALTER ONLINE TABLE t ADD COLUMN b int""#,
            r#""rename table a to b""#,
            r#""ALTER\n TABLE t""#,
            "\"ALTER \\\n    TABLE t\"",
            r#"concat!("ALTER ", "TABLE t")"#,
            "\"CREATE\n    TABLE t\"",
        ] {
            assert!(pat.is_match(line), "{line}");
        }
        for line in [
            "cause truncation of data",
            "s.truncate(5)",
            "v.truncate(n);",
            "fn alter_primary_key(&self)",
            "\"can create a table later\"",
            "drop(ctx)",
            "lock.tables",
        ] {
            assert!(!pat.is_match(line), "{line}");
        }
    }

    /// Uji negatif (G2B-2): kode produksi sesudah item `#[cfg(test)]` tetap dipindai; isi item uji, komentar, dan
    /// baris lewat `sql_ddl`/penanda tidak dilaporkan; kurung kurawal di string/char/komentar tidak mengacaukan
    /// penghitung.
    #[test]
    fn pemindai_melihat_kode_sesudah_cfg_test() {
        let pat = ddl_pattern();
        let src = r####"
pub fn a() { sql("ALTER TABLE `tabA` ADD `x` int"); }
// ALTER TABLE di komentar
/// DROP TABLE di dok
/* CREATE TABLE di /* blok bersarang */ komentar */
#[cfg(test)]
mod tests {
    fn t() { let s = "}"; let c = '}'; let r = r#"}"#; sql("ALTER TABLE uji"); }
    // }
    #[test]
    fn u() { sql("LOCK TABLES t WRITE"); }
}
pub fn b() { sql("CREATE UNIQUE INDEX u ON t (a)"); }
#[cfg(test)]
pub fn from_pairs() -> Self { let b = '{'; sql("DROP TABLE uji"); Self }
async fn c() { sql("truncate tabX"); }
#[cfg(test)]
use std::collections::HashMap;
fn d() {
    let q = "ALTER
        TABLE t";
    sql_ddl(ctx, "truncate `tabError Log`");
    let parts = format!("DROP INDEX `{}`", k); // ddl: lewat sql_ddl
    let e = "x\"y"; let f = r#"OPTIMIZE TABLE t"#;
    s.truncate(5);
}
#[cfg(test)]
#[allow(dead_code)]
const X: [u8; 2] = [1, 2];
fn e() { sql("alter online table t add b int"); }
"####;
        let hits = scan("x.rs", src, &pat).unwrap();
        let lines: Vec<usize> = hits
            .iter()
            .map(|h| h.split(':').nth(1).unwrap().parse().unwrap())
            .collect();
        assert_eq!(lines, [2, 13, 16, 20, 24, 30], "{hits:#?}");

        let unknown = "#[cfg(test)]\nSome(x) => 1,\nfn f() {}";
        assert!(
            scan("y.rs", unknown, &pat)
                .unwrap_err()
                .contains("tidak dikenal")
        );
    }
}
