//! Karat's visual identity: the logo and the Desk theme.
//!
//! **The logo** (DEV-118, K-M6-125) replaces the Frappe logo at the same asset address. The markup, boot, and
//! `logo_url` in the database stay as in Frappe, so old sites change along without a migration, and a logo the user set
//! in Navbar Settings or Website Settings still wins. The image was made for Karat; the letters in `karat-wordmark.*`
//! come from Inter (OFL-1.1, THIRD_PARTY_NOTICES.md).
//!
//! **The theme** (DEV-120, K-M6-129, docs/design-system.md) is one stylesheet in `/assets/karat/` that `karat-desk`
//! links after the Frappe CSS unless `karat_theme` in the site config is turned off. The Frappe CSS itself is not
//! changed. There are two looks ([`Look`]), each with one stylesheet. The Desk's Vue panels load their CSS inside a
//! shadow root, out of reach of the page stylesheet; `karat/island/<look>/<asset path>` serves the CSS of such a panel
//! as is, followed by the Karat tokens ([`island`]).

use crate::assets::AssetSource;
use karat_upstream::build::compress;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// Fixed `mtime` for the ETag and `Last-Modified` (27 December 2026 00.00 UTC). Raise it when the image changes; the
/// theme does not need this, because its address contains a digest of its content ([`theme_css`]).
pub const MTIME: i64 = 1_798_329_600;

const THEME_FONT: &str = "karat/fonts/karat-sans.woff2";
const LOOK_JS: &str = "karat/js/look.js";
/// The address prefix of themed Vue panel CSS; the rest is the name of the look and the original asset path.
const ISLAND: &str = "karat/island/";

const FONT: &[u8] = include_bytes!("../brand/fonts/karat-sans.woff2");
const JS: &[u8] = include_bytes!("../brand/look.js");

/// The looks of the Karat theme (K-M6-131, K-M6-132).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Look {
    /// Graphite and rust orange; the default.
    Graphite,
    /// White paper and a single blue.
    Paper,
}

impl Look {
    pub const ALL: [Self; 2] = [Self::Graphite, Self::Paper];

    /// The name in the site config, in the user's choice, and in the asset address.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Paper => "paper",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.name() == name)
    }

    /// The path of the stylesheet under `/assets/`.
    const fn path(self) -> &'static str {
        match self {
            Self::Graphite => "karat/css/graphite.css",
            Self::Paper => "karat/css/paper.css",
        }
    }

    const fn css(self) -> &'static [u8] {
        match self {
            Self::Graphite => include_bytes!("../brand/graphite.css"),
            Self::Paper => include_bytes!("../brand/paper.css"),
        }
    }

    /// The addition for Vue panel CSS.
    const fn island_css(self) -> &'static [u8] {
        match self {
            Self::Graphite => include_bytes!("../brand/graphite-island.css"),
            Self::Paper => include_bytes!("../brand/paper-island.css"),
        }
    }
}

/// The path under `/assets/` and its content.
const FILES: [(&str, &[u8]); 10] = [
    (
        "frappe/images/frappe-framework-logo.svg",
        include_bytes!("../brand/karat-logo.svg"),
    ),
    (
        "frappe/images/frappe-favicon.svg",
        include_bytes!("../brand/karat-favicon.svg"),
    ),
    // The About box of Desk.
    (
        "frappe/images/frappe-comp-logo.svg",
        include_bytes!("../brand/karat-wordmark.svg"),
    ),
    // The email footer (`templates/emails/auth_email.html`).
    (
        "frappe/images/frappe-wordmark.png",
        include_bytes!("../brand/karat-wordmark.png"),
    ),
    (Look::Graphite.path(), Look::Graphite.css()),
    (Look::Paper.path(), Look::Paper.css()),
    // The logo used by the White Paper look.
    (
        "karat/images/logo-paper.svg",
        include_bytes!("../brand/logo-paper.svg"),
    ),
    (LOOK_JS, JS),
    (THEME_FONT, FONT),
    // The font license must be distributed together with the font (OFL-1.1 item 2).
    (
        "karat/fonts/OFL.txt",
        include_bytes!("../brand/fonts/OFL.txt"),
    ),
];

/// Karat's own content for the asset `rel`; None for other assets.
pub fn asset(rel: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(p, _)| *p == rel).map(|(_, b)| *b)
}

/// The gzip member of a Karat asset; only for stylesheets, which are much larger than the logo.
pub fn asset_gz(rel: &str) -> Option<&'static [u8]> {
    static PACKED: LazyLock<[Option<Vec<u8>>; 2]> =
        LazyLock::new(|| Look::ALL.map(|l| compress(l.css()).ok().flatten()));
    let at = Look::ALL.iter().position(|l| l.path() == rel)?;
    PACKED[at].as_deref()
}

/// A digest of the theme content for `?v=`: the browser fetches it again as soon as the binary changes the theme.
fn theme_version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let looks = Look::ALL.map(|l| [l.css(), l.island_css()].concat());
        let mut hash = karat_upstream::md5_hex(&[looks.concat().as_slice(), FONT, JS].concat());
        hash.truncate(8);
        hash
    });
    &VERSION
}

/// The address of the stylesheet of the look `look`.
pub fn theme_css(look: Look) -> String {
    format!("/assets/{}?v={}", look.path(), theme_version())
}

/// The address of the script for choosing a look in Desk.
pub fn look_js() -> String {
    format!("/assets/{LOOK_JS}?v={}", theme_version())
}

/// The themed address for the Vue panel CSS `url` (a value of `assets_json`); None for an address outside `/assets/`.
pub fn theme_island_css(look: Look, url: &str) -> Option<String> {
    let rel = url.strip_prefix("/assets/")?;
    is_island(rel).then(|| {
        format!(
            "/assets/{ISLAND}{}/{rel}?v={}",
            look.name(),
            theme_version()
        )
    })
}

/// The file name of the island build output: `<app>.island.<hash>.css`.
fn is_island(rel: &str) -> bool {
    rel.rsplit('/')
        .next()
        .is_some_and(|name| name.contains(".island.") && name.ends_with(".css"))
}

/// Themed Vue panel CSS.
#[derive(Clone, Copy)]
pub(crate) struct Island {
    pub bytes: &'static [u8],
    pub gz: Option<&'static [u8]>,
}

/// The Vue panel CSS at `rel` (`karat/island/<look>/<asset path>`): its original content from `source`, then the Karat
/// tokens. The result is kept for the life of the process, one per island file and its timestamp: a file read while
/// `bench build` is rewriting it does not stay behind in memory.
pub(crate) fn island(source: &AssetSource, rel: &str) -> Option<Island> {
    static BUILT: LazyLock<Mutex<HashMap<String, Island>>> = LazyLock::new(Mutex::default);
    let (look, inner) = rel.strip_prefix(ISLAND)?.split_once('/')?;
    let look = Look::from_name(look).filter(|_| is_island(inner))?;
    let stat = source.stat(inner).ok().flatten()?;
    let key = format!(
        "{} {} {} {}.{}",
        look.name(),
        source.locate(inner).display(),
        stat.size,
        stat.mtime,
        stat.mtime_nanos
    );
    if let Some(done) = BUILT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return Some(*done);
    }
    let original = source.read(inner).ok().flatten()?;
    let css = [&original[..], b"\n", look.island_css()].concat();
    let gz = compress(&css).ok().flatten();
    let mut built = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
    Some(*built.entry(key).or_insert_with(|| Island {
        bytes: css.leak(),
        gz: gz.map(|g| &*g.leak()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fonts have no `Cache-Control`, so their address in the stylesheet must change together with their content.
    #[test]
    fn font_url_contains_digest_of_its_content() {
        let want = format!(
            "/assets/{THEME_FONT}?v={}",
            &karat_upstream::md5_hex(FONT)[..8]
        );
        for look in Look::ALL {
            let css = std::str::from_utf8(look.css()).unwrap();
            assert_eq!(css.matches(THEME_FONT).count(), 1, "{look:?}");
            assert!(css.contains(&want), "{look:?} must contain {want}");
        }
    }

    /// The script for choosing a look contains the same names as the server.
    #[test]
    fn choice_script_knows_every_look() {
        let js = std::str::from_utf8(JS).unwrap();
        for look in Look::ALL {
            assert!(
                js.contains(&format!("name: \"{}\"", look.name())),
                "{look:?}"
            );
            assert!(theme_css(look).contains(&format!("/css/{}.css?v=", look.name())));
            assert_eq!(Look::from_name(look.name()), Some(look));
        }
        assert_eq!(js.matches("name: \"").count(), Look::ALL.len());
        assert_eq!(Look::from_name("biru"), None);
    }
}
