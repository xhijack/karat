//! Uji korpus emas markdown2 2.5.5 dan `frappe.utils.markdown` (FR-DESK-7, S-DESK-09, docs/m5/plan.md bagian 3.2 S19).
//!
//! `tests/data/markdown2_corpus.jsonl` dibangkitkan `oracle/scripts/gen_markdown2_corpus.py` di container sekali
//! pakai dari image oracle (fungsi murni, tanpa DB). Setiap kasus:
//!
//! - `stored`: isi tersimpan `Comment.validate` (`sanitize_html(always_sanitize=True, disallowed_tags=[form, input,
//!   button])`) sama dengan Karat;
//! - `md`: `md_to_html(text)` Karat sama persis, atau ditolak `Unsupported` (D-4 S-DESK-09);
//! - `docinfo`: `frappe.utils.markdown(stored)` Karat sama persis, atau ditolak `Unsupported`.
//!
//! Kasus riset timeline.md 2.5 dan isi fixture v5 yang berada di dalam subset wajib lulus (bukan ditolak), dan subset
//! wajib mencakup sebagian besar kasus supaya penolakan tidak menjadi jalan pintas.

use super::{MarkdownError, markdown, md_to_html};
use crate::html::{COMMENT_DISALLOWED_TAGS, DisallowedTags, SanitizeOpts, sanitize_html_with};
use serde_json::Value as Json;

fn corpus() -> Vec<Json> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/markdown2_corpus.jsonl");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Kasus yang wajib di dalam subset jalur docinfo (timeline.md 2.5, fixture v5 `kt5-cmt-markdown`/
/// `kt5-cmt-published`). Penanda `<!-- markdown -->` di teks tanpa tag (`teks <!-- markdown --> lagi`) memasukkan
/// komentar HTML ke markdown2, jadi D-4.
const MUST_PASS: &[&str] = &[
    "halo",
    "halo dunia\nbaris dua",
    "a\n\nb",
    "a  \nb",
    "*miring* **tebal** `kode`",
    "# judul",
    "- satu\n- dua",
    "x_y_z dan snake_case",
    "a < b & c",
    "http://example.com",
    "<p>sudah html</p>",
    "",
    "a\tb",
    "baris1\r\nbaris2",
    "<b>x</b> *y*",
    "## Judul komentar\n\nParagraf *miring* dan **tebal**.\n\n- butir satu\n- butir dua",
    "Komentar terbit kt5",
    // Teks polos yang tidak boleh D-4 (G3-fix-u, K-M5-48): kurung siku tanpa tautan, backslash bukan escape, `|`
    // tanpa baris pemisah, indentasi (blok kode), hr, setext, daftar longgar.
    "Lihat lampiran [1] atau C:\\data",
    "[1]",
    "[ ]",
    "[ ] tugas",
    "a [b] c",
    "[a][b]",
    "[[x]]",
    "teks [catatan] dan (kurung)",
    "![bukan gambar]",
    "C:\\data",
    "C:\\Users\\nama\\file.txt",
    "akhir \\",
    "\\\\",
    "C:\\data\\*.txt",
    "a | b",
    "a | b\nc | d",
    "x || y",
    "a | b\n\n---",
    "    kode",
    "    kode\n    lagi",
    "teks\n\n    kode\n\nteks",
    "teks\n    lanjut",
    "  dua spasi",
    "\tkode tab",
    "    kode\n  kurang",
    "    [1] C:\\data a | b",
    "----------",
    "_ _ _",
    "a\n***",
    "* * *\n\nteks",
    "judul\n===",
    "a\nb\n---",
    "- a\n\n- b\n\n- c",
    "1. a\n\n2. b",
    "- a\n- b\n\n- c",
    "- a\n\n\n- b",
    "- a\n\n- b\n\nparagraf",
];

#[test]
fn korpus_markdown2() {
    let cases = corpus();
    assert!(cases.len() >= 150, "korpus {} kasus (< 150)", cases.len());
    let mut md_ok = 0;
    let mut doc_ok = 0;
    let mut failures = Vec::new();
    for c in &cases {
        let text = c["text"].as_str().unwrap();
        let stored = c["stored"].as_str().unwrap();
        let karat_stored = sanitize_html_with(
            text,
            SanitizeOpts {
                always_sanitize: true,
                disallowed_tags: Some(DisallowedTags::Tags(COMMENT_DISALLOWED_TAGS)),
            },
        )
        .unwrap();
        if karat_stored != stored {
            failures.push(format!(
                "stored {text:?}: karat {karat_stored:?} oracle {stored:?}"
            ));
        }
        match (md_to_html(text), &c["md"]) {
            (Ok(out), Json::String(want)) if out == *want => md_ok += 1,
            (Ok(out), want) => failures.push(format!("md {text:?}: karat {out:?} oracle {want}")),
            // Jalur `md_to_html` mentah: `<`/`>` mentah tidak pernah sampai ke markdown2 lewat docinfo (isi tersimpan
            // sudah di-escape `sanitize_html`, teks ber-tag tidak lewat markdown2).
            (Err(MarkdownError::Unsupported(_)), _)
                if !MUST_PASS.contains(&text) || text.contains(['<', '>']) => {}
            (Err(e), _) => failures.push(format!("md {text:?}: {e}")),
        }
        match (markdown(Some(stored)), &c["docinfo"]) {
            (Ok(out), Json::String(want)) if out == *want => doc_ok += 1,
            (Ok(out), want) => {
                failures.push(format!("docinfo {stored:?}: karat {out:?} oracle {want}"))
            }
            (Err(MarkdownError::Unsupported(_)), _) if !MUST_PASS.contains(&text) => {}
            (Err(e), _) => failures.push(format!("docinfo {stored:?}: {e}")),
        }
    }
    eprintln!(
        "korpus markdown2: {} kasus, md_to_html cocok {md_ok}, frappe.utils.markdown cocok {doc_ok}, sisanya D-4",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "{} beda:\n{}",
        failures.len(),
        failures.join("\n")
    );
    // Subset tidak boleh menyusut menjadi penolakan massal.
    assert!(
        md_ok * 2 >= cases.len(),
        "md_to_html hanya cocok {md_ok} dari {}",
        cases.len()
    );
    assert!(
        doc_ok * 2 >= cases.len(),
        "markdown hanya cocok {doc_ok} dari {}",
        cases.len()
    );
}

/// Korpus acak tambahan di luar repo (`KARAT_MD2_CORPUS_EXTRA=<jsonl>`, dibangkitkan generator yang sama dengan
/// seed dan jumlah lain di container sekali pakai): hanya memeriksa bahwa keluaran Karat sama atau D-4, tanpa batas
/// rasio. Dijalankan manual (`cargo test -p karat-core --lib korpus_markdown2_tambahan -- --ignored`).
#[test]
#[ignore = "butuh KARAT_MD2_CORPUS_EXTRA"]
fn korpus_markdown2_tambahan() {
    let Ok(path) = std::env::var("KARAT_MD2_CORPUS_EXTRA") else {
        return;
    };
    let mut failures = Vec::new();
    let (mut n, mut md_ok, mut doc_ok) = (0, 0, 0);
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let c: Json = serde_json::from_str(line).unwrap();
        n += 1;
        let text = c["text"].as_str().unwrap();
        let stored = c["stored"].as_str().unwrap();
        match (md_to_html(text), &c["md"]) {
            (Ok(out), Json::String(want)) if out == *want => md_ok += 1,
            (Ok(out), want) => failures.push(format!("md {text:?}: karat {out:?} oracle {want}")),
            (Err(_), _) => {}
        }
        match (markdown(Some(stored)), &c["docinfo"]) {
            (Ok(out), Json::String(want)) if out == *want => doc_ok += 1,
            (Ok(out), want) => {
                failures.push(format!("docinfo {stored:?}: karat {out:?} oracle {want}"))
            }
            (Err(_), _) => {}
        }
    }
    eprintln!("korpus tambahan: {n} kasus, md cocok {md_ok}, docinfo cocok {doc_ok}");
    assert!(
        failures.is_empty(),
        "{} beda:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
