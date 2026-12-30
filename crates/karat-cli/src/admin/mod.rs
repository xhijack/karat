//! Admin commands of CLI II (FR-CLI-10, M5 S22; docs/m5/cli.md 2.3, C5) and the backups page methods that need
//! components of karat-cli (FR-CLI-9, S-HTTP-06, M5 part):
//!
//! | Command | Upstream |
//! | --- | --- |
//! | `set-admin-password` | `frappe/commands/site.py:set_admin_password`, `set_user_password` |
//! | `add-system-manager` | `site.py:add_system_manager`, `frappe/utils/user.py:add_system_manager` |
//! | `set-config` | `frappe/commands/utils.py:set_config`, `installer.py:update_site_config` |
//! | `clear-cache` | `utils.py:clear_cache` (`frappe.clear_cache()` + `website/utils.py:clear_website_cache`) |
//! | `set-maintenance-mode` | `frappe/commands/scheduler.py:set_maintenance_mode` |
//! | `drop-site` | `site.py:drop_site`, `_drop_site`, `move` |
//! | `version` | `utils.py:get_version` |
//!
//! The methods `frappe.utils.backups.get_backup_encryption_key`,
//! `frappe.desk.page.backups.backups.schedule_files_backup` and the job `backup_files_and_notify_user`:
//! [`backups_page`] (counterpart of `karat_desk::backups`).

pub mod backups_page;
pub mod config_cmd;
pub mod drop_site;
pub mod getpass;
pub mod literal;
pub mod scheduled;
pub mod user;
pub mod version;

use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};

/// Registers the admin methods and job in the composition registry ([`crate::registry`]).
pub fn register(reg: &mut karat_http::Registry) {
    backups_page::register(reg);
}

/// `karat clear-cache`: for every site `frappe.clear_cache()` and then `clear_website_cache()`.
///
/// `clear_cache()` without arguments = [`karat_meta::cache::clear_site_cache`]: all `<db>|*` keys except the
/// `persistent_cache_keys` (and Karat's reserved keys `karat:jobs:*`/`karat:sched:*`), `reset_metadata_version`, the
/// local cache, `_SITE_CACHE`, `client_cache`; the shared key `assets_json` (`bench_cache_keys`) is in Karat the
/// per-process `Www` L1, which is dropped too through the `All` epoch and the invalidation message to other processes.
/// The `clear_website_cache()` after it only deletes website keys and the Guest user cache, which are already gone (the
/// hooks `website_clear_cache` and `clear_cache` exist neither in frappe nor in `karat_fixtures`), so there is no extra
/// step.
pub async fn clear_cache(opts: &GlobalOpts) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    if !sites.is_empty() {
        let runner = SiteRunner::new(opts).await?;
        for site in &sites {
            runner
                .run(site, |ctx| {
                    Box::pin(async move {
                        karat_meta::cache::clear_site_cache(ctx).await?;
                        Ok(())
                    })
                })
                .await?;
        }
    }
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    Ok(())
}
