//! `karat::app!`.

use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Error, Expr, ExprCall, LitStr, Path, Result, Token, Visibility, braced, bracketed,
};

const FIELDS: [&str; 15] = [
    "title",
    "version",
    "files",
    "hooks",
    "methods",
    "controllers",
    "plain",
    "callables",
    "doc_events",
    "jobs",
    "patches",
    "reports",
    "dashboards",
    "form_grid_templates",
    "cli_functions",
];

/// `Callable::<kind>` and the arguments of its function after `ctx`.
const CALLABLES: [(&str, &[&str]); 6] = [
    ("Install", &[]),
    ("Boot", &["bootinfo"]),
    ("Login", &["user"]),
    ("HasPermission", &["doc", "ptype", "user"]),
    ("QueryCondition", &["user", "doctype"]),
    ("AppPermission", &[]),
];

/// `{ key => value, ... }`.
struct Table<K, V>(Vec<(K, V)>);

struct Entry<K, V>(K, V);

impl<K: Parse, V: Parse> Parse for Entry<K, V> {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let key = input.parse()?;
        input.parse::<Token![=>]>()?;
        Ok(Entry(key, input.parse()?))
    }
}

impl<K: Parse, V: Parse> Parse for Table<K, V> {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let body;
        braced!(body in input);
        let list = Punctuated::<Entry<K, V>, Token![,]>::parse_terminated(&body)?;
        Ok(Table(list.into_iter().map(|Entry(k, v)| (k, v)).collect()))
    }
}

/// `[a, b]`.
struct List<T>(Vec<T>);

impl<T: Parse> Parse for List<T> {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let body;
        bracketed!(body in input);
        let list = Punctuated::<T, Token![,]>::parse_terminated(&body)?;
        Ok(List(list.into_iter().collect()))
    }
}

/// Optional `/// Summary` in front of a patch line, then its path.
struct PatchKey {
    doc: String,
    name: LitStr,
}

impl Parse for PatchKey {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let mut lines = Vec::new();
        for attr in input.call(Attribute::parse_outer)? {
            let nv = attr.meta.require_name_value()?;
            match &nv.value {
                Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) if nv.path.is_ident("doc") => lines.push(s.value().trim().to_owned()),
                _ => return Err(Error::new_spanned(attr, "only `///` comments")),
            }
        }
        Ok(PatchKey {
            doc: lines.join(" ").trim().to_owned(),
            name: input.parse()?,
        })
    }
}

/// `pre_model_sync: {...}, post_model_sync: {...}`.
struct Patches(Vec<(Ident, Table<PatchKey, Path>)>);

impl Parse for Patches {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let body;
        braced!(body in input);
        let mut out = Vec::new();
        while !body.is_empty() {
            let section: Ident = body.parse()?;
            let phase = match section.to_string().as_str() {
                "pre_model_sync" => "PreModelSync",
                "post_model_sync" => "PostModelSync",
                _ => {
                    return Err(Error::new(
                        section.span(),
                        "patch section must be `pre_model_sync` or `post_model_sync`",
                    ));
                }
            };
            body.parse::<Token![:]>()?;
            out.push((
                format_ident!("{phase}", span = section.span()),
                body.parse()?,
            ));
            if !body.is_empty() {
                body.parse::<Token![,]>()?;
            }
        }
        Ok(Patches(out))
    }
}

/// `("Module", "Report Name")`.
struct ReportKey(LitStr, LitStr);

impl Parse for ReportKey {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let msg = "report key must be (\"<module>\", \"<report name>\")";
        if !input.peek(syn::token::Paren) {
            return Err(input.error(msg));
        }
        let body;
        syn::parenthesized!(body in input);
        let module = body.parse()?;
        body.parse::<Token![,]>()?;
        let report = body.parse()?;
        if body.is_empty() {
            Ok(ReportKey(module, report))
        } else {
            Err(body.error(msg))
        }
    }
}

#[derive(Default)]
struct Manifest {
    title: Option<Expr>,
    version: Option<Expr>,
    files: Option<Expr>,
    hooks: Option<Expr>,
    dashboards: Vec<TokenStream>,
    form_grid_templates: Vec<TokenStream>,
    patches: Vec<TokenStream>,
    /// `AppRegistrar` calls.
    register: Vec<TokenStream>,
}

/// Closure that wraps `f` (an async fn, or a function that returns a `BoxFuture`) into an fn pointer.
fn boxed(f: &impl quote::ToTokens, args: &[&str]) -> TokenStream {
    let args: Vec<Ident> = args.iter().map(|a| format_ident!("__{a}")).collect();
    quote!(|__ctx #(, #args)*| ::std::boxed::Box::pin(#f(__ctx #(, #args)*)))
}

fn callable(value: &ExprCall) -> Result<TokenStream> {
    let kinds = || {
        CALLABLES
            .iter()
            .map(|(k, _)| *k)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let kind = match value.func.as_ref() {
        Expr::Path(p) => p.path.get_ident().cloned(),
        _ => None,
    };
    let found = kind.as_ref().and_then(|k| {
        CALLABLES
            .iter()
            .find(|(name, _)| k == name)
            .map(|(_, args)| (k, args))
    });
    let Some((kind, params)) = found else {
        return Err(Error::new_spanned(
            &value.func,
            format!("unknown callable kind; available: {}", kinds()),
        ));
    };
    let mut args = value.args.iter();
    let (Some(f), None) = (args.next(), args.next()) else {
        return Err(Error::new_spanned(
            value,
            format!("write `{kind}(<function>)`"),
        ));
    };
    let f = boxed(f, params);
    Ok(quote!(::karat::Callable::#kind(#f)))
}

impl Manifest {
    fn field(&mut self, name: &str, input: ParseStream<'_>) -> Result<()> {
        match name {
            "title" => self.title = Some(input.parse()?),
            "version" => self.version = Some(input.parse()?),
            "files" => self.files = Some(input.parse()?),
            "hooks" => self.hooks = Some(input.parse()?),
            "methods" => {
                for mut path in input.parse::<List<Path>>()?.0 {
                    if let Some(last) = path.segments.last_mut() {
                        last.ident = format_ident!(
                            "{}__karat_spec",
                            syn::ext::IdentExt::unraw(&last.ident),
                            span = last.ident.span()
                        );
                    }
                    self.register.push(quote!(__r.method(#path());));
                }
            }
            "controllers" => {
                for (doctype, c) in input.parse::<Table<LitStr, Expr>>()?.0 {
                    self.register
                        .push(quote!(__r.controller(#doctype, ::std::sync::Arc::new(#c));));
                }
            }
            "plain" => {
                for doctype in input.parse::<List<LitStr>>()?.0 {
                    self.register.push(quote!(__r.plain(#doctype);));
                }
            }
            "callables" => {
                for (path, value) in input.parse::<Table<LitStr, ExprCall>>()?.0 {
                    let c = callable(&value)?;
                    self.register.push(quote!(__r.callable(#path, #c);));
                }
            }
            "doc_events" => {
                for (path, f) in input.parse::<Table<LitStr, Path>>()?.0 {
                    let f = boxed(&f, &["doc", "event"]);
                    self.register.push(quote!(__r.doc_event(#path, #f);));
                }
            }
            "jobs" => {
                for (path, f) in input.parse::<Table<LitStr, Path>>()?.0 {
                    let f = boxed(&f, &["kwargs"]);
                    self.register
                        .push(quote!(__r.job(::karat::JobSpec::new(#path, #f));));
                }
            }
            "cli_functions" => {
                for (path, f) in input.parse::<Table<LitStr, Path>>()?.0 {
                    let f = boxed(&f, &["args"]);
                    self.register.push(quote!(__r.cli_function(#path, #f);));
                }
            }
            "reports" => {
                for (ReportKey(module, report), f) in input.parse::<Table<ReportKey, Path>>()?.0 {
                    let f = boxed(&f, &["filters"]);
                    self.register.push(quote! {
                        __r.report(
                            &::karat::report_path(
                                ::karat::App::name(self), #module, #report,
                            ),
                            #f,
                        );
                    });
                }
            }
            "patches" => {
                for (phase, table) in input.parse::<Patches>()?.0 {
                    for (PatchKey { doc, name }, f) in table.0 {
                        let f = boxed(&f, &[]);
                        self.patches.push(quote! {
                            ::karat::PatchDef {
                                name: #name,
                                phase: ::karat::PatchPhase::#phase,
                                doc: #doc,
                                run: #f,
                            }
                        });
                    }
                }
            }
            "dashboards" => {
                for (doctype, f) in input.parse::<Table<LitStr, Path>>()?.0 {
                    self.dashboards
                        .push(quote!((#doctype, #f as ::karat::DashboardFn)));
                }
            }
            "form_grid_templates" => {
                for (doctype, fields) in input.parse::<Table<LitStr, Table<LitStr, LitStr>>>()?.0 {
                    let fields = fields.0.iter().map(|(f, t)| quote!((#f, #t)));
                    self.form_grid_templates
                        .push(quote!((#doctype, &[#(#fields),*] as &[_])));
                }
            }
            _ => return Err(input.error("unknown field")),
        }
        Ok(())
    }
}

struct Input {
    attrs: Vec<Attribute>,
    vis: Visibility,
    ident: Ident,
    manifest: Manifest,
}

impl Parse for Input {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let vis = input.parse()?;
        let ident: Ident = input.parse()?;
        let body;
        braced!(body in input);
        let mut manifest = Manifest::default();
        let mut seen: Vec<String> = Vec::new();
        while !body.is_empty() {
            let field: Ident = body.parse()?;
            let name = field.to_string();
            if !FIELDS.contains(&name.as_str()) {
                return Err(Error::new(
                    field.span(),
                    format!("unknown field `{name}`; available: {}", FIELDS.join(", ")),
                ));
            }
            if seen.contains(&name) {
                return Err(Error::new(
                    field.span(),
                    format!("field `{name}` written twice"),
                ));
            }
            body.parse::<Token![:]>()?;
            manifest.field(&name, &body)?;
            seen.push(name);
            if !body.is_empty() {
                body.parse::<Token![,]>()?;
            }
        }
        if !input.is_empty() {
            return Err(input.error("only one app per `karat::app!`"));
        }
        for required in ["title", "version"] {
            if !seen.iter().any(|s| s == required) {
                return Err(Error::new(
                    ident.span(),
                    format!("field `{required}` is required"),
                ));
            }
        }
        Ok(Input {
            attrs,
            vis,
            ident,
            manifest,
        })
    }
}

pub(crate) fn expand(input: TokenStream) -> Result<TokenStream> {
    let Input {
        attrs,
        vis,
        ident,
        manifest,
    } = syn::parse2(input)?;
    let Manifest {
        title,
        version,
        files,
        hooks,
        dashboards,
        form_grid_templates,
        patches,
        register,
    } = manifest;
    let vis = match vis {
        Visibility::Inherited => quote!(pub),
        other => quote!(#other),
    };
    let files = match files {
        Some(files) => quote!(#files),
        None => quote! {
            ::karat::include_pack!(static __KARAT_FILES = "app_files.rs");
            &__KARAT_FILES
        },
    };
    let hooks = match hooks {
        Some(hooks) => quote!(#hooks),
        None => quote!(::karat::Json::Object(::karat::JsonMap::new())),
    };
    Ok(quote! {
        #(#attrs)*
        #[derive(Debug, Clone, Copy)]
        #vis struct #ident;

        impl ::karat::App for #ident {
            fn name(&self) -> &'static str {
                ::karat::__private::app_name(::core::module_path!())
            }
            fn title(&self) -> &'static str {
                #title
            }
            fn version(&self) -> &'static str {
                #version
            }
            fn files(&self) -> &'static ::karat::Pack {
                #files
            }
            fn hooks(&self) -> ::karat::Json {
                #hooks
            }
            fn patches(&self) -> ::std::vec::Vec<::karat::PatchDef> {
                ::std::vec![#(#patches),*]
            }
            fn dashboards(&self) -> ::std::vec::Vec<(&'static str, ::karat::DashboardFn)> {
                ::std::vec![#(#dashboards),*]
            }
            fn form_grid_templates(
                &self,
            ) -> ::std::vec::Vec<(&'static str, &'static [(&'static str, &'static str)])> {
                ::std::vec![#(#form_grid_templates),*]
            }
            fn register(&self, __r: &mut ::karat::AppRegistrar<'_>) {
                #(#register)*
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(input: TokenStream) -> String {
        match expand(input) {
            Ok(ok) => panic!("accepted: {ok}"),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn full_manifest() {
        let out = expand(quote!(KaratDemo {
            title: "Karat Demo",
            version: "0.1.0",
            hooks: hooks::hooks(),
            methods: [api::hello, api::r#type],
            controllers: { "Demo Task" => task::DemoTask },
            plain: ["Demo Project"],
            callables: { "karat_demo.install.after_install" => Install(install::after_install) },
            doc_events: { "karat_demo.events.log" => events::log },
            jobs: { "karat_demo.tasks.daily" => tasks::daily },
            patches: {
                pre_model_sync: {},
                post_model_sync: {
                    /// Refill the total.
                    "karat_demo.patches.v0_1.backfill" => patches::backfill,
                },
            },
            reports: { ("Karat Demo", "Demo Summary") => report::execute },
            dashboards: { "Demo Task" => task::dashboard },
            form_grid_templates: { "Demo Task" => { "items" => "templates/x.html" } },
            cli_functions: { "karat_demo.alat.rapikan" => tools::tidy },
        }))
        .unwrap()
        .to_string();
        let has = |t: TokenStream| {
            let t = t.to_string();
            assert!(out.contains(&t), "{t}\nis not in\n{out}");
        };
        has(quote!(
            pub struct KaratDemo;
        ));
        has(quote!(__r.method(api::hello__karat_spec());));
        has(quote!(__r.method(api::type__karat_spec());));
        has(quote!(__r.controller("Demo Task", ::std::sync::Arc::new(task::DemoTask));));
        has(quote!(__r.callable(
            "karat_demo.install.after_install",
            ::karat::Callable::Install(
                |__ctx| ::std::boxed::Box::pin(install::after_install(__ctx))
            )
        );));
        has(quote!(__r.doc_event(
            "karat_demo.events.log",
            |__ctx, __doc, __event| ::std::boxed::Box::pin(events::log(__ctx, __doc, __event))
        );));
        has(quote!(phase: ::karat::PatchPhase::PostModelSync, doc: "Refill the total."));
        has(quote!(static __KARAT_FILES = "app_files.rs"));
    }

    #[test]
    fn invalid_manifest() {
        let full = |extra: TokenStream| error(quote!(A { title: "A", version: "1", #extra }));
        assert_eq!(
            error(quote!(A { version: "1" })),
            "field `title` is required"
        );
        assert_eq!(
            error(quote!(A { title: "A" })),
            "field `version` is required"
        );
        assert_eq!(
            full(quote!(metods: [])),
            format!("unknown field `metods`; available: {}", FIELDS.join(", "))
        );
        assert_eq!(full(quote!(title: "B")), "field `title` written twice");
        assert_eq!(
            full(quote!(callables: { "a.b" => Report(x) })),
            "unknown callable kind; available: Install, Boot, Login, HasPermission, QueryCondition, \
             AppPermission"
        );
        assert_eq!(
            full(quote!(callables: { "a.b" => Install(x, y) })),
            "write `Install(<function>)`"
        );
        assert_eq!(
            full(quote!(patches: { pre: {} })),
            "patch section must be `pre_model_sync` or `post_model_sync`"
        );
        assert_eq!(
            full(quote!(reports: { "Demo" => x })),
            "report key must be (\"<module>\", \"<report name>\")"
        );
        assert_eq!(
            error(quote!(A { title: "A", version: "1" } B {})),
            "only one app per `karat::app!`"
        );
        // Wrong punctuation still points to the expected token.
        assert!(full(quote!(plain: { "A" })).contains("square brackets"));
        assert!(full(quote!(jobs: { "a" = b })).contains("`=>`"));
    }
}
