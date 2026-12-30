//! Schema steps of `karat migrate` on top of the app importers (`frappe/migrate.py:SiteMigration.post_schema_updates`,
//! 156-212).

use super::orphans::{
    Apps, delete_duplicate_icons, remove_orphan_doctypes, remove_orphan_entities,
};
use super::output::Output;
use super::{SchemaSteps, SiteMigration, after_migrate, run_app_hook};
use crate::install::import_file::reload_frappe_doc;
use crate::install::sync::{SyncOpts, sync_for};
use crate::install::{installed_apps, server_paths, sync_portal_menu, update_versions};
use crate::post_schema_updates::{sync_customizations, sync_dashboards, sync_fixtures, sync_jobs};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_sdk::hooks::app_hooks;

/// The real implementation of [`SchemaSteps`].
pub struct Steps {
    pub out: Output,
}

impl SchemaSteps for Steps {
    fn sync_module_defs<'a>(
        &'a self,
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, FrappeResult<Vec<String>>> {
        Box::pin(async move {
            let (paths, installed) = (server_paths(ctx)?, installed_apps(ctx).await?);
            let apps = Apps {
                files: &paths.apps,
                installed: &installed,
            };
            super::module_defs::sync_module_defs(ctx, apps, &self.out).await
        })
    }

    fn frappe_before_migrate<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        path: &'a str,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            // `patch_log.py:before_migrate`.
            if path != "frappe.core.doctype.patch_log.patch_log.before_migrate" {
                return Err(ctx.not_implemented(format!("hook before_migrate {path}")));
            }
            reload_frappe_doc(ctx, "core", "doctype", "patch_log").await?;
            Ok(())
        })
    }

    fn sync_for<'a>(&'a self, ctx: &'a mut Ctx, app: &'a str) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            let opts = SyncOpts {
                force: false,
                reset_permissions: false,
            };
            sync_for(ctx, app, &opts).await.map(drop)
        })
    }

    fn post_schema_updates<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        opts: &'a SiteMigration,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(self.post(ctx, opts))
    }
}

impl Steps {
    async fn post(&self, ctx: &mut Ctx, opts: &SiteMigration) -> FrappeResult<()> {
        let out = &self.out;
        let (paths, installed) = (server_paths(ctx)?, installed_apps(ctx).await?);
        let apps = Apps {
            files: &paths.apps,
            installed: &installed,
        };
        out.line("Syncing jobs...");
        sync_jobs(ctx).await?;
        let recreated = super::sequences::create_missing_sequences(ctx).await?;
        if !recreated.is_empty() {
            out.line(format!(
                "Recreated missing sequences for: {}",
                recreated.join(", ")
            ));
        }
        if opts.skip_fixtures {
            out.line("Skipping fixtures...");
        } else {
            out.line("Syncing fixtures...");
            sync_fixtures(ctx, None).await?;
        }
        super::navbar::sync_standard_items(ctx).await?;
        out.line("Syncing dashboards...");
        sync_dashboards(ctx, None).await?;
        out.line("Syncing customizations...");
        sync_customizations(ctx, None).await?;
        out.line("Syncing languages...");
        after_migrate::sync_languages(ctx, &paths.apps).await?;
        out.line("Flushing deferred inserts...");
        karat_desk::deferred_insert::save_to_db(ctx).await?;
        out.line("Removing orphan doctypes...");
        remove_orphan_doctypes(ctx, apps, out).await?;
        remove_orphan_entities(ctx, apps, out).await?;
        delete_duplicate_icons(ctx, apps, out).await?;
        out.line("Syncing portal menu...");
        sync_portal_menu(ctx).await?;
        out.line("Updating installed applications...");
        update_versions(ctx).await?;
        out.line("Executing `after_migrate` hooks...");
        for app in &installed {
            let hooks = app_hooks(app).map_err(FrappeError::internal)?;
            for path in hooks.strs("after_migrate") {
                if app == "frappe" {
                    after_migrate::run(ctx, path).await?;
                } else {
                    run_app_hook(ctx, "after_migrate", path).await?;
                }
            }
        }
        Ok(())
    }
}
