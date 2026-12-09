use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::punctuated::Punctuated;
use syn::{Error, Expr, ItemFn, Lit, LitStr, Token, parse_macro_input};

use crate::helpers::{expand_line_expr, expand_lines, expand_string_expr};
use crate::nodes::{LineArgs, ParagraphArgs, is_trailer_next, parse_until_delimiter};

pub fn ifview(
    _attr: TokenStream,
    item: TokenStream,
) -> TokenStream {
    let input = parse_macro_input!(item as ItemFn);

    let name = &input.sig.ident;

    let vis_error = match &input.vis {
        syn::Visibility::Inherited => None,
        vis => Some(
            Error::new_spanned(
                vis,
                "`#[ifview]` pages are always `pub(crate)`: remove the visibility modifier",
            )
            .to_compile_error(),
        ),
    };

    if input.sig.inputs.len() > 1 {
        return Error::new_spanned(
            &input.sig.inputs,
            "ifview functions take at most one input: the `&mut C` context",
        )
        .to_compile_error()
        .into();
    }

    // A param-less page binds to the crate's `context!(..)` type. The path is resolved by the
    // compiler in the author's crate, so the macro never needs to know a context type's name.
    let (ctx_type, ctx_rebind, ctx_accessor) = match input.sig.inputs.first() {
        None => (
            quote!(crate::__IfengineContext),
            quote! {},
            quote! { &mut *__ifengine_ctx },
        ),
        Some(ctx_arg) => {
            let (ctx_type, ctx_ident) = if let syn::FnArg::Typed(pat_type) = ctx_arg
                && let syn::Type::Reference(ty_ref) = &*pat_type.ty
                && ty_ref.mutability.is_some()
            {
                let ident = match &*pat_type.pat {
                    syn::Pat::Ident(p) => p.ident.clone(),
                    _ => syn::Ident::new("__ifengine_ctx", proc_macro2::Span::call_site()),
                };
                (&*ty_ref.elem, ident)
            } else {
                return Error::new_spanned(ctx_arg, "Expected a &mut C type")
                    .to_compile_error()
                    .into();
            };

            (
                quote!(#ctx_type),
                quote! {
                    #[allow(unused_variables)]
                    let #ctx_arg = &mut *__ifengine_ctx;
                },
                // Keep the accessor tied to the author's binding. Reborrowing through the
                // hidden reference directly would conflict when the binding is used later.
                quote! { &mut *#ctx_ident },
            )
        }
    };

    let original_block = &input.block;

    let bind_ctx = quote! {
        #[allow(unused_variables, unused_mut)]
        let mut __ifengine_ctx = &mut __ifengine_game.context;
        #ctx_rebind
        #[allow(unused_macros)]
        macro_rules! __ifengine_ctx {
            () => { #ctx_accessor };
        }
    };

    // Span the generated wrapper at the author's own `fn` so diagnostics about the page as a
    // whole (notably `dead_code` for pages nothing links to) are attributed to authored code
    // rather than suppressed as an external macro expansion. Interpolated token streams keep
    // their own spans, so errors inside the page body still point at the body.
    let span = input.sig.fn_token.span;

    let expanded = quote_spanned! {span=>
        #vis_error

        pub(crate) fn #name(__ifengine_game: &mut ifengine::Game<#ctx_type>)
        -> ifengine::core::Response
        {
            let __ifengine_pre_embed = __ifengine_game.pre_embed.clone();
            let __ifengine_post_embed = __ifengine_game.post_embed.clone();
            let __ifengine_simulating = __ifengine_game.simulating();
            #bind_ctx
            let __ifengine_game_tags = &mut __ifengine_game.tags;
            let __ifengine_game = &mut __ifengine_game.inner;
            let __ifengine_page_id: &'static str = concat!(module_path!(), "::", stringify!(#name));
            let mut __ifengine_page_state = ifengine::core::PageState::new_with_embeds(
                __ifengine_game.page_id(__ifengine_page_id),
                __ifengine_game.fresh(),
                __ifengine_simulating,
                __ifengine_game.state.get_page_mut(__ifengine_page_id),
                __ifengine_game_tags,
                __ifengine_pre_embed,
                __ifengine_post_embed,
            );

            #original_block

            #[allow(unreachable_code)]
            __ifengine_page_state.into_response_with_context(__ifengine_ctx)
        }

        ifengine::register_page! {
            ifengine::core::RegisteredPage {
                id: concat!(module_path!(), "::", stringify!(#name)),
                factory: |id: ifengine::core::PageId| ifengine::core::PageHandle::new::<#ctx_type>(id, #name),
            }
        }
    };

    expanded.into()
}

// ---------------- View Direct Push Macros ----------------

pub fn push(input: TokenStream) -> TokenStream {
    let expr = parse_macro_input!(input as Expr);

    let expanded = quote! {
        __ifengine_page_state.push(
            #expr
        );
    };

    expanded.into()
}

pub fn clear(_input: TokenStream) -> TokenStream {
    let expanded = quote! {
        __ifengine_page_state.clear();
    };

    TokenStream::from(expanded)
}

pub fn paragraph(input: TokenStream) -> TokenStream {
    let ParagraphArgs {
        maybe_key,
        exprs,
        max_clicks,
        classes,
        trailer,
    } = syn::parse_macro_input!(input as ParagraphArgs);

    let key = maybe_key.into_tokens();
    let string_expr = match trailer {
        Some(s) => quote!(#s),
        None => quote!(""),
    };

    let lines = expand_lines(exprs);

    let max_check = match max_clicks {
        Some(max_expr) => quote! {
            let __max_clicks: u64 = (#max_expr) as u64;
            if (__clicked_count as u64) >= __max_clicks {
                __out_line.clear_actions(|span| {
                    span.action.iter().any(|a| matches!(a, ifengine::core::Action::SetDirty(_, k) if *k == __ifengine_key))
                });
            }
        },
        None => quote! {},
    };

    let expanded = quote! {{
        let __ifengine_key = #key;
        let mut __clicked_target: Option<String> = None;
        let mut __clicked_count: usize = 0usize;
        let mut __counted_links: Vec<u64> = Vec::new();

        let __line_items: Vec<ifengine::view::Line> = vec![#(#lines),*];
        #[allow(unused_mut)]
        let mut __out_line = ifengine::view::Line::from_iter(__line_items)
            #(.cls(#classes))*
            .interleave_actions::<false>(|__i, link_span| {
                let hk = ifengine::core::key::hash_key(&link_span.content);

                // Claim the pending click only when its location payload belongs to this
                // paragraph, so paragraphs sharing link text do not steal each other's clicks.
                if __ifengine_page_state.poll_click(hk, u64::MAX, Some(__ifengine_key)) {
                    __clicked_target = Some(link_span.content.clone());
                }

                if let Some(val) = __ifengine_page_state.get(hk) {
                    // Sum each distinct link's count once for the paragraph-wide click limit.
                    if !__counted_links.contains(&hk) {
                        __counted_links.push(hk);
                        __clicked_count += (val & ifengine::core::key::LINK_COUNT_MASK) as usize;
                    }
                    // A link stops offering an action once it has been clicked.
                    if (val & ifengine::core::key::LINK_COUNT_MASK) != 0 {
                        return ifengine::core::Actions::new();
                    }
                }

                ifengine::core::Actions::from(vec![
                    ifengine::core::Action::SetDirty(hk, __ifengine_key),
                    ifengine::core::Action::SetBit(__ifengine_key, __i.min(u8::MAX as usize) as u8),
                ])
            });

        #max_check

        __ifengine_page_state.push(
            ifengine::view::StampedObject {
                id: Some(__ifengine_key),
                object: ifengine::view::Object::Paragraph(
                    __out_line,
                    #string_expr,
                ),
            }
        );

        ifengine::elements::PData {
            clicked: __clicked_target,
            bits: __ifengine_page_state.get(__ifengine_key).unwrap_or(0),
            key: __ifengine_key,
        }
    }};

    expanded.into()
}

pub fn paragraphs(input: TokenStream) -> TokenStream {
    let LineArgs {
        exprs,
        classes,
        trailer,
        ..
    } = syn::parse_macro_input!(input as LineArgs);

    let string_expr = match trailer {
        Some(s) => quote!(#s),
        None => quote!(""),
    };

    let push_lines = exprs.iter().map(|expr| {
        let line = expand_line_expr(expr);
        quote! {
            __ifengine_page_state.push(
                ifengine::view::StampedObject {
                    id: Some(__ifengine_page_state.auto_key()),
                    object: ifengine::view::Object::Paragraph(
                        (#line)#(.cls(#classes))*,
                        #string_expr
                    ),
                }
            );
        }
    });

    let expanded = quote! {
        #(#push_lines)*
    };

    TokenStream::from(expanded)
}

pub fn h(input: TokenStream) -> TokenStream {
    let exprs_parsed = parse_macro_input!(input with Punctuated<Expr, Token![,]>::parse_terminated);
    let exprs: Vec<&Expr> = exprs_parsed.iter().collect();

    if exprs.len() != 2 {
        return Error::new_spanned(
            exprs_parsed,
            "macro expects exactly 2 arguments: text and level",
        )
        .to_compile_error()
        .into();
    }

    let text = expand_string_expr(exprs[0]);
    let level = exprs[1];

    let expanded = quote! {
        __ifengine_page_state.push(
            ifengine::view::StampedObject {
                id: Some(__ifengine_page_state.auto_key()),
                object: ifengine::view::Object::Heading(
                    ifengine::view::Span::from(#text),
                    #level
                ),
            }
        );
    };

    TokenStream::from(expanded)
}

pub fn hr(_input: TokenStream) -> TokenStream {
    let expanded = quote! {
        __ifengine_page_state.push(
            ifengine::view::StampedObject {
                id: Some(__ifengine_page_state.auto_key()),
                object: ifengine::view::Object::Break,
            }
        );
    };

    TokenStream::from(expanded)
}

pub fn br(input: TokenStream) -> TokenStream {
    let n = if input.is_empty() {
        quote!(1u8)
    } else {
        let expr = parse_macro_input!(input as Expr);
        quote!((#expr) as u8)
    };

    let expanded = quote! {
        __ifengine_page_state.push(
            ifengine::view::StampedObject {
                id: Some(__ifengine_page_state.auto_key()),
                object: ifengine::view::Object::Empty(#n),
            }
        );
    };

    TokenStream::from(expanded)
}

pub fn img(input: TokenStream) -> TokenStream {
    let exprs_parsed = parse_macro_input!(input with Punctuated<Expr, Token![,]>::parse_terminated);
    let exprs: Vec<&Expr> = exprs_parsed.iter().collect();

    let (path_expr, size_expr) = match exprs.len() {
        1 => (exprs[0], None),
        2 => (exprs[0], Some(exprs[1])),
        _ => {
            return Error::new_spanned(exprs_parsed, "image! macro expects 1 or 2 arguments")
                .to_compile_error()
                .into();
        }
    };

    let image_tokens = if let Expr::Lit(lit) = path_expr
        && let Lit::Str(s) = &lit.lit
    {
        let path = s.value();
        if path.starts_with("http://") || path.starts_with("https://") {
            if let Some(size) = size_expr {
                quote! { ifengine::view::Image::new_url(#path).with_size(#size) }
            } else {
                quote! { ifengine::view::Image::new_url(#path) }
            }
        } else {
            if let Some(size) = size_expr {
                quote! { ifengine::view::Image::new_local(#path, include_bytes!(#path)).with_size(#size) }
            } else {
                quote! { ifengine::view::Image::new_local(#path, include_bytes!(#path)) }
            }
        }
    } else {
        return Error::new_spanned(path_expr, "expected string literal")
            .to_compile_error()
            .into();
    };

    let expanded = quote! {
        __ifengine_page_state.push(
            ifengine::view::StampedObject {
                id: Some(__ifengine_page_state.auto_key()),
                object: ifengine::view::Object::Image(#image_tokens),
            }
        );
    };

    TokenStream::from(expanded)
}

pub struct EmbedInput {
    pub target_fn: Option<Expr>,
    pub ctx: Option<Expr>,
    pub render_data: Option<LitStr>,
}

impl syn::parse::Parse for EmbedInput {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut target_fn = None;
        let mut ctx = None;
        let mut render_data = None;

        if is_trailer_next(input) {
            let _ = input.parse::<Token![::]>()?;
            render_data = Some(input.parse()?);
            return Ok(EmbedInput {
                target_fn,
                ctx,
                render_data,
            });
        }

        if !input.is_empty() {
            let fn_tokens = parse_until_delimiter(input)?;
            if !fn_tokens.is_empty() {
                target_fn = Some(syn::parse2(fn_tokens)?);
            }

            if input.peek(Token![,]) {
                let _ = input.parse::<Token![,]>()?;
                if !is_trailer_next(input) && !input.is_empty() {
                    let ctx_tokens = parse_until_delimiter(input)?;
                    if !ctx_tokens.is_empty() {
                        ctx = Some(syn::parse2(ctx_tokens)?);
                    }
                }
            }

            if is_trailer_next(input) {
                let _ = input.parse::<Token![::]>()?;
                render_data = Some(input.parse()?);
            }
        }

        Ok(EmbedInput {
            target_fn,
            ctx,
            render_data,
        })
    }
}

#[allow(non_snake_case)]
pub fn r#YIELD(input: TokenStream) -> TokenStream {
    if input.is_empty() {
        let expanded = quote! {{
            return __ifengine_page_state.into_response_with_context(__ifengine_ctx);
        }};
        return expanded.into();
    }

    let expr: Expr = match syn::parse::Parser::parse2(
        syn::parse::Parse::parse,
        proc_macro2::TokenStream::from(input),
    ) {
        Ok(e) => e,
        Err(e) => return e.to_compile_error().into(),
    };

    let condition = match crate::helpers::condition_of(&expr) {
        Ok(condition) => condition,
        Err(e) => return e.to_compile_error().into(),
    };

    let expanded = quote! {{
        if !( #condition ) {
            return __ifengine_page_state.into_response_with_context(__ifengine_ctx);
        }
    }};
    expanded.into()
}

pub fn embed(input: TokenStream) -> TokenStream {
    let EmbedInput {
        target_fn,
        ctx,
        render_data,
    } = syn::parse_macro_input!(input as EmbedInput);

    let data = match render_data {
        Some(s) => quote!(#s),
        None => quote!(""),
    };

    let expanded = match target_fn {
        None => {
            quote! {
                __ifengine_page_state.push_empty_embed(#data)
            }
        }
        Some(f) => {
            let ctx_expr = match ctx {
                Some(c) => quote!(#c),
                None => quote!(__ifengine_ctx!()),
            };

            quote! {
                match __ifengine_page_state.embed_with_render_data(#f, #ctx_expr, #data) {
                    ifengine::core::Response::View(__v) => __v,
                    __other => return __other,
                }
            }
        }
    };

    TokenStream::from(expanded)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtendVariant {
    #[default]
    Span,
    Choice,
    Object,
}

pub type ExtendKind = ExtendVariant;

impl syn::parse::Parse for ExtendVariant {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let ident: syn::Ident = input.parse()?;
        match ident.to_string().as_str() {
            "Span" => Ok(ExtendVariant::Span),
            "Choice" => Ok(ExtendVariant::Choice),
            "Object" => Ok(ExtendVariant::Object),
            _ => Err(syn::Error::new(
                ident.span(),
                "expected ExtendVariant: Choice | Object | Span",
            )),
        }
    }
}

pub struct ExtendInput {
    pub kind: ExtendVariant,
    pub exprs: Vec<Expr>,
}

impl syn::parse::Parse for ExtendInput {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut kind = ExtendVariant::Span;

        if input.peek(syn::Ident) {
            let ahead = input.fork();
            if let Ok(ident) = ahead.parse::<syn::Ident>()
                && ahead.peek(Token![,])
            {
                match ident.to_string().as_str() {
                    "Choice" => {
                        kind = ExtendVariant::Choice;
                        let _: syn::Ident = input.parse()?;
                        let _: Token![,] = input.parse()?;
                    }
                    "Object" => {
                        kind = ExtendVariant::Object;
                        let _: syn::Ident = input.parse()?;
                        let _: Token![,] = input.parse()?;
                    }
                    "Span" => {
                        kind = ExtendVariant::Span;
                        let _: syn::Ident = input.parse()?;
                        let _: Token![,] = input.parse()?;
                    }
                    _ => {}
                }
            }
        }

        let exprs = Punctuated::<Expr, Token![,]>::parse_terminated(input)?
            .into_iter()
            .collect();

        Ok(ExtendInput { kind, exprs })
    }
}

pub fn extend(input: TokenStream) -> TokenStream {
    let ExtendInput { kind, exprs } = parse_macro_input!(input as ExtendInput);
    let mut evals = Vec::new();
    let mut pushes = Vec::new();

    match kind {
        ExtendKind::Choice => {
            for (i, expr) in exprs.into_iter().enumerate() {
                let temp_ident = syn::Ident::new(
                    &format!("__ifengine_choice_{i}"),
                    proc_macro2::Span::call_site(),
                );
                evals.push(quote! {
                    let #temp_ident = ifengine::view::IntoNumberedLine::into_numbered_line(#expr);
                });
                pushes.push(quote! {
                    let (__num, __line) = #temp_ident;
                    let __num = match __num {
                        Some(__n) => __n,
                        None => __choices.last().map_or(0, |(prev, _)| prev.saturating_add(1)),
                    };
                    __choices.push((__num, __line));
                });
            }

            let expanded = quote! {
                {
                    #(#evals)*
                    if let Some(__ifengine_last) = __ifengine_page_state.last_mut() {
                        if let ifengine::view::Object::Choice(__choices) = &mut __ifengine_last.object {
                            #(#pushes)*
                        }
                    }
                }
            };
            TokenStream::from(expanded)
        }
        ExtendKind::Object => {
            for (i, expr) in exprs.into_iter().enumerate() {
                let temp_ident = syn::Ident::new(
                    &format!("__ifengine_obj_{i}"),
                    proc_macro2::Span::call_site(),
                );
                evals.push(quote! {
                    let #temp_ident = #expr;
                });
                pushes.push(quote! {
                    __view.push(ifengine::view::StampedObject::from(#temp_ident));
                });
            }

            let expanded = quote! {
                {
                    #(#evals)*
                    if let Some(__ifengine_last) = __ifengine_page_state.last_mut() {
                        if let ifengine::view::Object::Embed(__view, _) = &mut __ifengine_last.object {
                            #(#pushes)*
                        }
                    }
                }
            };
            TokenStream::from(expanded)
        }
        ExtendKind::Span => {
            for (i, expr) in exprs.into_iter().enumerate() {
                let line_expr = expand_line_expr(&expr);
                let temp_ident = syn::Ident::new(
                    &format!("__ifengine_line_{i}"),
                    proc_macro2::Span::call_site(),
                );
                evals.push(quote! {
                    let mut #temp_ident: ifengine::view::Line = #line_expr;
                });
                pushes.push(quote! {
                    __line.spans.append(&mut #temp_ident.spans);
                    __line.classes.append(&mut #temp_ident.classes);
                });
            }

            let expanded = quote! {
                {
                    #(#evals)*
                    if let Some(__ifengine_last) = __ifengine_page_state.last_mut() {
                        match &mut __ifengine_last.object {
                            ifengine::view::Object::Paragraph(__line, _) => {
                                #(#pushes)*
                            }
                            _ => {}
                        }
                    }
                }
            };
            TokenStream::from(expanded)
        }
    }
}
