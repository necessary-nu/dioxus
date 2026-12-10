//! The `#[js]` attribute behind `dioxus-js`. See that crate for documentation.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::{
    Attribute, Error, FnArg, ForeignItem, ForeignItemFn, GenericArgument, ItemForeignMod, LitStr,
    Pat, Path, PathArguments, ReturnType, Token, Type,
    parse::{Parse, ParseStream},
    spanned::Spanned,
};

/// Bind JavaScript fixed at build time to a typed async Rust function.
///
/// Inline: the string is a JavaScript function expression, called with the arguments.
///
/// ```rust, ignore
/// #[js("(id) => document.getElementById(id)?.getBoundingClientRect().width ?? 0")]
/// async fn element_width(id: &str) -> Result<f64, JsCallError>;
/// ```
///
/// Module: each function calls the export of the same name in a JavaScript module. The path is
/// relative to the crate root.
///
/// ```rust, ignore
/// #[js(module = "/assets/chart.js")]
/// extern "C" {
///     async fn render_chart(target: &MountedData, data: &[f64]) -> Result<(), JsCallError>;
///     #[js(name = "watchZoom")]
///     async fn watch_zoom(target: &MountedData, events: JsSender<f64>) -> Result<JsHandle, JsCallError>;
/// }
/// ```
#[proc_macro_attribute]
pub fn js(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand(attr.into(), item.into()) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

enum Source {
    Inline(LitStr),
    Module(LitStr),
}

struct Args {
    source: Source,
    krate: Path,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut source = None;
        let mut krate = None;
        if input.peek(LitStr) {
            source = Some(Source::Inline(input.parse()?));
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        while !input.is_empty() {
            if input.peek(Token![crate]) {
                input.parse::<Token![crate]>()?;
                input.parse::<Token![=]>()?;
                krate = Some(input.parse()?);
            } else {
                let key: syn::Ident = input.parse()?;
                input.parse::<Token![=]>()?;
                match key.to_string().as_str() {
                    "module" if source.is_none() => source = Some(Source::Module(input.parse()?)),
                    _ => return Err(Error::new(key.span(), "expected `module` or `crate`")),
                }
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        let source = source.ok_or_else(|| {
            Error::new(
                Span::call_site(),
                "expected a JavaScript function expression or `module = \"/path.js\"`",
            )
        })?;
        Ok(Args {
            source,
            krate: krate.unwrap_or_else(|| syn::parse_quote!(::dioxus::js)),
        })
    }
}

fn expand(attr: TokenStream2, item: TokenStream2) -> syn::Result<TokenStream2> {
    let args: Args = syn::parse2(attr)?;
    match &args.source {
        Source::Inline(snippet) => {
            let function: ForeignItemFn = syn::parse2(item)?;
            // A module that exports the snippet: the same text is a wasm-bindgen inline snippet on
            // web and a served module elsewhere.
            let module = LitStr::new(
                &format!("export const __dioxus_js = ({});\n", snippet.value()),
                snippet.span(),
            );
            let source = Snippet {
                web: quote!(inline_js = #module),
                native: quote!(#module),
            };
            binding(&args.krate, &source, function, "__dioxus_js".to_string())
        }
        Source::Module(path) => {
            if !path.value().starts_with('/') {
                return Err(Error::new(
                    path.span(),
                    "the module path must start with `/`: it is relative to the crate root",
                ));
            }
            let block: ItemForeignMod = syn::parse2(item)?;
            let source = Snippet {
                web: quote!(module = #path),
                native: quote!(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), #path))),
            };
            let mut output = TokenStream2::new();
            for item in block.items {
                let ForeignItem::Fn(mut function) = item else {
                    return Err(Error::new(item.span(), "only functions can be bound"));
                };
                let export = take_name(&mut function.attrs)?
                    .unwrap_or_else(|| function.sig.ident.to_string());
                output.extend(binding(&args.krate, &source, function, export)?);
            }
            Ok(output)
        }
    }
}

struct Snippet {
    /// The wasm-bindgen attribute that imports the JavaScript.
    web: TokenStream2,
    /// An expression for the JavaScript module source.
    native: TokenStream2,
}

/// Remove a `#[js(name = "..")]` attribute, returning the export it names.
fn take_name(attrs: &mut Vec<Attribute>) -> syn::Result<Option<String>> {
    let mut name = None;
    let mut error = None;
    attrs.retain(|attr| {
        if !attr.path().is_ident("js") {
            return true;
        }
        let parsed = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                name = Some(meta.value()?.parse::<LitStr>()?.value());
                Ok(())
            } else {
                Err(meta.error("expected `name = \"export\"`"))
            }
        });
        if let Err(err) = parsed {
            error = Some(err);
        }
        false
    });
    match error {
        Some(err) => Err(err),
        None => Ok(name),
    }
}

/// How an argument crosses into JavaScript.
enum ArgKind {
    /// Numbers, booleans and strings, which wasm-bindgen converts without serde.
    Primitive(Primitive),
    Element,
    Sender,
    Receiver,
    /// Anything else, as its JSON form through serde.
    Value,
}

enum Primitive {
    Owned,
    Str,
    StringRef,
    Copied,
}

fn names_mounted_data(ty: &Type) -> bool {
    let Type::Path(path) = ty else {
        return false;
    };
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    if last.ident == "MountedData" {
        return true;
    }
    // `Rc<MountedData>` and `Event<MountedData>` deref to the element.
    let PathArguments::AngleBracketed(generics) = &last.arguments else {
        return false;
    };
    (last.ident == "Rc" || last.ident == "Event")
        && generics.args.iter().any(|arg| match arg {
            GenericArgument::Type(ty) => names_mounted_data(ty),
            _ => false,
        })
}

fn arg_kind(ty: &Type) -> ArgKind {
    let (ty, by_ref) = match ty {
        Type::Reference(reference) => (&*reference.elem, true),
        ty => (ty, false),
    };
    let Type::Path(path) = ty else {
        return ArgKind::Value;
    };
    let Some(last) = path.path.segments.last() else {
        return ArgKind::Value;
    };
    if names_mounted_data(ty) {
        return ArgKind::Element;
    }
    let ident = last.ident.to_string();
    match ident.as_str() {
        "JsSender" if !by_ref => ArgKind::Sender,
        "JsReceiver" if !by_ref => ArgKind::Receiver,
        // 64-bit and wider integers become BigInt through wasm-bindgen but numbers through serde,
        // so they take the serde path to match every other platform.
        "bool" | "i8" | "i16" | "i32" | "u8" | "u16" | "u32" | "f32" | "f64" | "str" | "String"
            if path.path.segments.len() == 1 =>
        {
            ArgKind::Primitive(match (by_ref, ident.as_str()) {
                (false, _) => Primitive::Owned,
                (true, "str") => Primitive::Str,
                (true, "String") => Primitive::StringRef,
                (true, _) => Primitive::Copied,
            })
        }
        _ => ArgKind::Value,
    }
}

/// What the binding's `Result<T, _>` holds.
enum ReturnKind {
    Unit,
    Handle,
    Value,
}

fn return_type(output: &ReturnType) -> syn::Result<(Type, ReturnKind)> {
    let error = || {
        Error::new(
            output.span(),
            "a binding must return a `Result` whose error converts from `JsCallError`: every call can fail",
        )
    };
    let ReturnType::Type(_, ty) = output else {
        return Err(error());
    };
    let Type::Path(path) = &**ty else {
        return Err(error());
    };
    let last = path.path.segments.last().ok_or_else(error)?;
    let PathArguments::AngleBracketed(generics) = &last.arguments else {
        return Err(error());
    };
    // Aliases count too, such as `dioxus::Result<T>` or an app's own `AppResult<T>`.
    if !last.ident.to_string().ends_with("Result")
        || generics.args.is_empty()
        || generics.args.len() > 2
    {
        return Err(error());
    }
    let Some(GenericArgument::Type(ok)) = generics.args.first() else {
        return Err(error());
    };
    let kind = match ok {
        Type::Tuple(tuple) if tuple.elems.is_empty() => ReturnKind::Unit,
        Type::Path(path)
            if path
                .path
                .segments
                .last()
                .is_some_and(|last| last.ident == "JsHandle") =>
        {
            ReturnKind::Handle
        }
        _ => ReturnKind::Value,
    };
    Ok((ok.clone(), kind))
}

fn binding(
    krate: &Path,
    source: &Snippet,
    function: ForeignItemFn,
    export: String,
) -> syn::Result<TokenStream2> {
    let ForeignItemFn {
        attrs, vis, sig, ..
    } = function;
    if sig.asyncness.is_none() {
        return Err(Error::new(
            sig.fn_token.span,
            "bindings must be `async`: the page may answer later",
        ));
    }
    if !sig.generics.params.is_empty() {
        return Err(Error::new(
            sig.generics.span(),
            "bindings cannot be generic: their JavaScript is fixed",
        ));
    }
    let (ok_type, return_kind) = return_type(&sig.output)?;

    let mut names = Vec::new();
    let mut web_args = Vec::new();
    let mut native_args = Vec::new();
    for (index, input) in sig.inputs.iter().enumerate() {
        let FnArg::Typed(typed) = input else {
            return Err(Error::new(input.span(), "bindings take no `self`"));
        };
        let Pat::Ident(pat) = &*typed.pat else {
            return Err(Error::new(
                typed.pat.span(),
                "binding arguments must be plain names",
            ));
        };
        let name = &pat.ident;
        names.push(format_ident!("arg{}", index));
        let (web, native) = match arg_kind(&typed.ty) {
            ArgKind::Primitive(primitive) => {
                let value = match primitive {
                    Primitive::Owned | Primitive::Str => quote!(#name),
                    Primitive::StringRef => quote!(#name.as_str()),
                    Primitive::Copied => quote!(*#name),
                };
                (
                    quote!(#krate::__private::wasm_bindgen::JsValue::from(#value)),
                    quote!(#krate::__private::Arg::value(&#name)),
                )
            }
            ArgKind::Element => (
                quote!(#krate::__private::element_to_js(&#name)?),
                quote!(#krate::__private::Arg::element(&#name)),
            ),
            ArgKind::Sender => (
                quote!(#krate::__private::sender_to_js(#name)),
                quote!(#krate::__private::Arg::sender(#name)),
            ),
            ArgKind::Receiver => (
                quote!(#krate::__private::receiver_to_js(#name)),
                quote!(#krate::__private::Arg::receiver(#name)),
            ),
            ArgKind::Value => (
                quote!(#krate::__private::to_js(&#name)?),
                quote!(#krate::__private::Arg::value(&#name)),
            ),
        };
        web_args.push(web);
        native_args.push(native);
    }

    let (web_result, native_result) = match return_kind {
        ReturnKind::Unit => (
            quote!(#krate::__private::unit_from_js(__value)),
            quote!(__reply.unit()),
        ),
        ReturnKind::Handle => (
            quote!(#krate::__private::handle_from_js(__value)),
            quote!(__reply.handle()),
        ),
        ReturnKind::Value => (
            quote!(#krate::__private::from_js::<#ok_type>(__value)),
            quote!(__reply.value::<#ok_type>()),
        ),
    };
    let (web_result, native_result) = (
        quote!(#web_result.map_err(::core::convert::Into::into)),
        quote!(#native_result.map_err(::core::convert::Into::into)),
    );

    let web_attr = &source.web;
    let native_source = &source.native;
    let output = &sig.output;
    let ident = &sig.ident;
    let inputs = &sig.inputs;
    let js_value = quote!(#krate::__private::wasm_bindgen::JsValue);

    Ok(quote! {
        #[cfg(target_arch = "wasm32")]
        #(#attrs)*
        #vis async fn #ident(#inputs) #output {
            #[#krate::__private::wasm_bindgen::prelude::wasm_bindgen(
                wasm_bindgen = #krate::__private::wasm_bindgen,
                #web_attr
            )]
            extern "C" {
                #[wasm_bindgen(js_name = #export, catch)]
                fn __dioxus_js_import(#(#names: #js_value),*)
                    -> ::core::result::Result<#js_value, #js_value>;
            }
            let __value = #krate::__private::settle(__dioxus_js_import(#(#web_args),*)).await?;
            #web_result
        }

        #[cfg(not(target_arch = "wasm32"))]
        #(#attrs)*
        #vis async fn #ident(#inputs) #output {
            static __DIOXUS_JS_MODULE: #krate::__private::JsModule =
                #krate::__private::JsModule::new(#native_source);
            let __reply = #krate::__private::call(
                &__DIOXUS_JS_MODULE,
                #export,
                ::std::vec![#(#native_args),*],
            )
            .await?;
            #native_result
        }
    })
}
