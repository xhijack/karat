//! Proc macros for Rust apps (FR-SDK-1; docs/m6/interfaces.md part 4, docs/m6/sdk.md 7.2 and 7.5), used through the
//! `karat` facade: `#[karat::whitelist]` ([`whitelist()`]) and `karat::app!` ([`app!`]). The generated code only names
//! `::karat::...`, so an app only needs to depend on the `karat` package.
//!
//! The logic is in [`method`] and [`manifest`], on top of `proc_macro2`, so that compile error messages can be tested
//! as unit tests.

mod manifest;
mod method;

use proc_macro::TokenStream;

/// `@frappe.whitelist(allow_guest, xss_safe, methods)` (`frappe/__init__.py:whitelist`).
///
/// ```text
/// #[karat::whitelist(allow_guest = true, methods = ["GET"])]
/// pub async fn hello(ctx: &mut karat::Ctx, name: String, times: Option<i64>) -> karat::FrappeResult<karat::Json> {
///     ...
/// }
/// ```
///
/// The function itself stays as it is; next to it `hello__karat_spec() -> karat::MethodSpec` is created with the path
/// `<crate>.<module>.hello`, registered through `methods: [api::hello]` in `karat::app!`. Arguments are bound and
/// validated like a Frappe method with type annotations: `String` = `str`, `i64` = `int`, `f64` = `float`, `bool` =
/// `bool`, `JsonMap` = `dict`, `Vec<Json>` = `list`, `Vec<String | i64 | bool>` = `list[...]`, `Json` = no annotation,
/// `Option<T>` = `T | None = None`. A last parameter `#[kwargs] rest: JsonMap` = `**kwargs`.
#[proc_macro_attribute]
pub fn whitelist(attr: TokenStream, item: TokenStream) -> TokenStream {
    method::expand(attr.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Write `impl karat::App` from the manifest.
///
/// ```text
/// karat::app!(KaratDemo {
///     title: "Karat Demo",
///     version: "0.1.0",
///     hooks: hooks::hooks(),
///     methods: [api::hello],
///     controllers: { "Demo Task" => demo_task::DemoTask },
///     plain: ["Demo Project"],
///     callables: { "karat_demo.install.after_install" => Install(install::after_install) },
/// });
/// ```
///
/// App name = crate name. The file tree is read from `$OUT_DIR/app_files.rs` (`karat_upstream::build::embed` in
/// `build.rs`) unless `files:` is given. Other fields: `doc_events`, `jobs`, `patches`, `reports`, `dashboards`,
/// `form_grid_templates`, `cli_functions`; all of them can be left out except `title` and `version`.
#[proc_macro]
pub fn app(input: TokenStream) -> TokenStream {
    manifest::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
