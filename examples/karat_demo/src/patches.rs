/// Patches of release 0.1.
pub mod v0_1 {
    use karat::{Ctx, FrappeResult, db};

    /// `patches/v0_1/backfill.py:execute`. On a new site the patch is only recorded, not run.
    pub async fn backfill(ctx: &mut Ctx) -> FrappeResult<()> {
        let query =
            "UPDATE `tabDemo Project` SET `status` = 'Open' WHERE IFNULL(`status`, '') = ''";
        db::execute(ctx, query, &[]).await?;
        Ok(())
    }
}
