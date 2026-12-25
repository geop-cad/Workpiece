//! `#[derive(Arguments)]`: what an operation's arguments refer to, and
//! the dialog that edits them, from the fields of the arguments.
//!
//! Every field whose type is a reference (`Reference<V>`, one in an
//! `Option`, or a `Vec` of them) is among what the arguments refer to.
//! Those, and the fields that are a `Measure`, a `bool`, an `f64`, a
//! `usize` or a `String`, get a field in the dialog, in the order they stand,
//! labelled by their name. Attributes say the rest:
//!
//! - `#[arg(label = "Open at")]`: what the field is called.
//! - `#[arg(required)]`: a list that has to hold something: the dialog
//!   says so, and a step whose list is empty fails (`Arguments::check`),
//!   saying what `#[arg(required = "pick the faces to draft")]` says.
//! - `#[arg(empty = "All bodies")]`: a reference that may stay empty,
//!   and what it shows while it is.
//! - `#[arg(choice)]`: a field of a type that is a choice of a few (it
//!   has `Choices`), shown as one.
//! - `#[arg(field)]`: a field of another type there is a widget for
//!   (three measures, as X, Y and Z).
//! - `#[arg(nested)]`: a field whose type has arguments of its own
//!   (or a `Vec` of such): what it refers to is referred to. With
//!   `with`, the function makes its widgets.
//! - `#[arg(options = "One way|Both ways")]`: what the two states of a
//!   `bool` are called.
//! - `#[arg(flip)]`: a `bool` shown as the small button that turns
//!   something the other way.
//! - `#[arg(row)]`: the field stands beside the one before it.
//! - `#[arg(when = "self.two")]`: the field shows only while that holds.
//! - `#[arg(among = "WAYS")]`: a choice of only those of its kind that
//!   the slice holds.
//! - `#[arg(label_by = "self.by.label()")]`: what the field is called,
//!   where that depends on the arguments.
//! - `#[arg(one_of = "names(context)")]`: a name (`Option<String>`)
//!   chosen among those the expression gives; with `empty`, none may
//!   be chosen, which shows as that.
//! - `#[arg(with = "path::to::function")]`: the field's widgets are
//!   what `function(&arguments, context)` makes.
//! - `#[arg(icon = "f-depth")]`: the icon beside the field's caption,
//!   where its words do not say it (see `widgets::label_icon`).
//! - `#[arg(icons = "one-way|both-ways")]`: the icons of the two states
//!   of a `bool`, which then show as pictures.
//! - `#[arg(group = "Where")]`: the field is in the part of the
//!   dialog of that name (fields one after another of the same group
//!   are one part, headed by its name).
//! - `#[arg(edits)]`: a reference (or a list of them) to what the step
//!   changes: the bodies it cuts, the edges it rounds. In an assembly it
//!   may be of a placed part, which the step then edits (see
//!   `Arguments::edits`). A field of the type `Targets` is one anyway.
//! - `#[arg(placed)]`: a reference to a piece of a body that may be one
//!   of a placed part's too, which is only looked at (see
//!   `Arguments::borrows`).
//! - `#[arg(hidden)]`: no field in the dialog.

use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Type, parse_macro_input};

/// What is said of a field.
#[derive(Default)]
struct Said {
    label: Option<String>,
    required: bool,
    unpicked: Option<String>,
    empty: Option<String>,
    choice: bool,
    nested: bool,
    hidden: bool,
    edits: bool,
    placed: bool,
    options: Option<String>,
    flip: bool,
    row: bool,
    when: Option<String>,
    among: Option<String>,
    label_by: Option<String>,
    with: Option<String>,
    one_of: Option<String>,
    icon: Option<String>,
    icons: Option<String>,
    group: Option<String>,
}

fn said(field: &syn::Field) -> syn::Result<Said> {
    let mut out = Said::default();
    for attribute in &field.attrs {
        if !attribute.path().is_ident("arg") {
            continue;
        }
        attribute.parse_nested_meta(|meta| {
            let text = |meta: &syn::meta::ParseNestedMeta<'_>| -> syn::Result<String> {
                Ok(meta.value()?.parse::<syn::LitStr>()?.value())
            };
            if meta.path.is_ident("label") {
                out.label = Some(text(&meta)?);
            } else if meta.path.is_ident("empty") {
                out.empty = Some(text(&meta)?);
            } else if meta.path.is_ident("required") {
                out.required = true;
                if meta.input.peek(syn::Token![=]) {
                    out.unpicked = Some(text(&meta)?);
                }
            } else if meta.path.is_ident("choice") || meta.path.is_ident("field") {
                out.choice = true;
            } else if meta.path.is_ident("nested") {
                out.nested = true;
            } else if meta.path.is_ident("hidden") {
                out.hidden = true;
            } else if meta.path.is_ident("edits") {
                out.edits = true;
            } else if meta.path.is_ident("placed") {
                out.placed = true;
            } else if meta.path.is_ident("options") {
                out.options = Some(text(&meta)?);
            } else if meta.path.is_ident("when") {
                out.when = Some(text(&meta)?);
            } else if meta.path.is_ident("among") {
                out.among = Some(text(&meta)?);
            } else if meta.path.is_ident("label_by") {
                out.label_by = Some(text(&meta)?);
            } else if meta.path.is_ident("with") {
                out.with = Some(text(&meta)?);
            } else if meta.path.is_ident("one_of") {
                out.one_of = Some(text(&meta)?);
            } else if meta.path.is_ident("icon") {
                out.icon = Some(text(&meta)?);
            } else if meta.path.is_ident("group") {
                out.group = Some(text(&meta)?);
            } else if meta.path.is_ident("icons") {
                out.icons = Some(text(&meta)?);
            } else if meta.path.is_ident("flip") {
                out.flip = true;
            } else if meta.path.is_ident("row") {
                out.row = true;
            } else {
                return Err(meta.error("not something to say of an argument"));
            }
            Ok(())
        })?;
    }
    Ok(out)
}

/// The last name of a type's path, and the types in its angle brackets.
fn named(ty: &Type) -> Option<(String, Vec<&Type>)> {
    let Type::Path(path) = ty else {
        return None;
    };
    let last = path.path.segments.last()?;
    let inner = match &last.arguments {
        syn::PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter_map(|a| match a {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Some((last.ident.to_string(), inner))
}

/// Whether a type is a reference, or an `Option` or `Vec` of them.
fn refers(ty: &Type) -> bool {
    match named(ty) {
        Some((name, _)) if name == "Reference" || name == "Targets" => true,
        Some((name, inner)) if name == "Option" || name == "Vec" => {
            inner.first().is_some_and(|t| refers(t))
        }
        _ => false,
    }
}

/// Whether a type gets a field in the dialog by itself.
fn plain(ty: &Type) -> bool {
    matches!(named(ty), Some((name, _)) if ["Measure", "bool", "f64", "usize", "String"].contains(&name.as_str()))
}

/// Whether a type is what a step changes, whatever is said of the field.
fn is_targets(ty: &Type) -> bool {
    matches!(named(ty), Some((name, _)) if name == "Targets")
}

/// `open_at` as a label: `Open at`.
fn label_of(name: &str) -> String {
    let spaced = name.replace('_', " ");
    let mut letters = spaced.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => spaced,
    }
}

/// See the crate's documentation.
#[proc_macro_derive(Arguments, attributes(arg))]
pub fn arguments(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let Data::Struct(data) = &input.data else {
        return syn::Error::new_spanned(name, "arguments are a struct")
            .to_compile_error()
            .into();
    };
    let Fields::Named(fields) = &data.fields else {
        return syn::Error::new_spanned(name, "arguments have named fields")
            .to_compile_error()
            .into();
    };
    let (mut sources, mut sources_mut, mut widgets) = (Vec::new(), Vec::new(), Vec::new());
    let mut checks = Vec::new();
    let (mut edits, mut keeps, mut borrows) = (Vec::new(), Vec::new(), Vec::new());
    for field in &fields.named {
        let said = match said(field) {
            Ok(said) => said,
            Err(e) => return e.to_compile_error().into(),
        };
        let Some(ident) = &field.ident else {
            continue;
        };
        if said.nested {
            sources.push(quote! {
                out.extend(::workpiece_core::Arguments::references(&self.#ident));
            });
            sources_mut.push(quote! {
                out.extend(::workpiece_core::Arguments::references_mut(&mut self.#ident));
            });
            checks.push(quote! {
                ::workpiece_core::Arguments::check(&self.#ident)?;
            });
            edits.push(quote! {
                out.extend(::workpiece_core::Arguments::edits(&self.#ident));
            });
            borrows.push(quote! {
                out.extend(::workpiece_core::Arguments::borrows(&self.#ident));
            });
            keeps.push(quote! {
                ::workpiece_core::Arguments::keep_edits(&mut self.#ident, keep);
            });
            // (Its widgets, if a function makes them.)
            if said.with.is_none() {
                continue;
            }
        }
        let refers = refers(&field.ty);
        let editing = said.edits || is_targets(&field.ty);
        // (What a field refers to that does not count as the arguments
        // are is not worked on.)
        let counts = match said.when.as_deref().map(syn::parse_str::<syn::Expr>) {
            Some(Ok(when)) => quote! { #when },
            _ => quote! { true },
        };
        if said.placed {
            borrows.push(quote! {
                if #counts {
                    ::workpiece_core::arguments::Field::sources(&self.#ident, &mut out);
                }
            });
        }
        if editing {
            edits.push(quote! {
                if #counts {
                    ::workpiece_core::arguments::Field::sources(&self.#ident, &mut out);
                }
            });
            keeps.push(quote! {
                ::workpiece_core::arguments::Field::keep(&mut self.#ident, keep);
            });
        }
        if refers {
            sources.push(quote! {
                ::workpiece_core::arguments::Field::sources(&self.#ident, &mut out);
            });
            sources_mut.push(quote! {
                ::workpiece_core::arguments::Field::sources_mut(&mut self.#ident, &mut out);
            });
        }
        let (row, when) = (said.row, said.when.clone());
        let group = said.group.clone().unwrap_or_default();
        let when = match when.as_deref().map(syn::parse_str::<syn::Expr>) {
            Some(Ok(when)) => quote! { #when },
            Some(Err(e)) => return e.to_compile_error().into(),
            None => quote! { true },
        };
        // A field the arguments' own function makes the widgets of.
        if let Some(with) = &said.with {
            let with = match syn::parse_str::<syn::Path>(with) {
                Ok(with) => with,
                Err(e) => return e.to_compile_error().into(),
            };
            widgets.push(quote! {
                if #when {
                    let made: ::std::vec::Vec<::workpiece_core::Widget<Self>> = #with(self, context);
                    for (k, widget) in made.into_iter().enumerate() {
                        fields.push((#group, #row && k == 0, widget));
                    }
                }
            });
            continue;
        }
        if said.hidden
            || !(refers
                || said.choice
                || said.among.is_some()
                || said.one_of.is_some()
                || plain(&field.ty))
        {
            continue;
        }
        let label = said.label.unwrap_or_else(|| label_of(&ident.to_string()));
        let label = match said.label_by.as_deref().map(syn::parse_str::<syn::Expr>) {
            Some(Ok(by)) => quote! { #by },
            Some(Err(e)) => return e.to_compile_error().into(),
            None => quote! { #label },
        };
        let (call, extra) = match said.among.as_deref().map(syn::parse_str::<syn::Expr>) {
            Some(Ok(among)) => (
                quote! { ::workpiece_core::arguments::among },
                quote! { &#among[..], },
            ),
            Some(Err(e)) => return e.to_compile_error().into(),
            None => (
                quote! { ::workpiece_core::arguments::Field::widget },
                quote! {},
            ),
        };
        let (call, extra) = match said.one_of.as_deref().map(syn::parse_str::<syn::Expr>) {
            Some(Ok(names)) => (
                quote! { ::workpiece_core::arguments::one_of },
                quote! { #names, },
            ),
            Some(Err(e)) => return e.to_compile_error().into(),
            None => (call, extra),
        };
        let required = said.required;
        let of_placed = editing || said.placed;
        if required {
            let failing = match &said.unpicked {
                Some(saying) => quote! { ::workpiece_core::arguments::unpicked(#saying) },
                None => quote! { ::workpiece_core::arguments::missing(#label) },
            };
            checks.push(quote! {
                if #when && self.#ident.is_empty() {
                    return ::core::result::Result::Err(#failing);
                }
            });
        }
        let empty = match said.empty {
            Some(empty) => quote! { ::core::option::Option::Some(#empty) },
            None => quote! { ::core::option::Option::None },
        };
        let options = match said.options.as_deref().and_then(|o| o.split_once('|')) {
            Some((no, yes)) => quote! { ::core::option::Option::Some((#no, #yes)) },
            None => quote! { ::core::option::Option::None },
        };
        let flip = said.flip;
        let icon = match said.icon {
            Some(icon) => quote! { ::core::option::Option::Some(#icon) },
            None => quote! { ::core::option::Option::None },
        };
        let icons = match said.icons.as_deref().and_then(|o| o.split_once('|')) {
            Some((no, yes)) => quote! { ::core::option::Option::Some((#no, #yes)) },
            None => quote! { ::core::option::Option::None },
        };
        widgets.push(quote! {
            if #when {
                let args = ::core::clone::Clone::clone(self);
                let widget = #call(
                    &self.#ident,
                    #extra
                    &::workpiece_core::arguments::FieldOptions {
                        label: #label,
                        required: #required,
                        placed: #of_placed,
                        empty: #empty,
                        options: #options,
                        flip: #flip,
                        icon: #icon,
                        icons: #icons,
                    },
                    context,
                    move |x| {
                        let mut new = ::core::clone::Clone::clone(&args);
                        new.#ident = x;
                        new
                    },
                );
                fields.push((#group, #row, widget));
            }
        });
    }
    let (generics, types, wher) = input.generics.split_for_impl();
    quote! {
        impl #generics ::workpiece_core::Arguments for #name #types #wher {
            fn references(&self) -> ::std::vec::Vec<::workpiece_core::Source> {
                #[allow(unused_mut)]
                let mut out = ::std::vec::Vec::new();
                #(#sources)*
                out
            }

            fn references_mut(&mut self) -> ::std::vec::Vec<&mut ::workpiece_core::Source> {
                #[allow(unused_mut)]
                let mut out = ::std::vec::Vec::new();
                #(#sources_mut)*
                out
            }

            fn fields(
                &self,
                context: &::workpiece_core::EditContext<'_>,
            ) -> ::std::vec::Vec<::workpiece_core::Widget<Self>> {
                let _ = context;
                #[allow(unused_mut)]
                let mut fields = ::std::vec::Vec::new();
                #(#widgets)*
                ::workpiece_core::arguments::grouped(fields)
            }

            fn edits(&self) -> ::std::vec::Vec<::workpiece_core::Source> {
                #[allow(unused_mut)]
                let mut out = ::std::vec::Vec::new();
                #(#edits)*
                out
            }

            fn borrows(&self) -> ::std::vec::Vec<::workpiece_core::Source> {
                #[allow(unused_mut)]
                let mut out = ::std::vec::Vec::new();
                #(#borrows)*
                out
            }

            fn keep_edits(&mut self, keep: &dyn Fn(&::workpiece_core::Source) -> bool) {
                let _ = keep;
                #(#keeps)*
            }

            fn check(&self) -> ::workpiece_core::arguments::Checked {
                #(#checks)*
                ::core::result::Result::Ok(())
            }
        }
    }
    .into()
}
