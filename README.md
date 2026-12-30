<div align="center">
  <h1>litter-dox</h1>
  <p>Clean literate programming for Rust programmers, without the odour.</p>
</div>

Create simple and convenient relations between documentation and code.  

`litter-dox` keeps your documentation and code in sync by generating formatted Markdown fragments from your source code. It automates the "roundtrip" between your `README.md` and your implementation, ensuring links never break and code snippets are always up-to-date.


---  
## Index 

- [Demo](#demo)
- [Usage](#usage)
  - [Code Fragments](#code-fragments)
    - [`litter` arguments](#litter-arguments)
      - [Name](#name)
      - [Doc](#doc)
    - [Anchors](#anchors)
    - [Environment variables](#environment-variables)
- [Acknowledgement](#acknowledgement)
- [LLM use](#llm-use)
- [License](#license)
- [Contribution](#contribution)

---  


## Demo

In `/tests/demo.rs` <a id="fibonacci"></a>[a fibonacci function](litdox/fibonacci.md) is defined to compute the n-th number of the series.

The link to the snippet will show the most current code, regardless of whether the code has changed.
This is achieved by versioning the fragment with its hash on disk. The on-disk fragment gets updated only if the hash of the AST-fragment differs.

## Usage

First add `litter-dox` to dependencies in `Cargo.toml`.

```toml
[dependencies]
litter-dox = "0.1.0"
```

note: `litter-dox` requires Rust 1.89 or later.

`litter-dox` provides two macros to help refer to code fragments and back to documentation:
1. `#[litter]`
2. `litter_anchors!`

### Code fragments

Decorating an item with `#[litter]` will create a formatted markdown file of the fragment in your project.

```Rust
use litter_dox::litter;

#[litter]
fn fibonacci_n(n: u32) -> u32 {
...
}
```

In project docs, `README.md` by default, one can now refer to that fragment by name:

```md
[implementation of fibonacci_n](./litdox/fibonacci_n.md)
```

note: `litter-dox` supports "README.md", "readme.md", "Readme.md" or "ReadMe.md" as return document,
looked up in the documentation root. Users can specify their own using the `doc` argument.

#### `litter` arguments

`#[litter]` accepts two arguments  `name` and `doc`.  
note: litter supports both ':' and '=' to assign a value to `name` or `doc`.

##### Name

The name argument may be used to name the fragment.  

Without a `name` argument, litter will take the item's identifier as fragment name.
Obviously this will not work for fragments without identifiers.

```Rust
#[litter]
struct 2D_Point {
    x: i32,
    y: i32,
}
```

```Rust
#[litter(name = "print_value")]
{
    println!("{}, 6.8_f32);
}
```
##### Doc

Markdown does not support inlining markdown files. This is why markdown fragment files include a 'return to documentation' link to make the roundtrip convenient.
The `doc` argument allows users to specify which document to return to.

`doc` is resolved relative to the documentation root: the workspace root when the crate is part of a workspace, otherwise the crate root. The default `README.md` is looked up there too. Set `LITTER_DOX_ROOT` to override the documentation root.

```Rust
#[litter(doc: "Code.md")]
struct Bar;
```

The backlink in the generated fragment is computed relative to the fragment directory, so `doc: "GUIDED_TOUR.md"` works from a crate at any depth in a workspace.

#### Anchors

Anchors make the 'return to documentation' link land on the right spot. Users can add them in three ways:

1. Add an anchor manually:
   `<a id="fibonacci"></a>`
2. Add `litter_dox::litter_anchors!()` in a source file:

   ```rust
   litter_dox::litter_anchors!();
   ```

   This function-like proc-macro resolves relative links in the document and adds the appropriate anchor in front of any link that points to an existing fragment - provided the anchor does not already exist in the document.
   Because link targets are resolved relative to the document, links such as `litdox/foo.md`, `./litdox/foo.md` or `crates/core/litdox/foo.md` are recognized regardless of where the document lives.
   This flexibility allows users to move the generated anchor around to wherever they deem it fitting.
3. Set `LITTER_DOX_ANCHORS=auto` and let every `#[litter]` item insert its own anchor into its return document. See [Environment variables](#environment-variables).

note: updating a document creates a `.litter-dox.lock` file next to it. Add it to your version control ignore file.

#### Environment variables

By default, fragments are stored in `litdox` in the crate root (`CARGO_MANIFEST_DIR`).
Set `LITTER_DOX_PATH` to use another directory. Relative paths are resolved against the crate root; the directory is created when the first fragment is written.

`LITTER_DOX_ROOT` overrides the documentation root used to resolve `doc` arguments and the default `README.md`. Relative paths are resolved against the crate root.

`LITTER_DOX_ANCHORS` controls whether `#[litter]` adds anchors to the return document:

- `off` (default): `#[litter]` only writes fragments; add anchors manually or via `litter_anchors!()`.
- `auto`: every `#[litter]` adds `<a id="name"></a>` in front of its link when the anchor is missing, so `litter_anchors!()` is not needed.

Updating a return document is locked with `.litter-dox.lock` (next to the document) and written atomically, so parallel crate builds can update a shared document safely.
In `auto` mode the document is also registered as a compile-time dependency, so editing it triggers a rebuild that restores missing anchors.
In a read-only checkout the update is skipped silently. Unknown `LITTER_DOX_ANCHORS` values are rejected at compile time.

Changes to these environment variables are tracked, so Cargo rebuilds crates using `#[litter]` when a value changes.

Consider a workspace:

```text
my-project/
├── Cargo.toml          # [workspace]
├── README.md           # documentation root
└── crates/
    └── core/
        ├── Cargo.toml
        ├── src/lib.rs
        └── litdox/     # default fragment directory for `core`
```

In this layout, `#[litter(doc = "GUIDED_TOUR.md")]` in `crates/core` resolves to `<workspace>/GUIDED_TOUR.md`, and the generated backlink becomes `../../../GUIDED_TOUR.md#fragment-name`.
The documentation root is found by walking up from the crate to the nearest `Cargo.toml` declaring `[workspace]`; outside a workspace it is the crate root.
Set `LITTER_DOX_ROOT` when that automatic detection does not match your layout, for example for an excluded crate below a workspace root, or when documentation lives in a separate directory.

The variables can be set in your shell, or per project in `.cargo/config.toml`:

```toml
[env]
# Cargo passes the absolute path to rustc and proc-macros.
LITTER_DOX_ROOT = { value = "docs", relative = true }
# Let every #[litter] item add its own anchor.
LITTER_DOX_ANCHORS = "auto"
```

note: in a workspace, Cargo does not read `.cargo/config.toml` files inside member crates when invoked from the workspace root. Put the config at the workspace root or set the variable in your shell.

## Acknowledgement

[Johan Hidding](<https://www.github.com/jhidding>)'s continuous advocacy for literate programming elicited question if literate programming was feasible using proc macros in Rust.

If you wish to engage with literate programming for anything remotely serious, you are encouraged to look into his [entangled](<https://entangled.github.io/>) project before considering this crate.

## LLM use

Gemini Flash 3 was useful as teacher, sparring partner and knowledge base.

## License

Licensed under either of

    Apache License, Version 2.0 (LICENSE-APACHE or http://www.apache.org/licenses/LICENSE-2.0)

    MIT license (LICENSE-MIT or http://opensource.org/licenses/MIT)

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
