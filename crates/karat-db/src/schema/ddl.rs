//! The single door for DDL (M5-D10 b): `frappe/database/database.py:Database.sql_ddl` (471-478) = `commit()`, then the
//! DDL, without an explicit commit afterwards.
//!
//! `Database.commit` (1224-1244): `before_rollback`/`after_rollback` are reset, `before_commit.run()`, `COMMIT`,
//! `begin()` (`START TRANSACTION`), `value_cache.clear()`, then `after_commit` runs. Karat's counterpart:
//! [`karat_core::Tx::commit_and_chain`] (COMMIT, `value_cache` is cleared, the after-commit queue is ready and the
//! after-rollback queue is dropped), then [`karat_core::Ctx::flush_after_commit`] (invalidation, enqueue, realtime run
//! at that commit; an in-process `Job` stays at the end of the request, DEV-29). Karat has no `before_commit` queue.
//!
//! MariaDB DDL implicitly commits the open transaction. Upstream (mysqlclient `autocommit=False`) opens a new implicit
//! transaction at the next statement; the sqlx connection has `autocommit=1` with an explicit `BEGIN`, so after the
//! DDL (success or failure) `BEGIN` is sent again on the same connection so that later statements stay inside a
//! transaction that can be rolled back, like upstream. That `BEGIN` is not an upstream statement, so it is not
//! counted as a query and not recorded by [`karat_core::tx::TxEvent`]; the DDL is recorded as
//! `TxEvent::Statement { write: true }`.

use crate::DbError;
use karat_core::{Ctx, FrappeResult};
use sqlx::Executor;
use std::time::Instant;

/// `frappe.db.sql_ddl(query)`: commit (with after-commit), then the DDL in a new transaction without a commit
/// afterwards. A DDL error becomes a mysqlclient exception (`From<DbError>`).
pub async fn sql_ddl(ctx: &mut Ctx, sql: &str) -> FrappeResult<()> {
    sql_ddl_raw(ctx, sql).await.map_err(Into::into)
}

/// [`sql_ddl`] for a query from an app: exactly one statement, because it is sent through the prepared protocol. With
/// [`sql_ddl`], a write after a `;` runs between the DDL and the next `BEGIN`, so it is permanent at once; here MariaDB
/// rejects the whole text (1064) before it runs anything.
pub async fn sql_ddl_single(ctx: &mut Ctx, sql: &str) -> FrappeResult<()> {
    run(ctx, sql, true).await.map_err(Into::into)
}

/// [`sql_ddl`] with the raw DB error (`run_alter` can still read the MariaDB error number).
pub async fn sql_ddl_raw(ctx: &mut Ctx, sql: &str) -> Result<(), DbError> {
    run(ctx, sql, false).await
}

async fn run(ctx: &mut Ctx, sql: &str, single: bool) -> Result<(), DbError> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    let started = Instant::now();
    let text = sqlx::AssertSqlSafe(sql.to_owned());
    let conn = ctx.db.conn().await?;
    let res = if single {
        conn.execute(sqlx::query(text).persistent(false)).await
    } else {
        conn.execute(sqlx::raw_sql(text)).await
    };
    ctx.db.record_query(sql, started.elapsed(), true);
    crate::counter::note_query();
    // Implicit transaction after DDL (see the module docs).
    let reopen = ctx.db.conn().await?.execute(sqlx::raw_sql("BEGIN")).await;
    res?;
    crate::touched::note(sql, &[]);
    reopen?;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! Scanner for "no DDL outside `sql_ddl`" (done criterion of S12, plan section 3.2; M5-D10 b; G2B-2 review G2).
    //! Upstream counterpart: `frappe/database/database.py:Database.check_implicit_commit`
    //! (`IMPLICIT_COMMIT_QUERY_TYPES` `start`/`alter`/`drop`/`create`/`begin`/`truncate`), which rejects DDL in the
    //! middle of a transaction with writes.
    //!
    //! Rust sources are lexed per byte (code, nested `//`/`/* */` comments, string/char literals including raw
    //! `r#".."#` and byte `b".."`), then every item with `#[cfg(test)]` is dropped up to its `;` or closing brace (the
    //! brace counter only counts in code, not in strings/chars/comments). A shape of `#[cfg(test)]` that is not known
    //! fails the test (it is not dropped silently). The DDL patterns are matched against the code + string text of the
    //! whole file (DDL across lines, `\` continuations at the end of a line, `\n` inside strings, and `concat!` pieces
    //! are caught too). A line (the start of the match) that contains `sql_ddl(`/`sql_ddl_raw(` or the comment marker
    //! [`MARKER`] (DDL text assembled on another line and then run through `sql_ddl`) is allowed. The only crate that
    //! is exempt: `karat-difftest` (harness: `reset-db`, pristine clone, not the request path). `ALTER SCHEMA` (a
    //! synonym of `ALTER DATABASE`) has no pattern because it clashes with upstream's log text "Failed to alter schema
    //! using query" (`mariadb/schema.py:run_alter`); `CREATE`/`DROP SCHEMA` stay.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::path::{Path, PathBuf};

    /// Comment marker on a line that assembles DDL text for a `sql_ddl`/`sql_ddl_raw` on another line.
    const MARKER: &str = "ddl: via sql_ddl";

    /// Files whose DDL runs on their own connection outside Karat's `Tx` and the request pipeline. `karat restore` (S21
    /// M5; recorded in G3) and `karat drop-site` (S22 M5, `frappe/database/mariadb/setup_db.py:drop_user_and_database`)
    /// send it to the stdin of the `mariadb` client binary (`karat_cli::mariadb::run_sql`). `karat_db::manager` (S7a
    /// M6, `karat new-site`) uses a native sqlx connection of its own, as root or as the DB user of a site that has no
    /// tables yet. The upstream counterparts do not go through `Database.sql_ddl` either:
    /// `frappe/database/mariadb/setup_db.py:setup_database` (`DbManager.create_user`, `drop_database`,
    /// `create_database`, `grant_all_privileges` on the root connection) and `install_db` ->
    /// `frappe/database/mariadb/database.py:create_auth_table`, `create_global_search_table`,
    /// `create_user_settings_table`. These files are not scanned, but they must not run SQL through Karat's `Tx`
    /// ([`TX_CALLS`], checked by [`no_ddl_outside_sql_ddl`]).
    const CLIENT_DDL_FILES: [&str; 3] = [
        "karat-cli/src/restore.rs",
        "karat-cli/src/admin/drop_site.rs",
        "karat-db/src/manager.rs",
    ];

    /// SQL calls through `Tx` that are forbidden in [`CLIENT_DDL_FILES`], including their form from inside this crate.
    const TX_CALLS: [&str; 7] = [
        "karat_db::sql(",
        "karat_db::execute(",
        "crate::sql(",
        "crate::execute(",
        "super::sql(",
        "super::execute(",
        "sql_ddl",
    ];

    /// The [`TX_CALLS`] that the production code of `src` uses.
    fn tx_calls(src: &str) -> Result<Vec<&'static str>, String> {
        let text = production_text(src)?;
        Ok(TX_CALLS
            .into_iter()
            .filter(|call| text.contains(call))
            .collect())
    }

    /// Separator between DDL words: spaces/newlines, the escapes `\n`/`\r`/`\t` inside a string, a `\` continuation at
    /// the end of a line, and the boundary between string pieces `"..", ".."` (`concat!`).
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

    /// Length of the raw string that starts at `i` (`r"`, `r#"`, `br#"`, `cr"`), or None.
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

    /// Class of every byte of `src`.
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
                // Char literal (`'a'`, `'\''`, `'{'`, `'é'`) or lifetime/label (`'a`, `'static`).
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

    /// Start of an item that may have `#[cfg(test)]` (after other attributes and spaces).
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

    /// Scan text: code and strings as they are; comments and items with `#[cfg(test)]` are replaced by spaces (newlines
    /// are kept so that line numbers stay the same). An error for a shape of `#[cfg(test)]` that is not known.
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
            // Skip spaces, comments, and other attributes up to the head of the item.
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
                return Err(format!("line {line}: unknown #[cfg(test)] form: {head:?}"));
            }
            // End of the item: `;` or the closing brace at () [] depth zero, only in code.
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
                return Err(format!("line {line}: #[cfg(test)] item without an end"));
            };
            let end = end.min(b.len());
            for x in &mut blank[start..end] {
                *x = true;
            }
            i = end;
        }
        // One source byte = one ASCII character (non-ASCII bytes are never part of a pattern), so offsets and line
        // numbers stay the same as in the source.
        Ok(b.iter()
            .zip(&blank)
            .map(|(&c, &bl)| match c {
                b'\n' => '\n',
                _ if bl || !c.is_ascii() => ' ',
                _ => c as char,
            })
            .collect())
    }

    /// DDL matches in the production code of `src` (file `rel`) that do not go through `sql_ddl`.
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

    /// Done criterion of S12 (plan section 3.2, M5-D10 b): no DDL in the production code `crates/*/src/**/*.rs` outside
    /// `sql_ddl`, including code after the first `#[cfg(test)]` and the `karat_db::schema` module (see the module
    /// docs).
    #[test]
    fn no_ddl_outside_sql_ddl() {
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
        assert!(files.len() > 100, "the scanner found {} files", files.len());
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
                for bad in tx_calls(&src).unwrap() {
                    hits.push(format!(
                        "{rel}: DDL file with its own connection uses {bad} (Karat Tx)"
                    ));
                }
                continue;
            }
            match scan(&rel, &src, &pat) {
                Ok(h) => hits.extend(h),
                Err(e) => errors.push(e),
            }
        }
        assert!(
            errors.is_empty(),
            "the scanner failed:\n{}",
            errors.join("\n")
        );
        assert!(hits.is_empty(), "DDL outside sql_ddl:\n{}", hits.join("\n"));
    }

    /// Negative test of [`TX_CALLS`]: every form is caught in production code, not in comments or test modules.
    #[test]
    fn tx_calls_in_client_files() {
        for call in TX_CALLS {
            let src = format!("fn f() {{ {call}tx, \"SELECT 1\", &[]); }}\n");
            assert_eq!(tx_calls(&src).unwrap(), [call], "{src}");
            assert!(
                tx_calls(&format!("// {call}\nfn f() {{}}\n"))
                    .unwrap()
                    .is_empty()
            );
            let test = format!("#[cfg(test)]\nmod tests {{ fn f() {{ {call} }} }}\n");
            assert!(tx_calls(&test).unwrap().is_empty(), "{test}");
        }
    }

    /// Negative test (G2B-2): the patterns catch the DDL forms that used to get through, and ordinary words are not
    /// caught.
    #[test]
    fn ddl_pattern_catches() {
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

    /// Negative test (G2B-2): production code after a `#[cfg(test)]` item is still scanned; the content of test items,
    /// comments, and lines through `sql_ddl`/the marker are not reported; braces in strings/chars/comments do not
    /// confuse the counter.
    #[test]
    fn scanner_sees_code_after_cfg_test() {
        let pat = ddl_pattern();
        let src = r####"
pub fn a() { sql("ALTER TABLE `tabA` ADD `x` int"); }
// ALTER TABLE in a comment
/// DROP TABLE in a doc
/* CREATE TABLE in /* a nested block */ comment */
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
    let parts = format!("DROP INDEX `{}`", k); // ddl: via sql_ddl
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
        assert!(scan("y.rs", unknown, &pat).unwrap_err().contains("unknown"));
    }
}
