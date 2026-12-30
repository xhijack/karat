//! Desk Link search (FR-DESK-5, stage S8 M4): `frappe/desk/search.py` and
//! `frappe/client.py:validate_link_and_fetch`.
//!
//! - [`widget`]: `search_widget` (custom query path, SQL path, `translated_doctype` path);
//! - [`queries`]: the registry of Rust custom queries (`user_query`) and query name resolution (S-DESK-02);
//! - [`ignore_perm`]: `validate_ignore_user_permissions`, `can_fill_form`, `get_parent_doctypes`;
//! - [`translate`]: the `_()` dictionary (Translations made on the site, CLDR country names for `en`; S-DESK-07);
//! - [`pyfn`]: pure functions (`relevance_sorter`, `build_for_autosuggest`, the escaped relevance needle, ...);
//! - [`widget_queries`]: the queries of the number card and chart dialogs;
//! - [`link_title`]: `desk/link_title.py` (`_link_titles` of Report View, `send_compressed_link_titles`);
//! - [`global`]: document content search, `global_search.search` and `awesomebar_search` (M6 s33);
//! - [`mentions`]: `get_names_for_mentions` (`@mention` suggestions, M5 S19);
//! - [`link`]: the whitelisted handlers `search_link`, `search_widget`, `get_link_title`,
//!   `validate_link_and_fetch`.

pub mod global;
pub mod ignore_perm;
pub mod link;
pub mod link_title;
pub mod mentions;
pub mod pyfn;
pub mod queries;
pub mod translate;
pub mod widget;
pub mod widget_queries;

pub fn register(reg: &mut karat_http::Registry) {
    link::register(reg);
    mentions::register(reg);
    global::register(reg);
}
