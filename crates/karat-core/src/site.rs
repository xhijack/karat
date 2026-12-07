//! Satu site yang dilayani: nama, config efektif, pool koneksi (FR-SITE-3), dan state per site.

use crate::config::SiteConfig;
use crate::extensions::Extensions;

#[derive(Debug)]
pub struct Site {
    pub name: String,
    pub config: SiteConfig,
    pub pool: sqlx::MySqlPool,
    /// Cache dan store milik crate lain (meta, sesi), terisolasi per site (NFR-8).
    pub ext: Extensions,
}
