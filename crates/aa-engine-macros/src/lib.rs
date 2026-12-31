//! `#[command]` turns an engine function into a registry entry, and `command_list!` collects the
//! entries. Both are used only inside `aa-engine`; see `aa_engine::registry`.
//!
//! The entry for `fn book_rename(app: Engine, state: State<AppState>, book_id: String)` is a
//! hidden `__aa_cmd_book_rename()` that returns a `CommandSpec`: the id `"book_rename"`, one
//! parameter `bookId` (the camelCase name the UI already sends), and a runner that reads that
//! parameter from a JSON object. `Engine` and `State<..>` parameters are supplied by the engine,
//! not read from JSON.

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::{FnArg, Ident, ItemFn, LitStr, Pat, Path, ReturnType, Token, Type};

/// `#[command]` runs where the host calls it (the desktop: the UI thread).
/// `#[command(background)]` asks the host to run it off that thread: Sync, sign-in, imports,
/// anything slow.
#[proc_macro_attribute]
pub fn command(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand_command(attr.into(), item.into()) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn last_ident(ty: &Type) -> Option<String> {
    match ty {
        Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        Type::Reference(r) => last_ident(&r.elem),
        _ => None,
    }
}

/// `book_id` → `bookId`, the key Tauri used for the same argument.
fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for (i, ch) in name.trim_start_matches('_').chars().enumerate() {
        if ch == '_' {
            upper = i > 0;
        } else if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn expand_command(
    attr: proc_macro2::TokenStream,
    item: proc_macro2::TokenStream,
) -> syn::Result<proc_macro2::TokenStream> {
    let background = if attr.is_empty() {
        false
    } else {
        let ident: Ident = syn::parse2(attr)?;
        if ident != "background" {
            return Err(syn::Error::new(ident.span(), "expected `background`"));
        }
        true
    };
    let func: ItemFn = syn::parse2(item)?;
    let name = &func.sig.ident;
    let vis = &func.vis;
    let id = LitStr::new(&name.to_string(), name.span());
    let spec_fn = format_ident!("__aa_cmd_{}", name);
    let is_async = func.sig.asyncness.is_some();

    let mut reads = Vec::new();
    let mut call = Vec::new();
    let mut params = Vec::new();
    for arg in &func.sig.inputs {
        let FnArg::Typed(pt) = arg else {
            return Err(syn::Error::new_spanned(arg, "a command takes no `self`"));
        };
        let Pat::Ident(pat) = &*pt.pat else {
            return Err(syn::Error::new_spanned(
                &pt.pat,
                "use a plain parameter name",
            ));
        };
        let ident = &pat.ident;
        let ty = &pt.ty;
        match last_ident(ty).as_deref() {
            Some("Engine") => call.push(quote!(::core::clone::Clone::clone(__engine))),
            Some("State") => call.push(quote!(::aa_engine::State::of(__engine))),
            _ => {
                // `r#type` is sent as `type`.
                let key = camel(&ident.unraw().to_string());
                let key_lit = LitStr::new(&key, Span::call_site());
                let required = last_ident(ty).as_deref() != Some("Option");
                let ty_text = quote!(#ty).to_string().replace(' ', "");
                let ty_lit = LitStr::new(&ty_text, Span::call_site());
                reads.push(quote! {
                    let #ident: #ty = ::aa_engine::registry::arg(&__args, #key_lit)?;
                });
                call.push(quote!(#ident));
                params.push(quote! {
                    ::aa_engine::registry::ParamSpec {
                        name: #key_lit,
                        rust_type: #ty_lit,
                        required: #required,
                    }
                });
            }
        }
    }

    let invoke = if is_async {
        quote!(__engine.block_on(#name(#(#call),*)))
    } else {
        quote!(#name(#(#call),*))
    };
    let returns_result = match &func.sig.output {
        ReturnType::Default => false,
        ReturnType::Type(_, ty) => last_ident(ty).as_deref() == Some("Result"),
    };
    let finish = if returns_result {
        quote! {
            let __out = #invoke.map_err(::core::convert::Into::<::aa_engine::InvokeError>::into)?;
            ::aa_engine::registry::to_json(&__out)
        }
    } else {
        quote! {
            let __out = #invoke;
            ::aa_engine::registry::to_json(&__out)
        }
    };

    Ok(quote! {
        #func

        #[doc(hidden)]
        #[allow(clippy::needless_pass_by_value)]
        #vis fn #spec_fn() -> ::aa_engine::registry::CommandSpec {
            fn __run(
                __engine: &::aa_engine::Engine,
                __args: ::aa_engine::registry::Value,
            ) -> ::core::result::Result<::aa_engine::registry::Value, ::aa_engine::InvokeError> {
                #(#reads)*
                #finish
            }
            ::aa_engine::registry::CommandSpec {
                id: #id,
                background: #background || #is_async,
                params: &[#(#params),*],
                run: __run,
            }
        }
    })
}

/// `command_list![commands::book_rename, plan::plan_get]` → a `Vec<CommandSpec>` of those
/// commands, in order.
#[proc_macro]
pub fn command_list(input: TokenStream) -> TokenStream {
    let parser = Punctuated::<Path, Token![,]>::parse_terminated;
    let paths = match parser.parse(input) {
        Ok(paths) => paths,
        Err(err) => return err.to_compile_error().into(),
    };
    let specs = paths.into_iter().map(|mut path| {
        if let Some(last) = path.segments.last_mut() {
            last.ident = format_ident!("__aa_cmd_{}", last.ident);
        }
        quote!(#path())
    });
    quote!(::std::vec![#(#specs),*]).into()
}
