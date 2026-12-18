//! Implementation of `#[derive(Node)]`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Ident, LitStr, Result, Type};

/// The engine crates, which reach `ember-core` and `ember-scene` by
/// their own names: they sit below the `ember` facade and never depend
/// on it.
const ENGINE_CRATES: &[&str] = &[
    "ember-core",
    "ember-macros",
    "ember-servers",
    "ember-input",
    "ember-render-macroquad",
    "ember-audio-macroquad",
    "ember-scene",
    "ember-ui",
    "ember-assets",
    "ember-editor",
    "ember-stdlib",
];

/// Paths to `ember-core` and `ember-scene` for the crate being compiled.
/// An engine crate names them directly; anything else (a game) goes
/// through the facade, so it needs only `ember` in its `Cargo.toml`.
fn crate_paths() -> (TokenStream, TokenStream) {
    let package = std::env::var("CARGO_PKG_NAME").unwrap_or_default();
    if ENGINE_CRATES.contains(&package.as_str()) {
        (quote!(::ember_core), quote!(::ember_scene))
    } else {
        (
            quote!(::ember::__private::ember_core),
            quote!(::ember::__private::ember_scene),
        )
    }
}

pub fn derive(input: DeriveInput) -> Result<TokenStream> {
    let (core, scene) = crate_paths();
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let class_name = parse_class_name(&input)?;
    verify_struct_has_name_field(&input)?;
    let properties = property_methods(&exported_fields(&input)?, &core, &scene);

    Ok(quote! {
        impl #impl_generics #core::Object for #name #ty_generics #where_clause {
            fn class_name() -> &'static str
            where
                Self: Sized,
            {
                #class_name
            }
            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn ::std::any::Any {
                self
            }
        }

        impl #impl_generics #scene::NodeName for #name #ty_generics #where_clause {
            fn name(&self) -> &str {
                &self.name
            }
            fn set_name(&mut self, name: ::std::string::String) {
                self.name = name;
            }
            #properties
        }
    })
}

/// An exported field: its name, type and `#[export(enum = "…")]` values
/// (ADR-049).
struct Exported {
    ident: Ident,
    ty: Type,
    values: Option<Vec<String>>,
    /// `#[transform]`: a `Transform2D` field saved as `position`,
    /// `rotation` and `scale` (ADR-064).
    transform: bool,
    /// The first paragraph of the field's doc comment, on one line: what
    /// the property does, for the inspector's tooltip and `classes`.
    doc: String,
}

/// The first paragraph of the `///` comment in `attrs`, its lines joined
/// with spaces and its backticks dropped ("" without one).
fn doc_of(attrs: &[syn::Attribute]) -> String {
    let mut words: Vec<String> = Vec::new();
    for attr in attrs.iter().filter(|a| a.path().is_ident("doc")) {
        let syn::Meta::NameValue(nv) = &attr.meta else {
            continue;
        };
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) = &nv.value
        else {
            continue;
        };
        let value = s.value();
        // Each `///` line is an attribute of its own; an empty one ends
        // the paragraph.
        if value.trim().is_empty() && !words.is_empty() {
            return words.join(" ");
        }
        for line in value.lines() {
            let line = line.trim();
            if line.is_empty() {
                if !words.is_empty() {
                    return words.join(" ");
                }
                continue;
            }
            // Plain text: the inspector shows no Markdown.
            words.push(line.replace('`', ""));
        }
    }
    words.join(" ")
}

/// `#[export]` fields, in declaration order (ADR-037).
fn exported_fields(input: &DeriveInput) -> Result<Vec<Exported>> {
    let Data::Struct(data) = &input.data else {
        return Ok(Vec::new()); // reported by verify_struct_has_name_field
    };
    let mut out = Vec::new();
    for field in &data.fields {
        let mut export = false;
        let mut values = None;
        let transform = field.attrs.iter().any(|a| a.path().is_ident("transform"));
        if transform {
            if field.attrs.iter().any(|a| a.path().is_ident("export")) {
                return Err(syn::Error::new_spanned(
                    field,
                    "#[transform] already exports position, rotation and scale; remove #[export]",
                ));
            }
            if out.iter().any(|e: &Exported| e.transform) {
                return Err(syn::Error::new_spanned(
                    field,
                    "a node has at most one #[transform] field",
                ));
            }
            let Some(ident) = field.ident.clone() else {
                return Err(syn::Error::new_spanned(
                    field,
                    "#[transform] needs a named field",
                ));
            };
            out.push(Exported {
                ident,
                ty: field.ty.clone(),
                values: None,
                transform: true,
                doc: String::new(),
            });
            continue;
        }
        for attr in field.attrs.iter().filter(|a| a.path().is_ident("export")) {
            match &attr.meta {
                syn::Meta::Path(_) => export = true,
                syn::Meta::List(_) => {
                    attr.parse_nested_meta(|meta| {
                        if meta.path.is_ident("skip") {
                            Ok(())
                        } else if meta.path.is_ident("enum") {
                            let list: LitStr = meta.value()?.parse()?;
                            let names: Vec<String> = list
                                .value()
                                .split(',')
                                .map(|n| n.trim().to_string())
                                .collect();
                            if names.iter().any(String::is_empty) {
                                return Err(syn::Error::new_spanned(
                                    &list,
                                    "#[export(enum = \"A,B\")] needs non-empty names",
                                ));
                            }
                            export = true;
                            values = Some(names);
                            Ok(())
                        } else {
                            Err(meta.error(
                                "expected #[export], #[export(skip)] or #[export(enum = \"A,B\")]",
                            ))
                        }
                    })?;
                }
                syn::Meta::NameValue(nv) => {
                    return Err(syn::Error::new_spanned(nv, "expected #[export]"));
                }
            }
        }
        if !export {
            continue;
        }
        let Some(ident) = field.ident.clone() else {
            return Err(syn::Error::new_spanned(
                field,
                "#[export] needs a named field",
            ));
        };
        if ident == "name" {
            return Err(syn::Error::new_spanned(
                field,
                "`name` is the node's name and is always saved; remove #[export]",
            ));
        }
        out.push(Exported {
            ident,
            ty: field.ty.clone(),
            values,
            transform: false,
            doc: doc_of(&field.attrs),
        });
    }
    Ok(out)
}

/// `property_list` / `get_property` / `set_property` for the exported
/// fields, and `transform` / `transform_mut` for a `#[transform]` field.
/// Nothing when there are none: the `NodeName` defaults apply.
fn property_methods(fields: &[Exported], core: &TokenStream, scene: &TokenStream) -> TokenStream {
    if fields.is_empty() {
        return TokenStream::new();
    }
    // One entry per saved key: (key, place, type). A `#[transform]` field
    // gives three keys whose type is inferred from the place.
    let mut keys: Vec<String> = Vec::new();
    let mut places: Vec<TokenStream> = Vec::new();
    let mut readers: Vec<TokenStream> = Vec::new();
    for f in fields {
        let ident = &f.ident;
        if f.transform {
            for part in ["position", "rotation", "scale"] {
                let part_ident = Ident::new(part, ident.span());
                keys.push(part.to_string());
                places.push(quote!(self.#ident.#part_ident));
                readers.push(quote!(#core::VariantValue::from_variant(value)));
            }
        } else {
            let ty = &f.ty;
            keys.push(ident.unraw().to_string());
            places.push(quote!(self.#ident));
            readers.push(quote!(<#ty as #core::VariantValue>::from_variant(value)));
        }
    }
    let transform = fields.iter().find(|f| f.transform).map(|f| {
        let ident = &f.ident;
        quote! {
            fn transform(&self) -> ::std::option::Option<&#core::math::Transform2D> {
                ::std::option::Option::Some(&self.#ident)
            }
            fn transform_mut(&mut self) -> ::std::option::Option<&mut #core::math::Transform2D> {
                ::std::option::Option::Some(&mut self.#ident)
            }
        }
    });
    let hinted = fields.iter().filter_map(|f| {
        let values = f.values.as_ref()?;
        let key = f.ident.unraw().to_string();
        Some(quote! { #key => #scene::PropertyHint::Enum(&[#(#values),*]), })
    });
    let hint = quote! {
        fn property_hint(&self, key: &str) -> #scene::PropertyHint {
            match key {
                #(#hinted)*
                _ => #scene::PropertyHint::None,
            }
        }
    };
    // A field's own comment, else the engine's words for a common key
    // (`position`, `z`, `material`…).
    let documented = fields.iter().filter(|f| !f.doc.is_empty()).map(|f| {
        let key = f.ident.unraw().to_string();
        let doc = &f.doc;
        quote! { #key => #doc, }
    });
    let doc = quote! {
        fn property_doc(&self, key: &str) -> &'static str {
            match key {
                #(#documented)*
                _ => #scene::common_property_doc(key),
            }
        }
    };
    quote! {
        #hint
        #doc
        #transform
        fn property_list(&self) -> &'static [&'static str] {
            &[#(#keys),*]
        }
        fn get_property(&self, key: &str) -> ::std::option::Option<#core::Variant> {
            match key {
                #(#keys => ::std::option::Option::Some(
                    #core::VariantValue::to_variant(&#places)
                ),)*
                _ => ::std::option::Option::None,
            }
        }
        fn set_property(&mut self, key: &str, value: &#core::Variant) -> bool {
            match key {
                #(#keys => match #readers {
                    ::std::option::Option::Some(v) => {
                        #places = v;
                        true
                    }
                    ::std::option::Option::None => false,
                },)*
                _ => false,
            }
        }
    }
}

fn parse_class_name(input: &DeriveInput) -> Result<LitStr> {
    for attr in &input.attrs {
        if !attr.path().is_ident("class_name") {
            continue;
        }
        return match &attr.meta {
            syn::Meta::NameValue(nv) => {
                if let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) = &nv.value
                {
                    Ok(s.clone())
                } else {
                    Err(syn::Error::new_spanned(
                        &nv.value,
                        "#[class_name] expects a string literal",
                    ))
                }
            }
            syn::Meta::List(list) => syn::parse2::<LitStr>(list.tokens.clone()),
            _ => Err(syn::Error::new_spanned(
                attr,
                "expected #[class_name = \"...\"]",
            )),
        };
    }
    Err(syn::Error::new_spanned(
        input,
        "#[derive(Node)] requires the attribute #[class_name = \"...\"]",
    ))
}

fn verify_struct_has_name_field(input: &DeriveInput) -> Result<()> {
    let fields = match &input.data {
        Data::Struct(data) => &data.fields,
        _ => {
            return Err(syn::Error::new_spanned(
                input,
                "#[derive(Node)] can only be applied to structs",
            ));
        }
    };

    let has_name = fields.iter().any(|f| {
        f.ident.as_ref().is_some_and(|i| i == "name")
            && matches!(&f.ty, syn::Type::Path(p) if p.path.is_ident("String"))
    });

    if !has_name {
        return Err(syn::Error::new_spanned(
            input,
            "#[derive(Node)] requires a field `name: String`",
        ));
    }

    Ok(())
}
