use proc_macro::TokenStream;
use proc_macro2::{Ident, TokenStream as TokenStream2};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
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
/// `LITTER_DOX_PATH` is honored even when the directory does not exist yet;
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

/// Name of the lock file created next to a return document when anchors are updated.
const LOCK_FILE_NAME: &str = ".litter-dox.lock";

/// Controls whether `#[litter]` inserts anchors into the return document.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AnchorsMode {
    Off,
    Auto,
}

impl AnchorsMode {
    fn from_env() -> std::result::Result<Self, String> {
        match std::env::var("LITTER_DOX_ANCHORS") {
            Ok(value) => match value.trim() {
                "" | "off" => Ok(Self::Off),
                "auto" => Ok(Self::Auto),
                other => Err(format!(
                    "Unsupported LITTER_DOX_ANCHORS value: '{other}'. Supported values are 'off' and 'auto'."
                )),
            },
            Err(std::env::VarError::NotPresent) => Ok(Self::Off),
            Err(std::env::VarError::NotUnicode(_)) => {
                Err("LITTER_DOX_ANCHORS must be valid Unicode; use 'off' or 'auto'.".to_string())
            }
        }
    }
}

static ANCHORS_MODE: LazyLock<std::result::Result<AnchorsMode, String>> =
    LazyLock::new(AnchorsMode::from_env);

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

    let anchors_mode = match &*ANCHORS_MODE {
        Ok(mode) => *mode,
        Err(err) => return comp_error(&item2, err),
    };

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

    // Expression fragments only return an expression; an appended `const` item
    // would break such attribute usages. They still get their anchor inserted.
    let item_like = !matches!(parsed_input, LitterFragment::Fragment(_));

    let mut output = item2.clone();

    if item_like {
        output.extend(env_dependency_tokens());
    }

    if anchors_mode == AnchorsMode::Auto && return_doc_path.is_file() {
        insert_anchor_for_fragment(&return_doc_path, &fragment_file_path, &fragment_name);

        if item_like {
            output.extend(doc_dependency_tokens(&return_doc_path));
        }
    }

    output.into()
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

/// Writes `content` to a temporary file next to `path`, then renames it into place.
fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_string());
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(
        ".{file_name}.{}.{seq}.litter-dox.tmp",
        std::process::id()
    ));

    std::fs::write(&tmp_path, content)?;

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// Locks `doc_path`, passes its content to `update` and atomically writes the result.
///
/// Errors are ignored: anchor updates must not break builds in read-only checkouts.
fn update_document(doc_path: &Path, update: impl FnOnce(&str, &Path) -> Option<String>) {
    let Some(doc_dir) = doc_path.parent() else {
        return;
    };

    let lock_path = doc_dir.join(LOCK_FILE_NAME);
    let Ok(lock_file) = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&lock_path)
    else {
        return;
    };

    // Hold the lock until the end of this function; the OS releases it on drop.
    if lock_file.lock().is_err() {
        return;
    }

    let Ok(md_content) = std::fs::read_to_string(doc_path) else {
        return;
    };

    if let Some(new_content) = update(&md_content, doc_dir) {
        let _ = write_atomic(doc_path, &new_content);
    }
}

/// Inserts an anchor for a single fragment into `doc_path`.
fn insert_anchor_for_fragment(doc_path: &Path, fragment_path: &Path, anchor: &str) {
    let fragment_path = normalize(fragment_path);

    update_document(doc_path, |md_content, doc_dir| {
        let fragment_paths = HashMap::from([(fragment_path.clone(), anchor.to_string())]);
        insert_anchors(md_content, doc_dir, &fragment_paths)
    });
}

/// Emits invisible compile-time dependencies on the configuration environment variables
/// so Cargo rebuilds the crate when they change.
fn env_dependency_tokens() -> TokenStream2 {
    r#"const _: (Option<&str>, Option<&str>, Option<&str>) = (
    option_env!("LITTER_DOX_PATH"),
    option_env!("LITTER_DOX_ROOT"),
    option_env!("LITTER_DOX_ANCHORS"),
);"#
    .parse()
    .expect("env dependency snippet is valid Rust")
}

/// Emits an invisible compile-time dependency on the return document so Cargo
/// rebuilds the crate when the document changes.
fn doc_dependency_tokens(doc_path: &Path) -> TokenStream2 {
    let path_literal = proc_macro2::Literal::string(&doc_path.to_string_lossy());
    format!("const _: usize = include_str!({path_literal}).len();")
        .parse()
        .expect("doc dependency snippet is valid Rust")
}

/// Inserts anchors before Markdown links that resolve to one of `fragment_paths`.
fn insert_anchors(
    md_content: &str,
    doc_dir: &Path,
    fragment_paths: &HashMap<PathBuf, String>,
) -> Option<String> {
    static LINK_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?P<bang>!?)\[(?P<text>[^\]]+)\]\((?P<target>[^)\n]+?\.md)(?P<rest>[^)\n]*)\)",
        )
        .expect("link regex is a valid regex")
    });

    let mut added_this_run = HashSet::new();

    let maybe_updated_md = LINK_RE.replace_all(md_content, |caps: &regex::Captures| {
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
        // yet during this run.
        if !md_content.contains(&anchor_html) && added_this_run.insert(name.clone()) {
            format!("{}{}", anchor_html, full_link)
        } else {
            full_link.to_string()
        }
    });

    match maybe_updated_md {
        Cow::Owned(new_content) if new_content != md_content => Some(new_content),
        _ => None,
    }
}

#[proc_macro]
pub fn litter_anchors(item: TokenStream) -> TokenStream {
    // K: absolute path to the return document, V: (fragment file path, anchor) pairs.
    let mut doc_to_fragments: HashMap<PathBuf, Vec<(PathBuf, String)>> = HashMap::new();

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

    for (doc_path, fragments) in doc_to_fragments {
        let fragment_paths: HashMap<PathBuf, String> = fragments.into_iter().collect();

        update_document(&doc_path, |md_content, doc_dir| {
            insert_anchors(md_content, doc_dir, &fragment_paths)
        });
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

    #[test]
    fn insert_anchors_adds_anchor_for_matching_fragment() {
        let doc_dir = Path::new("/workspace");
        let fragment_path = normalize(Path::new("/workspace/crates/core/litdox/foo.md"));
        let fragment_paths = HashMap::from([(fragment_path, "foo".to_string())]);
        let doc = "[implementation](crates/core/litdox/foo.md)\n";

        let updated = insert_anchors(doc, doc_dir, &fragment_paths).expect("anchor inserted");
        assert_eq!(
            updated,
            "<a id=\"foo\"></a>[implementation](crates/core/litdox/foo.md)\n"
        );
    }

    #[test]
    fn insert_anchors_skips_existing_anchor() {
        let doc_dir = Path::new("/workspace");
        let fragment_path = normalize(Path::new("/workspace/crates/core/litdox/foo.md"));
        let fragment_paths = HashMap::from([(fragment_path, "foo".to_string())]);
        let doc = "<a id=\"foo\"></a>[implementation](crates/core/litdox/foo.md)\n";

        assert!(insert_anchors(doc, doc_dir, &fragment_paths).is_none());
    }

    #[test]
    fn insert_anchors_ignores_unrelated_documents() {
        let doc_dir = Path::new("/workspace");
        let fragment_path = normalize(Path::new("/workspace/crates/core/litdox/foo.md"));
        let fragment_paths = HashMap::from([(fragment_path, "foo".to_string())]);
        let doc = "[guide](docs/guide.md)\n";

        assert!(insert_anchors(doc, doc_dir, &fragment_paths).is_none());
    }

    #[test]
    fn update_document_writes_changed_content() {
        let dir = std::env::temp_dir().join(format!(
            "litter-dox-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time is after unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir created");
        let doc = dir.join("README.md");
        std::fs::write(&doc, "before\n").expect("doc written");

        update_document(&doc, |content, _| Some(format!("{content}after\n")));

        assert_eq!(
            std::fs::read_to_string(&doc).expect("doc readable"),
            "before\nafter\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
