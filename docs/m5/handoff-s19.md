# Serah terima M5 tahap S19 (gelombang 3): Timeline II (Comment penuh, mention, markdown2, docinfo, Tag, Like)

S19 mengerjakan Timeline II M5 ([plan.md](plan.md) bagian 3.2 S19, M5-D13, M5-D2 butir 4, K-M5-8 R0B-1, A3, U5 K2
DEV-50, U5 K8 tiru, U8 a, E-22, K-M5-35, FR-DESK-7): controller Comment `Ported` penuh
(`frappe/core/doctype/comment/comment.py`), `extract_mentions` di atas port BeautifulSoup yang dipindah ke
`karat_core::html::soup`, subset markdown2 2.5.5 (`karat-core/src/markdown/`, S-DESK-09), docinfo (S-DOC-10 bagian
gelombang 3), Tag (`frappe/desk/doctype/tag/tag.py`, DEV-50), Like (`frappe/desk/like.py`), `get_next`, baca
notifikasi (`mark_as_read`, `mark_all_as_read`, `trigger_indicator_hide`, `set_seen_value`),
`get_names_for_mentions`, `get_events` (R0B-1), serta spec acceptance 4 `e2e/tests/desk-timeline.spec.ts` dan
`desk-timeline-two.spec.ts`. Port 19319 (proses kedua 19419), DB `karat_m5s19` (OE `karat_m5s19_oe`), OE
19719/19819/19919.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff (bagian Progres) | selesai | 070181e |
| Subset markdown2 2.5.5 dan `frappe.utils.markdown` (`crates/karat-core/src/markdown/`: paragraf, hard break, judul ATX + `header-ids`, daftar rapat, code span, `&`, emphasis GFM port penuh `GFMItalicAndBoldProcessor`; di luar subset `MarkdownError::Unsupported` -> D-4 S-DESK-09), generator `oracle/scripts/gen_markdown2_corpus.py` (container sekali pakai image oracle), korpus 348 kasus `crates/karat-core/tests/data/markdown2_corpus.jsonl`: `md_to_html` cocok 249, `frappe.utils.markdown` atas isi tersimpan cocok 270, 0 beda, sisanya D-4 (uji `markdown::corpus_tests`) | selesai | f600e7d |
| Baris registri S-DESK-09 (`docs/stubs.md`) | selesai | c703cc8 |
| Port BeautifulSoup dipindah dari `karat-desk/src/www/env.rs` ke `karat_core::html::soup` (golden ikut pindah), API baru `find_all_class` untuk `extract_mentions` (golden bs4 4.13.5 oracle: token `\S+` termasuk `\x1c`/NBSP, atribut ganda nilai terakhir), perbaikan pemecah atribut multi-nilai ke `str.isspace` Python (`\x1c`..`\x1f`, kasus golden baru) | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

Diisi selama tahap.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

Diisi selama tahap.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
