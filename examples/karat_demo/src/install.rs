//! Install and uninstall hooks.

use karat::{Ctx, FrappeResult, HookFlow, JsonMap, json};

/// `HookFlow::Abort` here cancels the installation before anything is written.
pub async fn before_install(_: &mut Ctx) -> FrappeResult<HookFlow> {
    println!("KARAT_DEMO before_install");
    Ok(HookFlow::Continue)
}

pub async fn after_install(ctx: &mut Ctx) -> FrappeResult<HookFlow> {
    println!("KARAT_DEMO after_install");
    let mut project = JsonMap::new();
    project.insert("doctype".into(), json!("Demo Project"));
    project.insert("project_name".into(), json!("Seed Project"));
    karat::insert_doc_ignore_permissions(ctx, project).await?;
    Ok(HookFlow::Continue)
}

pub async fn before_uninstall(_: &mut Ctx) -> FrappeResult<HookFlow> {
    println!("KARAT_DEMO before_uninstall");
    Ok(HookFlow::Continue)
}

pub async fn after_uninstall(_: &mut Ctx) -> FrappeResult<HookFlow> {
    println!("KARAT_DEMO after_uninstall");
    Ok(HookFlow::Continue)
}
