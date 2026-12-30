//! The job `frappe.search.website_search.build_index_for_all_routes` that the end of `karat migrate` queues.

use karat_core::{BoxFuture, Ctx, FrappeError};
use karat_http::ServerPaths;
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};

pub(super) const BUILD_INDEX: &str = "frappe.search.website_search.build_index_for_all_routes";
/// `full_text_search.py:get_index_path("web_routes")`, relative to the site directory.
const INDEX: &str = "indexes/web_routes";

pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(BUILD_INDEX, build_index));
}

/// Karat does not serve website search, so a site without an index needs nothing. An index built by Frappe would
/// go stale if it were silently left alone.
fn build_index(
    ctx: &mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'_, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let paths = ServerPaths::of(ctx)
            .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))?;
        if !paths.sites.join(&ctx.site.name).join(INDEX).exists() {
            return Ok(None);
        }
        // STUB S-CLI-04
        Err(ctx.not_implemented(format!(
            "job {BUILD_INDEX}: {INDEX} already exists (S-CLI-04)"
        )))
    })
}
