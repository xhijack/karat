//! Pencarian Link Desk (FR-DESK-5, tahap S8 M4): `frappe/desk/search.py` dan `frappe/client.py:validate_link_and_fetch`.
//!
//! - [`widget`]: `search_widget` (jalur query kustom, jalur SQL, jalur `translated_doctype`);
//! - [`queries`]: registri query kustom Rust (`user_query`) dan resolusi nama query (S-DESK-02);
//! - [`ignore_perm`]: `validate_ignore_user_permissions`, `can_fill_form`, `get_parent_doctypes`;
//! - [`translate`]: `_()` bahasa `en` atas nilai baris (Translation `en` + nama negara CLDR; S-DESK-07);
//! - [`pyfn`]: fungsi murni (`relevance_sorter`, `build_for_autosuggest`, needle relevansi ber-escape, ...);
//! - [`link_title`]: `desk/link_title.py` (`_link_titles` Report View, `send_compressed_link_titles`);
//! - [`mentions`]: `get_names_for_mentions` (saran `@mention`, M5 S19);
//! - [`link`]: handler whitelisted `search_link`, `search_widget`, `get_link_title`, `validate_link_and_fetch`.

pub mod ignore_perm;
pub mod link;
pub mod link_title;
pub mod mentions;
pub mod pyfn;
pub mod queries;
pub mod translate;
pub mod widget;

pub fn register(reg: &mut karat_http::Registry) {
    link::register(reg);
    mentions::register(reg);
}
