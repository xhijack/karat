use karat::{Ctx, FrappeResult, Json, JsonMap, db};

/// `scheduler_events.daily`: count the active tasks of every project.
pub async fn daily(ctx: &mut Ctx, _: JsonMap) -> FrappeResult<Option<Json>> {
    let query = "UPDATE `tabDemo Project` p SET p.`task_count` = \
                 (SELECT COUNT(*) FROM `tabDemo Task` t WHERE t.`project` = p.`name` AND t.`docstatus` < 2)";
    db::execute(ctx, query, &[]).await?;
    Ok(None)
}
