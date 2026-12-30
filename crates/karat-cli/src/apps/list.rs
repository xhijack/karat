//! `bench list-apps [--format text|json]`.

use crate::GlobalOpts;
use crate::sites::{SiteRunner, get_sites};
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Options of `bench list-apps`.
#[derive(clap::Args, Debug, Clone)]
pub struct ListAppsArgs {
    #[arg(long, short = 'f', value_enum, default_value_t = Format::Text)]
    pub format: Format,
}

#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

/// The apps of one site: the `Installed Applications` rows (name, version, git branch), and `installed_apps` if that
/// table is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteApps {
    pub rows: Vec<[String; 3]>,
    pub installed: Vec<String>,
}

impl SiteApps {
    /// `"\n".join(installed_apps_info)`: the name and version columns are aligned to the longest content.
    fn text(&self) -> String {
        if self.rows.is_empty() {
            return self.installed.join("\n");
        }
        let width = |i: usize| {
            self.rows
                .iter()
                .map(|r| r[i].chars().count())
                .max()
                .unwrap_or(0)
        };
        let (name, version) = (width(0), width(1));
        let lines: Vec<String> = self
            .rows
            .iter()
            .map(|r| format!("{:name$} {:version$} {}", r[0], r[1], r[2]))
            .collect();
        lines.join("\n")
    }
}

/// The `list-apps` content for the site of `ctx`. Only SQL, so it also works on a site that has an app outside this
/// binary.
pub async fn site_apps(ctx: &mut Ctx) -> FrappeResult<SiteApps> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `app_name`, `app_version`, `git_branch` FROM `tabInstalled Application` \
         WHERE `parent` = 'Installed Applications' AND `parenttype` = 'Installed Applications' ORDER BY `idx`",
        &[],
    )
    .await?;
    let text = |r: &karat_db::Row, column: &str| {
        r.get(column)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let rows: Vec<[String; 3]> = rows
        .iter()
        .map(|r| {
            [
                text(r, "app_name"),
                text(r, "app_version"),
                text(r, "git_branch"),
            ]
        })
        .collect();
    let installed = if rows.is_empty() {
        crate::install::installed_apps(ctx).await?
    } else {
        Vec::new()
    };
    Ok(SiteApps { rows, installed })
}

/// The site title is only printed if there is more than one. Without a site there is no error, as upstream.
pub async fn list_apps(opts: &GlobalOpts, args: ListAppsArgs) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    let mut summary = Map::new();
    if !sites.is_empty() {
        let runner = SiteRunner::new(opts).await?;
        for site in &sites {
            let apps = runner.run(site, |ctx| Box::pin(site_apps(ctx))).await?;
            let info = apps.text();
            if args.format == Format::Text && !info.is_empty() {
                let title = if sites.len() > 1 { site.as_str() } else { "" };
                println!("{title}\n{info}\n");
            }
            let names = apps.rows.into_iter().map(|[name, ..]| Json::from(name));
            summary.insert(site.clone(), names.collect());
        }
    }
    if args.format == Format::Json {
        println!("{}", karat_core::json::as_json(&Json::Object(summary)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_columns() {
        let row = |a: &str, b: &str| [a.to_owned(), b.to_owned(), "UNVERSIONED".to_owned()];
        let apps = SiteApps {
            rows: vec![row("frappe", "16.63.1"), row("karat_demo", "0.1.0")],
            installed: Vec::new(),
        };
        assert_eq!(
            apps.text(),
            "frappe     16.63.1 UNVERSIONED\nkarat_demo 0.1.0   UNVERSIONED"
        );
        let apps = SiteApps {
            rows: Vec::new(),
            installed: vec!["frappe".to_owned(), "x".to_owned()],
        };
        assert_eq!(apps.text(), "frappe\nx");
    }
}
