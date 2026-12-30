# Release checklist

A checklist for cutting a `litter-dox` release with `cargo-release`.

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
- [ ] Review `[package]` metadata in `Cargo.toml`: description, repository, readme, license, keywords, categories, and `include`.
- [ ] Check for duplicate dependency versions with `cargo tree --duplicates` (expected output: none).
- [ ] Collect breaking changes and migration notes for the release notes. For a `0.x` crate, a breaking change bumps the minor version.
- [ ] Confirm that `[package.metadata.release].pre-release-replacements` updates version references in `README.md`; otherwise update them manually.

note: `litdox/` is intentionally excluded from the published package: crates.io renders README links against GitHub, so the fragments only need to be committed. Add `litdox/**/*` to `include` if the `.crate` archive must be self-contained.

## Dry run

- [ ] Preview the release without changing anything:

      cargo release minor

  Without `--execute`, `cargo-release` only prints the planned version bump, replacements, commit, tag, push, and publish.

- [ ] Check the preview for the expected version (`0.1.0` → `0.2.0`).

## Release

- [ ] Perform the release:

      cargo release minor --execute

  This bumps the version in `Cargo.toml`, updates `Cargo.lock`, applies `pre-release-replacements`, creates the release commit and tag (`v0.2.0`), pushes, and runs `cargo publish`.

## After releasing

- [ ] Confirm the new version appears on crates.io.
- [ ] Verify that docs.rs builds the release.
- [ ] Check the README rendering on crates.io, including links to fragments.
- [ ] Create a GitHub release for the tag and paste in the release notes.
