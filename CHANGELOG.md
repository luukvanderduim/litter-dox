# Changelog

All notable changes to `litter-dox` are documented in this file.

## 0.2.0

### Breaking changes

- Remove the `litter_anchors!()` macro. See "Automatic anchors" for the replacement.
- `doc` is now resolved relative to the documentation root (the workspace root, or the crate root outside a workspace) instead of the crate root.
  Update paths such as `doc = "../../GUIDED_TOUR.md"` to `doc = "GUIDED_TOUR.md"`.
- Fragment files are always written to `<crate root>/litdox` by default. The fallback to the crate root when `litdox` did not exist has been removed; the directory is created when needed.
- `LITTER_DOX_PATH` is no longer silently ignored when the directory does not exist. Relative values are resolved against the crate root.
- `LITTER_DOX_PATH` and `LITTER_DOX_ROOT` are tracked, so changing them triggers a rebuild.
- Require Rust 1.89 or later (`File::lock`). The `Cargo.toml` key `minimum-rust-version` has been corrected to `rust-version`.

### Added

- `LITTER_DOX_ROOT` overrides the documentation root used for `doc` arguments and the default `README.md`.
- `LITTER_DOX_ANCHORS=auto` lets every `#[litter]` item insert `<a id="name"></a>` in front of a matching link in its return document.
  Updates are serialized with `.litter-dox.lock` and written atomically, and the document is registered as a compile-time dependency so editing it triggers a rebuild.
- `#[litter]` without a `name` argument now recognizes `union`, trait aliases, `extern crate`, and named macros.

### Changed

- `#[litter]` resolves backlinks relative to the actual fragment directory instead of assuming `../`.
- Fragment link matching resolves link targets relative to the document and compares them with the actual fragment path, instead of requiring a `litdox/` prefix. Links from workspace readmes and crate-relative links can now point at the same fragment.
- Only the platform path separator is replaced when turning paths into Markdown links, preserving literal backslashes in file names on Unix.
- Upgrade `syn` to 3.0, `prettyplease` to 0.3, and `regex` to 1.13. Fragment hashes change once because of the `syn` upgrade.
- `Cargo.toml` now configures `pre-release-replacements` so `cargo release` updates the version in `README.md`.

### Documentation

- Document the documentation root, workspace layouts, environment variables, and anchor options.
- Add `RELEASE.md` with a `cargo release` checklist.
