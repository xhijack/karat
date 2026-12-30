//! `#[karat::whitelist]`.

use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::ext::IdentExt as _;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned as _;
use syn::{
    Error, Expr, ExprLit, FnArg, GenericArgument, ItemFn, Lit, LitStr, Meta, Pat, PatType,
    PathArguments, Result, Token, Type,
};

/// HTTP methods known to `karat_http::MethodSet`.
const HTTP_METHODS: [&str; 8] = [
    "GET", "POST", "PUT", "DELETE", "PATCH", "QUERY", "HEAD", "OPTIONS",
];

const SUPPORTED: &str = "unsupported argument type; use String, i64, f64, bool, Json, JsonMap, Vec<Json>, \
                         Vec<String>, Vec<i64>, Vec<bool>, or Option<T> of one of them";

#[derive(Default)]
struct Options {
    allow_guest: bool,
    xss_safe: bool,
    methods: Option<Vec<LitStr>>,
}

fn options(attr: TokenStream) -> Result<Options> {
    let mut out = Options::default();
    let mut seen: Vec<Ident> = Vec::new();
    let metas = syn::parse::Parser::parse2(Punctuated::<Meta, Token![,]>::parse_terminated, attr)?;
    for meta in metas {
        let nv = match meta {
            Meta::NameValue(nv) => nv,
            other => {
                return Err(Error::new_spanned(
                    other,
                    "write `name = value`, e.g. `allow_guest = true`",
                ));
            }
        };
        let name = nv.path.require_ident()?.clone();
        if seen.contains(&name) {
            return Err(Error::new(name.span(), format!("`{name}` written twice")));
        }
        match name.to_string().as_str() {
            "allow_guest" => out.allow_guest = flag(&nv.value)?,
            "xss_safe" => out.xss_safe = flag(&nv.value)?,
            "methods" => out.methods = Some(methods(&nv.value)?),
            other => {
                return Err(Error::new(
                    name.span(),
                    format!("unknown option `{other}`; available: allow_guest, methods, xss_safe"),
                ));
            }
        }
        seen.push(name);
    }
    Ok(out)
}

fn flag(value: &Expr) -> Result<bool> {
    match value {
        Expr::Lit(ExprLit {
            lit: Lit::Bool(b), ..
        }) => Ok(b.value),
        other => Err(Error::new_spanned(other, "must be `true` or `false`")),
    }
}

fn methods(value: &Expr) -> Result<Vec<LitStr>> {
    let Expr::Array(list) = value else {
        return Err(Error::new_spanned(
            value,
            "must be a list, e.g. [\"GET\", \"POST\"]",
        ));
    };
    if list.elems.is_empty() {
        return Err(Error::new_spanned(list, "the HTTP method list is empty"));
    }
    list.elems
        .iter()
        .map(|e| match e {
            Expr::Lit(ExprLit {
                lit: Lit::Str(s), ..
            }) if HTTP_METHODS.contains(&s.value().as_str()) => Ok(s.clone()),
            other => Err(Error::new_spanned(
                other,
                format!(
                    "unknown HTTP method; available: {}",
                    HTTP_METHODS.join(", ")
                ),
            )),
        })
        .collect()
}

/// Last segment of a type path with its generic arguments.
fn last_segment(ty: &Type) -> Option<(String, Vec<&Type>)> {
    let Type::Path(p) = ty else {
        return None;
    };
    if p.qself.is_some() {
        return None;
    }
    let seg = p.path.segments.last()?;
    let args = match &seg.arguments {
        PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter_map(|a| match a {
                GenericArgument::Type(t) => Some(t),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Some((seg.ident.to_string(), args))
}

/// `karat::ParamType` for a Rust type (sdk.md 7.5).
fn param_type(ty: &Type) -> Result<TokenStream> {
    let fail = |msg: &str| Err(Error::new_spanned(ty, msg));
    if let Type::Reference(_) = ty {
        return fail("a method argument must have an owned type; use `String`, not `&str`");
    }
    let Some((name, args)) = last_segment(ty) else {
        return fail(SUPPORTED);
    };
    let ty = quote!(::karat::ParamType);
    let atom = quote!(::karat::__private::Atom);
    Ok(match (name.as_str(), args.as_slice()) {
        ("String", []) => quote!(#ty::Str),
        ("i64", []) => quote!(#ty::Int),
        ("f64", []) => quote!(#ty::Float),
        ("bool", []) => quote!(#ty::Bool),
        ("Json" | "Value", []) => quote!(#ty::Any),
        ("JsonMap", []) => quote!(#ty::Dict),
        ("Option", [_]) => return fail("nested `Option` is not supported"),
        ("Vec", [item]) => {
            let inner = match last_segment(item) {
                Some((n, a)) if a.is_empty() => n,
                _ => return fail(SUPPORTED),
            };
            let inner = match inner.as_str() {
                "Json" | "Value" => return Ok(quote!(#ty::List)),
                "String" => quote!(Str),
                "i64" => quote!(Int),
                "bool" => quote!(Bool),
                _ => return fail(SUPPORTED),
            };
            quote!(#ty::Union(&[#atom::ListOf(&[#atom::#inner])]))
        }
        _ => return fail(SUPPORTED),
    })
}

/// First parameter `ctx: &mut Ctx`.
fn check_ctx(arg: Option<&FnArg>, func: &ItemFn) -> Result<()> {
    let msg = "the first parameter must be `ctx: &mut karat::Ctx`";
    match arg {
        Some(FnArg::Typed(PatType { ty, .. })) => match ty.as_ref() {
            Type::Reference(r)
                if r.mutability.is_some()
                    && last_segment(&r.elem).is_some_and(|(n, _)| n == "Ctx") =>
            {
                Ok(())
            }
            other => Err(Error::new_spanned(other, msg)),
        },
        Some(FnArg::Receiver(r)) => Err(Error::new_spanned(
            r,
            "`#[karat::whitelist]` is only for free functions; register document methods through DocController::methods",
        )),
        None => Err(Error::new(func.sig.paren_token.span.join(), msg)),
    }
}

/// One client argument.
struct Arg {
    ident: Ident,
    name: String,
    ty: Type,
    spec: TokenStream,
}

pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> Result<TokenStream> {
    let options = options(attr)?;
    let mut func: ItemFn = syn::parse2(item)?;
    if func.sig.asyncness.is_none() {
        return Err(Error::new(
            func.sig.fn_token.span,
            "a whitelisted method must be an `async fn`",
        ));
    }
    if !func.sig.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &func.sig.generics,
            "a whitelisted method must not be generic",
        ));
    }
    if let Some(v) = &func.sig.variadic {
        return Err(Error::new_spanned(v, "use `#[kwargs] rest: JsonMap`"));
    }
    check_ctx(func.sig.inputs.first(), &func)?;

    let mut args: Vec<Arg> = Vec::new();
    let mut kwargs: Option<Ident> = None;
    for input in func.sig.inputs.iter_mut().skip(1) {
        let FnArg::Typed(arg) = input else {
            return Err(Error::new_spanned(input, "`self` is not supported"));
        };
        let Pat::Ident(pat) = arg.pat.as_ref() else {
            return Err(Error::new_spanned(
                &arg.pat,
                "the argument must have a name",
            ));
        };
        let ident = pat.ident.clone();
        if let Some(rest) = &kwargs {
            return Err(Error::new(
                rest.span(),
                "`#[kwargs]` must be the last parameter",
            ));
        }
        let before = arg.attrs.len();
        arg.attrs.retain(|a| !a.path().is_ident("kwargs"));
        if arg.attrs.len() != before {
            if !last_segment(&arg.ty).is_some_and(|(n, a)| n == "JsonMap" && a.is_empty()) {
                return Err(Error::new_spanned(
                    &arg.ty,
                    "the `#[kwargs]` parameter must have type `JsonMap`",
                ));
            }
            kwargs = Some(ident);
            continue;
        }
        let name = ident.unraw().to_string();
        let spec = match last_segment(&arg.ty) {
            Some((n, inner)) if n == "Option" && inner.len() == 1 => {
                let ty = param_type(inner[0])?;
                quote!(::karat::Param::optional(#name, #ty))
            }
            _ => {
                let ty = param_type(&arg.ty)?;
                quote!(::karat::Param::required(#name, #ty))
            }
        };
        args.push(Arg {
            ident,
            name,
            ty: (*arg.ty).clone(),
            spec,
        });
    }

    let fn_ident = &func.sig.ident;
    let fn_name = fn_ident.unraw().to_string();
    let spec_ident = format_ident!("{}__karat_spec", fn_name, span = fn_ident.span());
    let vis = &func.vis;
    let doc = format!("`karat::MethodSpec` for [`{fn_name}`].");
    let specs = args.iter().map(|a| &a.spec);
    let takes = args.iter().map(|a| {
        let (ident, name, ty) = (&a.ident, &a.name, &a.ty);
        quote!(let #ident: #ty = ::karat::__private::take(&mut __args, #name)?;)
    });
    let names = args.iter().map(|a| &a.ident);
    let rest = kwargs.iter().map(|_| quote!(__args));
    // The return type is checked at the position of the type, so that the trait error points there.
    let ret = match &func.sig.output {
        syn::ReturnType::Default => {
            return Err(Error::new(
                func.sig.ident.span(),
                "a whitelisted method must return `karat::FrappeResult<T>`",
            ));
        }
        syn::ReturnType::Type(_, ty) => ty,
    };
    let into = quote::quote_spanned!(ret.span()=> ::karat::__private::MethodReturn::into_method);
    let guest = options.allow_guest.then(|| quote!(.allow_guest()));
    let xss = options.xss_safe.then(|| quote!(.xss_safe()));
    let methods = options.methods.map(|m| quote!(.methods(&[#(#m),*])));
    let any_kwargs = kwargs.is_some().then(|| quote!(.kwargs()));
    Ok(quote! {
        #func

        #[doc = #doc]
        #[allow(non_snake_case)]
        #vis fn #spec_ident() -> ::karat::MethodSpec {
            fn __handler<'a>(
                __ctx: &'a mut ::karat::Ctx,
                __args: ::karat::Args,
            ) -> ::karat::BoxFuture<'a, ::karat::MethodResult> {
                ::std::boxed::Box::pin(async move {
                    #[allow(unused_mut, unused_variables)]
                    let mut __args = __args.into_map();
                    #(#takes)*
                    #into(#fn_ident(__ctx #(, #names)* #(, #rest)*).await?)
                })
            }
            ::karat::MethodSpec::new(
                &::karat::__private::dotted(::core::module_path!(), #fn_name),
                __handler,
            )
            .params(&[#(#specs),*])
            #any_kwargs #guest #xss #methods
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(attr: TokenStream, item: TokenStream) -> String {
        match expand(attr, item) {
            Ok(ok) => panic!("accepted: {ok}"),
            Err(e) => e.to_string(),
        }
    }

    fn item_error(item: TokenStream) -> String {
        error(quote!(), item)
    }

    #[test]
    fn spec_from_signature() {
        let out = expand(
            quote!(
                allow_guest = true,
                methods = ["GET", "POST"],
                xss_safe = false
            ),
            quote! {
                /// Greet.
                pub async fn hello(
                    ctx: &mut karat::Ctx, name: String, r#type: Option<i64>, list: Vec<String>,
                    #[kwargs] rest: JsonMap,
                ) -> karat::FrappeResult<Json> { body(ctx).await }
            },
        )
        .unwrap()
        .to_string();
        let has = |t: TokenStream| {
            let t = t.to_string();
            assert!(out.contains(&t), "{t}\nis not in\n{out}");
        };
        has(quote!(pub fn hello__karat_spec() -> ::karat::MethodSpec));
        has(quote!(::karat::Param::required(
            "name",
            ::karat::ParamType::Str
        )));
        has(quote!(::karat::Param::optional(
            "type",
            ::karat::ParamType::Int
        )));
        has(quote!(::karat::ParamType::Union(&[
            ::karat::__private::Atom::ListOf(&[::karat::__private::Atom::Str])
        ])));
        has(quote!(hello(__ctx, name, r#type, list, __args)));
        has(quote!(.kwargs().allow_guest().methods(&["GET", "POST"])));
        assert!(!out.contains("xss_safe"), "{out}");
        assert!(!out.contains("# [kwargs]"), "{out}");
    }

    #[test]
    fn invalid_options() {
        let f = quote!(
            pub async fn f(ctx: &mut Ctx) -> FrappeResult<Json> {}
        );
        for (attr, expected) in [
            (
                quote!(guest = true),
                "unknown option `guest`; available: allow_guest, methods, xss_safe",
            ),
            (quote!(allow_guest = 1), "must be `true` or `false`"),
            (
                quote!(allow_guest),
                "write `name = value`, e.g. `allow_guest = true`",
            ),
            (
                quote!(methods = "GET"),
                "must be a list, e.g. [\"GET\", \"POST\"]",
            ),
            (quote!(methods = []), "the HTTP method list is empty"),
            (
                quote!(methods = ["get"]),
                "unknown HTTP method; available: GET, POST, PUT, DELETE, PATCH, QUERY, HEAD, OPTIONS",
            ),
            (
                quote!(allow_guest = true, allow_guest = true),
                "`allow_guest` written twice",
            ),
        ] {
            assert_eq!(error(attr, f.clone()), expected);
        }
    }

    #[test]
    fn invalid_signature() {
        let ctx = "the first parameter must be `ctx: &mut karat::Ctx`";
        for (item, expected) in [
            (
                quote!(
                    fn f(ctx: &mut Ctx) -> FrappeResult<Json> {}
                ),
                "a whitelisted method must be an `async fn`",
            ),
            (
                quote!(
                    async fn f() -> FrappeResult<Json> {}
                ),
                ctx,
            ),
            (
                quote!(
                    async fn f(ctx: &Ctx) -> FrappeResult<Json> {}
                ),
                ctx,
            ),
            (
                quote!(
                    async fn f(x: String) -> FrappeResult<Json> {}
                ),
                ctx,
            ),
            (
                quote!(
                    async fn f(&self) -> FrappeResult<Json> {}
                ),
                "`#[karat::whitelist]` is only for free functions; register document methods through \
                 DocController::methods",
            ),
            (
                quote!(
                    async fn f<T>(ctx: &mut Ctx, x: T) -> FrappeResult<Json> {}
                ),
                "a whitelisted method must not be generic",
            ),
            (
                quote!(
                    async fn f(ctx: &mut Ctx) {}
                ),
                "a whitelisted method must return `karat::FrappeResult<T>`",
            ),
            (
                quote!(
                    async fn f(ctx: &mut Ctx, (a, b): Pair) -> FrappeResult<Json> {}
                ),
                "the argument must have a name",
            ),
            (
                quote!(
                    async fn f(
                        ctx: &mut Ctx,
                        #[kwargs] r: JsonMap,
                        x: String,
                    ) -> FrappeResult<Json> {
                    }
                ),
                "`#[kwargs]` must be the last parameter",
            ),
            (
                quote!(
                    async fn f(ctx: &mut Ctx, #[kwargs] r: String) -> FrappeResult<Json> {}
                ),
                "the `#[kwargs]` parameter must have type `JsonMap`",
            ),
        ] {
            assert_eq!(item_error(item), expected);
        }
    }

    #[test]
    fn unsupported_argument_type() {
        let arg = |ty: TokenStream| {
            item_error(quote!(async fn f(ctx: &mut Ctx, x: #ty) -> FrappeResult<Json> {}))
        };
        for ty in [
            quote!(u32),
            quote!(Vec<f64>),
            quote!(Vec<Vec<String>>),
            quote!(Option<u8>),
            quote!((String, i64)),
            quote!(HashMap<String, Json>),
        ] {
            assert_eq!(arg(ty), SUPPORTED);
        }
        assert_eq!(
            arg(quote!(&str)),
            "a method argument must have an owned type; use `String`, not `&str`"
        );
        assert_eq!(
            arg(quote!(Option<Option<String>>)),
            "nested `Option` is not supported"
        );
    }
}
