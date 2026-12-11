# Notes for coding agents

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you change anything or open a pull request. In short:

- At most two open pull requests per person at a time. Wait until one is merged or closed before you open another.
- Text people see is American English ("color", "center"), through `tr!` and `locales/en-US/`.
- One pull request, one change. Fill in the [pull request template](.github/pull_request_template.md).
- Before you open it, the GitHub Actions **Tests** workflow must pass: tests and Clippy on Windows and Ubuntu, the Android compile and the lyrics Worker. Say what the workflow checked, and say what you could not try in the app.

## Builds

Never build on the machine where the agent runs. Do not run `cargo build`, `cargo check`,
`cargo test` or `cargo clippy` there. Push the change and let the GitHub Actions **Tests**
workflow build and check it, then report that result. The repository pins its Rust release
in `rust-toolchain.toml`.
