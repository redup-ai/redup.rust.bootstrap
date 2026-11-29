//! Макрос `Config` крейта `redup-config`. Структура с именованными полями становится разделом
//! конфигурации, перечисление без данных — значением-скаляром.
//!
//! Имена и описания берутся из кода, без атрибутов: имя поля `drain_timeout` даёт ключ `drainTimeout`,
//! первый абзац doc-комментария поля — его описание в выгрузке. Устаревшее поле помечается стандартным
//! `#[deprecated(note = "…")]`: значение читается, о задании выдаётся предупреждение. Атрибут
//! `#[config(validate)]` на структуре подключает её собственный метод `validate(&self, &mut Report)`.
//! Атрибут `#[config(required)]` на поле делает его обязательным: без значения чтение оканчивается
//! ошибкой с описанием поля, а в выгрузке его комментарий начинается с `[required]`. Тип такого поля
//! записывается как `Option<T>`.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::quote;
use syn::{
    Attribute, Data, DataEnum, DeriveInput, Error, Expr, Field, Fields, GenericArgument, Ident,
    Index, Lit, LitStr, Meta, PathArguments, Result, Type, TypePath, Variant, parse_macro_input,
};

/// Выводит `Node` и `Config` для структуры, `Node` — для перечисления.
#[proc_macro_derive(Config, attributes(config))]
pub fn derive_config(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

fn expand(input: &DeriveInput) -> Result<Tokens> {
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.ident,
            "`Config` is not derived for generic types",
        ));
    }
    match &input.data {
        Data::Struct(data) => section(input, &data.fields),
        Data::Enum(data) => enumeration(&input.ident, data),
        Data::Union(_) => Err(Error::new_spanned(
            &input.ident,
            "`Config` is not derived for unions",
        )),
    }
}

/// Структура: раздел конфигурации.
fn section(input: &DeriveInput, fields: &Fields) -> Result<Tokens> {
    let Fields::Named(named) = fields else {
        return Err(Error::new_spanned(
            &input.ident,
            "`Config` needs a struct with named fields; a flags type is connected with `flags!`",
        ));
    };
    let mut keys: Vec<String> = Vec::new();
    let mut overlays: Vec<Tokens> = Vec::new();
    let mut shapes: Vec<Tokens> = Vec::new();
    let mut fills: Vec<Tokens> = Vec::new();
    let mut required: Vec<Tokens> = Vec::new();
    for field in &named.named {
        let part = field_parts(field, &keys)?;
        keys.push(part.key);
        overlays.push(part.overlay);
        shapes.push(part.shape);
        fills.push(part.fill);
        required.extend(part.required);
    }
    let identity = &input.ident;
    let name = config_name(&input.ident.to_string());
    let key = config_key(&name);
    let doc = first_paragraph(&input.attrs)?;
    // Проверка есть у раздела с обязательными полями или с собственной проверкой: сначала
    // обязательные поля, затем внутренние узлы, затем собственная проверка.
    let validates = validates(&input.attrs)?;
    let check = if required.is_empty() && !validates {
        quote! {}
    } else {
        let own = if validates {
            quote! {
                self.validate(&mut ::redup_config::Report::new(path, problems));
            }
        } else {
            quote! {}
        };
        quote! {
            fn check(&self, path: &::redup_config::Path, problems: &mut ::redup_config::Problems) {
                #(#required)*
                ::redup_config::check_inner(self, path, problems);
                #own
            }
        }
    };
    Ok(quote! {
        impl ::redup_config::Node for #identity {
            fn read(
                raw: &::redup_config::Raw,
                path: &::redup_config::Path,
                problems: &mut ::redup_config::Problems,
            ) -> ::core::result::Result<Self, ::redup_config::Unbuilt> {
                let mut value = <Self as ::core::default::Default>::default();
                <Self as ::redup_config::Node>::overlay(&mut value, raw, path, problems)?;
                ::core::result::Result::Ok(value)
            }

            fn overlay(
                &mut self,
                raw: &::redup_config::Raw,
                path: &::redup_config::Path,
                problems: &mut ::redup_config::Problems,
            ) -> ::core::result::Result<(), ::redup_config::Unbuilt> {
                let Some(entries) = ::redup_config::section_entries(raw, path, problems) else {
                    return ::core::result::Result::Err(::redup_config::Unbuilt);
                };
                const NAMES: &[&str] = &[#(#keys),*];
                for (key, item) in entries {
                    match ::redup_config::field_of(key.text(), NAMES) {
                        #(#overlays)*
                        ::core::option::Option::None => {
                            ::redup_config::unknown_name(problems, key, path, NAMES);
                        }
                        ::core::option::Option::Some(_) => {}
                    }
                }
                ::core::result::Result::Ok(())
            }

            fn shape(&self) -> ::redup_config::Shape<'_> {
                ::redup_config::Shape::Section(vec![#(#shapes),*])
            }

            fn empty() -> ::core::option::Option<Self> {
                ::core::option::Option::Some(<Self as ::core::default::Default>::default())
            }

            fn sample() -> ::core::option::Option<Self> {
                Self::empty()
            }

            fn fill(&mut self) {
                #(#fills)*
            }

            #check
        }

        impl ::redup_config::Config for #identity {
            const NAME: &'static str = #name;
            const KEY: &'static str = #key;
            const DOC: &'static str = #doc;
        }
    })
}

/// Как одно поле участвует в чтении и в обходе.
struct FieldPart {
    key: String,
    overlay: Tokens,
    shape: Tokens,
    fill: Tokens,
    /// Проверка обязательного поля; `None`, если поле необязательное.
    required: Option<Tokens>,
}

fn field_parts(field: &Field, seen: &[String]) -> Result<FieldPart> {
    let ident = field
        .ident
        .clone()
        .ok_or_else(|| Error::new_spanned(&field.ty, "a field of a config needs a name"))?;
    let key = lower_camel(&ident)?;
    if seen.contains(&key) {
        return Err(Error::new(
            ident.span(),
            format!("two fields give the same key `{key}`"),
        ));
    }
    let doc = first_paragraph(&field.attrs)?;
    if doc.is_empty() {
        return Err(Error::new(
            ident.span(),
            "a field of a config needs a doc comment",
        ));
    }
    let note = deprecated_note(&field.attrs)?;
    let index = Index::from(seen.len());
    let (deprecated, obsolete) = match &note {
        Some(note) => (
            quote! { ::redup_config::deprecated_field(problems, key, path, #note); },
            quote! { ::core::option::Option::Some(#note) },
        ),
        None => (quote! {}, quote! { ::core::option::Option::None }),
    };
    let is_required = is_required(field)?;
    let required = is_required.then(|| {
        quote! {
            if ::core::option::Option::is_none(&self.#ident) {
                ::redup_config::required_is_missing(problems, &path.field(#key), #doc);
            }
        }
    });
    Ok(FieldPart {
        overlay: quote! {
            ::core::option::Option::Some(#index) => {
                #deprecated
                let _ = ::redup_config::Node::overlay(&mut self.#ident, item, &path.field(#key), problems);
            }
        },
        shape: quote! {
            ::redup_config::Field {
                name: #key,
                doc: #doc,
                obsolete: #obsolete,
                required: #is_required,
                node: &self.#ident,
            }
        },
        // Образец не наполняет обязательное поле: оно остаётся без значения и помечается в выгрузке.
        fill: if is_required {
            quote! {}
        } else {
            quote! { ::redup_config::Node::fill(&mut self.#ident); }
        },
        required,
        key,
    })
}

/// Отвечает, помечено ли поле атрибутом `#[config(required)]`: без значения чтение оканчивается
/// ошибкой с описанием поля. Такое поле должно иметь тип `Option<T>`.
fn is_required(field: &Field) -> Result<bool> {
    let Some(attr) = field
        .attrs
        .iter()
        .find(|attr| attr.path().is_ident("config"))
    else {
        return Ok(false);
    };
    let mut required = false;
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("required") {
            required = true;
            Ok(())
        } else {
            Err(meta.error("the only option of `config` on a field is `required`"))
        }
    })?;
    if required && !is_option(&field.ty) {
        return Err(Error::new_spanned(
            &field.ty,
            "`required` needs a field of the type `Option<T>`",
        ));
    }
    Ok(required)
}

/// Отвечает, записан ли тип поля как `Option<T>` — с путем или без него.
fn is_option(ty: &Type) -> bool {
    let Type::Path(TypePath {
        qself: None, path, ..
    }) = ty
    else {
        return false;
    };
    let Some(last) = path.segments.last() else {
        return false;
    };
    if last.ident != "Option" {
        return false;
    }
    matches!(
        &last.arguments,
        PathArguments::AngleBracketed(arguments)
            if arguments.args.len() == 1
                && matches!(arguments.args.first(), Some(GenericArgument::Type(_)))
    )
}

/// Перечисление без данных: значение-скаляр. Пишется в lowerCamelCase, читается без учёта регистра
/// и разделителей. Перечень вариантов идёт в подсказку комментария выгрузки.
fn enumeration(identity: &Ident, data: &DataEnum) -> Result<Tokens> {
    let mut arms: Vec<Tokens> = Vec::new();
    let mut written: Vec<Tokens> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for variant in &data.variants {
        let name = variant_name(variant)?;
        let read = name.to_ascii_lowercase();
        if names.iter().any(|other| other.to_ascii_lowercase() == read) {
            return Err(Error::new(
                variant.ident.span(),
                format!("two variants are read the same: `{read}`"),
            ));
        }
        let ident = &variant.ident;
        arms.push(quote! { #read => ::core::option::Option::Some(Self::#ident) });
        written.push(quote! { Self::#ident => #name });
        names.push(name);
    }
    // Образцом перечисления служит первый вариант.
    let first = match data.variants.first() {
        Some(variant) => {
            let ident = &variant.ident;
            quote! { ::core::option::Option::Some(Self::#ident) }
        }
        None => quote! { ::core::option::Option::None },
    };
    Ok(quote! {
        impl ::redup_config::Node for #identity {
            fn read(
                raw: &::redup_config::Raw,
                path: &::redup_config::Path,
                problems: &mut ::redup_config::Problems,
            ) -> ::core::result::Result<Self, ::redup_config::Unbuilt> {
                const VARIANTS: &[&str] = &[#(#names),*];
                ::redup_config::read_enum(raw, path, problems, VARIANTS, |read| match read {
                    #(#arms,)*
                    _ => ::core::option::Option::None,
                })
            }

            fn overlay(
                &mut self,
                raw: &::redup_config::Raw,
                path: &::redup_config::Path,
                problems: &mut ::redup_config::Problems,
            ) -> ::core::result::Result<(), ::redup_config::Unbuilt> {
                *self = <Self as ::redup_config::Node>::read(raw, path, problems)?;
                ::core::result::Result::Ok(())
            }

            fn shape(&self) -> ::redup_config::Shape<'_> {
                let name = match self { #(#written),* };
                ::redup_config::Shape::Scalar(name.to_owned())
            }

            fn variants(&self) -> ::std::vec::Vec<::redup_config::Variant> {
                ::std::vec![#(::redup_config::Variant::Value(#names)),*]
            }

            fn sample() -> ::core::option::Option<Self> {
                #first
            }
        }
    })
}

/// Имя варианта в lowerCamelCase; вариант с данными не подходит.
fn variant_name(variant: &Variant) -> Result<String> {
    match variant.fields {
        Fields::Unit => lower_camel(&variant.ident),
        Fields::Named(_) | Fields::Unnamed(_) => Err(Error::new_spanned(
            &variant.ident,
            "`Config` is derived for enums without data",
        )),
    }
}

/// Имя поля или варианта в lowerCamelCase: `drain_timeout` → `drainTimeout`.
fn lower_camel(ident: &Ident) -> Result<String> {
    let raw = ident.to_string();
    let name = raw.strip_prefix("r#").unwrap_or(&raw);
    if name.is_empty() || name.starts_with('_') || name.ends_with('_') || name.contains("__") {
        return Err(Error::new(
            ident.span(),
            "the name must be words separated by single underscores",
        ));
    }
    let words = name.split('_');
    let mut key = String::new();
    let mut first = true;
    for word in words {
        let mut letters = word.chars();
        if let Some(head) = letters.next() {
            key.push(if first {
                head.to_ascii_lowercase()
            } else {
                head.to_ascii_uppercase()
            });
            first = false;
        }
        key.push_str(letters.as_str());
    }
    Ok(key)
}

/// Имя конфигурации: имя типа без суффикса `Config`.
fn config_name(ident: &str) -> String {
    ident.strip_suffix("Config").unwrap_or(ident).to_owned()
}

/// Ключ секции в общем файле: имя конфигурации с маленькой первой буквой.
fn config_key(name: &str) -> String {
    let mut letters = name.chars();
    let mut key = String::with_capacity(name.len());
    if let Some(first) = letters.next() {
        key.extend(first.to_lowercase());
    }
    key.push_str(letters.as_str());
    key
}

/// Первый абзац doc-комментария: строки до пустой, соединённые пробелом.
fn first_paragraph(attrs: &[Attribute]) -> Result<String> {
    let mut lines: Vec<String> = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("doc")) {
        if let Some(text) = doc_text(attr)? {
            if text.trim().is_empty() {
                break;
            }
            lines.push(text.trim().to_owned());
        }
    }
    Ok(lines.join(" "))
}

/// Текст атрибута `#[doc = "…"]`. Другие формы документации дают `None`.
fn doc_text(attr: &Attribute) -> Result<Option<String>> {
    match &attr.meta {
        Meta::NameValue(meta) => match &meta.value {
            Expr::Lit(expr) => match &expr.lit {
                Lit::Str(text) => Ok(Some(text.value())),
                _ => Err(Error::new_spanned(
                    attr,
                    "a documentation attribute must be a string",
                )),
            },
            _ => Ok(None),
        },
        _ => Ok(None),
    }
}

/// Текст замечания `#[deprecated(note = "…")]`; `None`, если поле не устаревшее. Без замечания
/// текст пуст.
fn deprecated_note(attrs: &[Attribute]) -> Result<Option<LitStr>> {
    let Some(attr) = attrs.iter().find(|attr| attr.path().is_ident("deprecated")) else {
        return Ok(None);
    };
    let mut note: Option<LitStr> = None;
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("note") {
            note = Some(meta.value()?.parse()?);
        }
        Ok(())
    })?;
    Ok(Some(
        note.unwrap_or_else(|| LitStr::new("", Span::call_site())),
    ))
}

/// Отвечает, помечена ли структура атрибутом `#[config(validate)]`.
fn validates(attrs: &[Attribute]) -> Result<bool> {
    let Some(attr) = attrs.iter().find(|attr| attr.path().is_ident("config")) else {
        return Ok(false);
    };
    let mut validate = false;
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("validate") {
            validate = true;
            Ok(())
        } else {
            Err(meta.error("the only option of `config` is `validate`"))
        }
    })?;
    Ok(validate)
}
