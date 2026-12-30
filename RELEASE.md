# Release checklist

A checklist for cutting a `litter-dox` release.

## Before releasing

- [ ] Start from a clean `main` branch and pull the latest changes.
- [ ] Run the checks locally:

      cargo +nightly fmt -- --check
      cargo machete --skip-target-dir
      cargo clippy --all-targets --all-features -- -D warnings
      cargo test --all-targets

- [ ] Check `git status` after the tests. Commit any regenerated `litdox/*.md` fragments and remove transient files such as `.litter-dox.lock` and `*.litter-dox.tmp`.
- [ ] Review `README.md` for changed behaviour, environment variables (`LITTER_DOX_PATH`, `LITTER_DOX_ROOT`, `LITTER_DOX_ANCHORS`), and the documented Rust version.
- [ ] Make sure `rust-version` in `Cargo.toml` matches the version documented in `README.md`.
- [ ] Review `[package]` metadata in `Cargo.toml`: version, description, repository, readme, license, keywords, categories, and `include`.
- [ ] Decide whether `litdox/` belongs in the published package. It is currently excluded by `include`; add `litdox/**/*` if consumers should receive the fragments.
- [ ] Check for duplicate dependency versions with `cargo tree --duplicates` (expected output: none).
- [ ] Collect breaking changes and migration notes for the release notes. For a `0.x` crate, a breaking change bumps the minor version.

## Bump the version

- [ ] Update `version` in `Cargo.toml`.
- [ ] Update version references in `README.md` (for example `litter-dox = "0.2.0"`).
- [ ] Run `cargo check` so `Cargo.lock` reflects the new version.
- [ ] Commit the release preparation, for example:

      git commit -am "chore(release): vX.Y.Z"

## Verify the package

- [ ] List the files that will be packaged:

      cargo package --list

- [ ] Confirm the list contains `src/`, `Cargo.toml`, `README.md`, `LICENSE-*`, and anything else that should ship (such as `litdox/`).
- [ ] Verify the package builds without writing to the registry:

      cargo publish --dry-run

## Publish

- [ ] Tag the release:

      git tag -a vX.Y.Z -m "litter-dox vX.Y.Z"

- [ ] Push the commit and the tag:

      git push origin main --follow-tags

- [ ] Publish to crates.io:

      cargo publish

## After publishing

- [ ] Confirm the new version appears on crates.io.
- [ ] Verify that docs.rs builds the release.
- [ ] Check the README rendering on crates.io, including links to fragments.
- [ ] Create a GitHub release for the tag and paste in the release notes.
