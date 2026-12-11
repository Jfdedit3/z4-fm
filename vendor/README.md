# Vendored crates

Cargo uses the crates in this folder through `[patch.crates-io]`. Each one is a crates.io
release with the small fixes the app needs. `Cargo.toml` says what each patch changes and
why.

Do not edit a vendored file without adding its reason to `Cargo.toml`.

## Updating a fork

1. Get the new upstream source of the crate (crates.io or `cargo vendor`).
2. Copy it over the folder here, then re-apply the patch from the notes in `Cargo.toml`
   and in the changed files.
3. Update the version in `Cargo.toml` and in the `[patch.crates-io]` table.
4. Push, and let the **Tests** workflow build and check it on Windows and Ubuntu. Do not
   build on the agent's machine.
