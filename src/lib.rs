use proc_macro::TokenStream;
use proc_macro2::{Ident, TokenStream as TokenStream2};
use std::{
    borrow::Cow,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};
use syn::{Item, LitStr, Token, parse_macro_input};

type Result<T> = std::result::Result<T, syn::Error>;

/// Directory of the crate currently being compiled.
static CRATE_ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
    std::env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
});

/// Directory used to resolve documentation paths.
/// Prefers `LITTER_DOX_ROOT`, otherwise walks up to the manifest declaring `[workspace]`,
/// falling back to the crate root.
static DOC_ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
    if let Ok(root) = std::env::var("LITTER_DOX_ROOT")
        && !root.is_empty()
    {
        let path = PathBuf::from(root);
        return if path.is_absolute() {
            normalize(&path)
        } else {
            normalize(&CRATE_ROOT.join(path))
        };
    }

    let mut dir = CRATE_ROOT.as_path();
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() && manifest_declares_workspace(&manifest) {
            return normalize(dir);
        }
        match dir.parent() {
            Some(parent) => dir = parent,
            None => return normalize(&CRATE_ROOT),
        }
    }
});

fn manifest_declares_workspace(manifest: &Path) -> bool {
    std::fs::read_to_string(manifest)
        .map(|content| {
            content.lines().any(|line| {
                let line = line.trim();
                line == "[workspace]" || line.starts_with("[workspace.")
            })
        })
        .unwrap_or(false)
}

/// Lexically resolves `.` and `..` components without touching the filesystem.
fn normalize(path: &Path) -> PathBuf {
    let mut parts: Vec<Component<'_>> = Vec::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => parts.push(component),
            },
            other => parts.push(other),
        }
    }

    let mut normalized = PathBuf::new();
    for part in parts {
        normalized.push(part.as_os_str());
    }

    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

/// Computes `to_path` relative to `from_dir`.
fn relative_path(from_dir: &Path, to_path: &Path) -> PathBuf {
    let from = normalize(from_dir);
    let to = normalize(to_path);

    let from_prefix: Vec<_> = from
        .components()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .collect();
    let to_prefix: Vec<_> = to
        .components()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .collect();

    if from_prefix != to_prefix {
        return to;
    }

    let from_components: Vec<_> = from.components().collect();
    let to_components: Vec<_> = to.components().collect();

    let common = from_components
        .iter()
        .zip(&to_components)
        .take_while(|(a, b)| a == b)
        .count();

    let mut relative = PathBuf::new();
    for _ in &from_components[common..] {
        relative.push("..");
    }
    for component in &to_components[common..] {
        relative.push(component.as_os_str());
    }

    if relative.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        relative
    }
}

fn path_to_markdown(path: &Path) -> String {
    path.to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

fn resolve_doc(doc: &str) -> PathBuf {
    let path = Path::new(doc);
    if path.is_absolute() {
        normalize(path)
    } else {
        normalize(&DOC_ROOT.join(path))
    }
}

static README_VARIANTS: &[&str] = &["README.md", "readme.md", "Readme.md", "ReadMe.md"];

/// Default return document, resolved relative to the documentation root.
static README: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    README_VARIANTS
        .iter()
        .map(|name| DOC_ROOT.join(name))
        .find(|path| path.is_file())
});

/// Fragment directory used by the crate currently being compiled.
/// `LITTER_DOX_PATH` is honoured even when the directory does not exist yet;
/// relative paths are resolved against the crate root.
static FRAGMENT_DIR: LazyLock<FragmentDir> = LazyLock::new(|| {
    let configured = std::env::var("LITTER_DOX_PATH")
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);

    let dir_path = match configured {
        Some(path) if path.is_absolute() => normalize(&path),
        Some(path) => normalize(&CRATE_ROOT.join(path)),
        None => normalize(&CRATE_ROOT.join("litdox")),
    };

    FragmentDir { dir_path }
});

/// The directory where code fragment files are stored.
struct FragmentDir {
    /// Path to the directory where code fragment files are stored.
    dir_path: PathBuf,
}

// A type to encapsulate the parsed relevant input.
enum LitterFragment {
    /// Multiple items or a whole module structure.
    Module(Box<syn::File>),

    /// A single named Rust item (struct, fn, enum, etc.)
    Item(Box<syn::Item>),

    /// Raw tokens for blocks or expressions.
    Fragment(Box<TokenStream2>),
}

impl LitterFragment {
    fn to_formatted_string(&self) -> String {
        match self {
            LitterFragment::Module(f) => prettyplease::unparse(f),

            LitterFragment::Item(i) => {
                // We wrap the item in a temporary File so prettyplease can handle it
                let file = syn::File {
                    shebang: None,
                    attrs: vec![],
                    items: vec![(**i).clone()],
                };
                prettyplease::unparse(&file)
            }

            LitterFragment::Fragment(tokens) => {
                // For raw fragments, we use the string representation.
                // Since the TokenStream is "sealed" (braces included), it remains valid.
                tokens.to_string()
            }
        }
    }
}

impl Hash for LitterFragment {
    fn hash<F: Hasher>(&self, state: &mut F) {
        match self {
            LitterFragment::Module(f) => f.hash(state),
            LitterFragment::Item(i) => i.hash(state),
            LitterFragment::Fragment(tokens) => tokens.to_string().hash(state),
        }
    }
}

// The litter attribute can take a name and/or a return document argument.
//
// ```
// #[litter(name = "foo", doc = "CodeOverview.md")]
// struct Foo
//
// #[litter(name: "foo", doc: "CodeOverview.md")]
// struct Bar
// ```
struct ParsedAttributes {
    // The name users refer to in markdown link.
    // Defaults to the item's identifier if it has one.
    fragment_name: Option<String>,

    // Return document name.
    // Defaults to `README.md` if it exists.
    return_doc: Option<String>,
}

impl syn::parse::Parse for ParsedAttributes {
    fn parse(input: syn::parse::ParseStream) -> Result<Self> {
        let mut fragment_name = None;
        let mut return_doc = None;

        while !input.is_empty() {
            let ident = input.parse::<Ident>()?;
            match ident.to_string().as_str() {
                "name" => {
                    if input.peek(Token![:]) {
                        input.parse::<Token![:]>()?;
                    } else {
                        input.parse::<Token![=]>()?;
                    }
                    let lit = input.parse::<LitStr>()?;
                    fragment_name = Some(lit.value());
                }
                "doc" => {
                    if input.peek(Token![:]) {
                        input.parse::<Token![:]>()?;
                    } else {
                        input.parse::<Token![=]>()?;
                    }
                    let lit = input.parse::<LitStr>()?;
                    return_doc = Some(lit.value());
                }

                _ => {
                    return Err(syn::Error::new(
                        ident.span(),
                        format!(
                            "Unexpected argument: {ident}. Supported arguments for `#[litter]` are 'name' and/or 'doc'. Both '=' and ':' are supported for assignment."
                        ),
                    ));
                }
            }

            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }

        Ok(ParsedAttributes {
            fragment_name,
            return_doc,
        })
    }
}

#[proc_macro_attribute]
pub fn litter(attr: TokenStream, item: TokenStream) -> TokenStream {
    // Rustc provides `proc-macro::TokenStream` which becomes available when the library is set to be of proc-macro type.
    // `proc-macro::TokenStream` however is an opaque type, `proc_macro2::TokenStream` is a more ergonomic and malleable rendition.
    let item2 = TokenStream2::from(item.clone());

    // Obtain user supplied args, if any.
    let attr_args = parse_macro_input!(attr as ParsedAttributes);

    // Resolve the return document relative to the documentation root
    // (`DOC_ROOT`, which falls back to the crate root).
    let return_doc_path = match attr_args.return_doc {
        Some(doc) => resolve_doc(&doc),
        None => match &*README {
            Some(readme) => readme.clone(),
            None => {
                return comp_error(
                    &item2,
                    "No 'README.md' found in documentation root. Either create one or specify a return document using #[litter(doc = \"Other.md\")].",
                );
            }
        },
    };

    // Parse to name and input into litter relevant scope.
    let (fragment_name, parsed_input) = match (
        attr_args.fragment_name,
        syn::parse2::<syn::File>(item2.clone()),
        syn::parse2::<syn::Item>(item2.clone()),
    ) {
        // Name provided, and it's a full file / capture of several items.
        (Some(n), Ok(f), _) => (n, LitterFragment::Module(Box::new(f))),

        // Name provided, and it's an item
        (Some(n), _, Ok(i)) => (n, LitterFragment::Item(Box::new(i))),

        // No name, but we may have a named `Item`
        (None, _, Ok(i)) => {
            if let Some(ident) = get_item_ident(&i) {
                (ident.to_string(), LitterFragment::Item(Box::new(i)))
            } else {
                return comp_error(
                    &item2,
                    "A name is required for this type of item (e.g. impl blocks).",
                );
            }
        }

        // Name provided, but parsing as File/Item failed (it's a fragment)
        (Some(n), _, _) => (n, LitterFragment::Fragment(Box::new(item2.clone()))),

        // Error Cases: No name provided for anonymous structures
        (None, Ok(_), _) => {
            return comp_error(&item2, "Module-level (#![litter]) requires a name.");
        }
        _ => {
            return comp_error(
                &item2,
                "Code fragments require a name: #[litter(\"name\")].",
            );
        }
    };

    // The fragment file will contain a short hash to version the fragment.
    let mut hasher = DefaultHasher::new();
    parsed_input.hash(&mut hasher);
    // Mask against 28 LSBs, 4 bits equals a hex digit, thus 7 hex digits
    let hash = hasher.finish() & 0x0FFF_FFFF;

    // Format after hashing to avoid a hash dependency on `prettyplease` dependency
    // so we can update `prettyplease` without falsely invalidating fragment hashes.
    let formatted_fragment = parsed_input.to_formatted_string();
    let fragment_file_name = format!("{}.md", fragment_name);
    let fragment_file_path =
        std::path::PathBuf::from(&FRAGMENT_DIR.dir_path).join(&fragment_file_name);

    let needs_write = if let Ok(existing) = std::fs::read_to_string(&fragment_file_path) {
        !existing.contains(&format!("<!-- litter-hash: {:07x} -->", hash))
    } else {
        true // File doesn't exist
    };

    if needs_write {
        // Create the content with the hash embedded as an HTML comment on the first line
        let md_content = format_fragment_md(
            &formatted_fragment,
            &fragment_name,
            &return_doc_path,
            &FRAGMENT_DIR.dir_path,
            hash,
        );

        let _ = std::fs::create_dir_all(&FRAGMENT_DIR.dir_path);
        let _ = std::fs::write(&fragment_file_path, md_content);
    }

    item
}

// Helper function to extract an identifier from an item type.
fn get_item_ident(item: &syn::Item) -> Option<&syn::Ident> {
    match item {
        Item::Fn(i) => Some(&i.sig.ident),
        Item::Struct(i) => Some(&i.ident),
        Item::Enum(i) => Some(&i.ident),
        Item::Const(i) => Some(&i.ident),
        Item::Static(i) => Some(&i.ident),
        Item::Type(i) => Some(&i.ident),
        Item::Trait(i) => Some(&i.ident),
        Item::Mod(i) => Some(&i.ident),
        _ => None,
    }
}

// Helper to return a proper compiler error with a given message.
fn comp_error(item: &TokenStream2, err: &str) -> TokenStream {
    syn::Error::new_spanned(item, err).to_compile_error().into()
}

/// A helper to standardize formatted Markdown output.
fn format_fragment_md(
    code: &str,
    name: &str,
    return_doc: &Path,
    fragment_dir: &Path,
    hash: u64,
) -> String {
    let version_comment = format!("<!-- litter-hash: {:07x} -->\n", hash);
    let backlink = relative_path(fragment_dir, return_doc);
    let backlink = path_to_markdown(&backlink);

    // We place the link outside the code block to enable code copying,
    // and use the anchor (#name) to jump back to the exact location in the source doc.
    format!(
        "{version_comment}\
        ### Source Fragment: `{name}`\n\n\
        ```rust\n\
        {code}\n\
        ```\n\n\
        [← Back to documentation]({backlink}#{name})"
    )
}

#[proc_macro]
pub fn litter_anchors(item: TokenStream) -> TokenStream {
    // K: absolute path to the return document, V: (fragment file path, anchor) pairs.
    let mut doc_to_fragments: std::collections::HashMap<PathBuf, Vec<(PathBuf, String)>> =
        std::collections::HashMap::new();

    // Regex to extract the return-link and anchor from our own generated fragments.
    // Matches: [← Back to documentation](../README.md#anchor_name)
    let back_link_re = regex::Regex::new(
        r"\[← Back to documentation\]\((?P<target>[^)#\n]+)#(?P<anchor>[^)\n]+)\)",
    )
    .expect("back-link regex known to be valid");

    if let Ok(entries) = std::fs::read_dir(&FRAGMENT_DIR.dir_path) {
        for entry in entries.flatten() {
            let path = entry.path();
            // If the extension is .md
            if path.extension().is_some_and(|e| e == "md")
                && let Ok(content) = std::fs::read_to_string(&path)
                && let Some(caps) = back_link_re.captures(&content)
            {
                let target = &caps["target"];
                let anchor = &caps["anchor"];

                let Some(fragment_dir) = path.parent() else {
                    continue;
                };
                let doc_path = normalize(&fragment_dir.join(target));
                let fragment_path = normalize(&path);
                doc_to_fragments
                    .entry(doc_path)
                    .or_default()
                    .push((fragment_path, anchor.to_string()));
            }
        }
    }

    // Find every Markdown link to a .md document. Whether it points to one of
    // our fragments is decided below by resolving it relative to the document.
    let link_re = regex::Regex::new(
        r"(?P<bang>!?)\[(?P<text>[^\]]+)\]\((?P<target>[^)\n]+?\.md)(?P<rest>[^)\n]*)\)",
    )
    .expect("link regex is a valid regex");

    for (doc_path, fragments) in doc_to_fragments {
        let Ok(md_content) = std::fs::read_to_string(&doc_path) else {
            continue;
        };

        let Some(doc_dir) = doc_path.parent() else {
            continue;
        };

        let fragment_paths: std::collections::HashMap<PathBuf, String> =
            fragments.into_iter().collect();

        let mut added_this_run = std::collections::HashSet::new();

        let maybe_updated_md = link_re.replace_all(&md_content, |caps: &regex::Captures| {
            let full_link = &caps[0];

            // Leave image links alone.
            if !caps["bang"].is_empty() {
                return full_link.to_string();
            }

            let raw_target = &caps["target"];

            // Ignore URLs and site-root-relative links.
            if raw_target.starts_with('/') || raw_target.contains("://") {
                return full_link.to_string();
            }

            let link_path = normalize(&doc_dir.join(raw_target));
            let Some(name) = fragment_paths.get(&link_path) else {
                return full_link.to_string();
            };

            let anchor_html = format!(r#"<a id="{}"></a>"#, name);

            // Insert anchor if it isn't already in the file and wasn't added
            // yet during this macro run.
            if !md_content.contains(&anchor_html) && added_this_run.insert(name.clone()) {
                format!("{}{}", anchor_html, full_link)
            } else {
                full_link.to_string()
            }
        });

        // If maybe_updated_md is an Owned variant, it has indeed been updated.
        if let Cow::Owned(new_content) = maybe_updated_md {
            let _ = std::fs::write(doc_path, new_content);
        }
    }

    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_resolves_dot_and_parent_components() {
        assert_eq!(
            normalize(Path::new("/workspace/crates/../README.md")),
            PathBuf::from("/workspace/README.md")
        );
        assert_eq!(
            normalize(Path::new("crates/aha-core/litdox/../../README.md")),
            PathBuf::from("crates/README.md")
        );
    }

    #[test]
    fn relative_path_computes_backlink_depth() {
        let fragment_dir = Path::new("/workspace/crates/aha-core/litdox");
        let doc = Path::new("/workspace/GUIDED_TOUR.md");

        assert_eq!(
            relative_path(fragment_dir, doc),
            PathBuf::from("../../../GUIDED_TOUR.md")
        );
    }

    #[test]
    fn link_targets_resolve_to_the_same_fragment() {
        let fragment = normalize(Path::new("/workspace/crates/aha-core/litdox/foo.md"));

        assert_eq!(
            normalize(&Path::new("/workspace").join("crates/aha-core/litdox/foo.md")),
            fragment
        );
        assert_eq!(
            normalize(&Path::new("/workspace").join("./crates/aha-core/litdox/foo.md")),
            fragment
        );
        assert_eq!(
            normalize(&Path::new("/workspace/crates/aha-core").join("./litdox/foo.md")),
            fragment
        );
        assert_eq!(
            normalize(&Path::new("/workspace/crates").join("aha-core/litdox/../litdox/foo.md")),
            fragment
        );
    }
}
