# Contributing to Workpiece

Thank you for looking at Workpiece. This page says how to build the project, what a change has to pass, and how to send it. By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).

## Build

You need Rust 1.95 or newer and a C compiler; see [the install page](docs/book/src/install.md) for the system libraries the app loads when it runs.

```bash
cargo build --workspace
cargo run --release -p workpiece-app     # the app; the geometry is slow without the optimizer
```

The `dev` profile already optimizes the dependencies and the geometry a little (see the root `Cargo.toml`), so `cargo test` is usable without `--release`.

## Before you send a change

All three must be clean:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The workspace sets `unsafe_code = "forbid"` (the app crate `deny`s it and allows it only in its OpenGL renderer) and `missing_docs = "warn"`: public items need a doc comment.

If you change `lib/boolean`, the STEP importer (`ops/step`) or the blends (`lib/shape`), also run the boolean benchmark, which is not part of `cargo test`:

```bash
cargo run --release -p workpiece-boolean-bench -- fetch   # once: downloads the data sets
cargo run --release -p workpiece-boolean-bench
```

It fails when a case that passed in `bench/boolean/baseline.tsv` no longer does. See [`bench/boolean/README.md`](bench/boolean/README.md).

## How the tests are organised

- Unit tests sit next to the code in `#[cfg(test)]` modules (many in a `tests.rs` beside the file they test).
- Each `ops/*` crate that has integration tests keeps them in its `tests/` folder; they build parts with the operations and check volumes, faces and names. `ops/testing` has the helpers they share (sketches and boxes to start from, checks of what an operation made).
- The app's logic lives in `cad/cad-ui` (model, view, messages), apart from the window, so most of it is tested without one.
- Benchmarks (`bench/`) are separate programs, not tests.

Add a test with a fix: say what was wrong in a way a test can fail.

## Commits and pull requests

- The history has short commit messages in the imperative mood, a sentence with a capital letter and no prefix ("Add fillets", "Fix nan bug"). Do the same; a line more of explanation after a blank line is welcome when the reason is not obvious.
- One change per pull request, kept small enough to read. Say what it does and how you checked it; the pull request template asks for that.
- Do not commit STEP, IGES or other CAD files, meshes, videos or other large binaries. Test data is built in code or fetched by the benchmark from a pinned address (`bench/boolean/datasets.tsv`). Pictures for the documentation go under `docs/images/` and stay below 400 kB.
- Do not commit generated files: `target/`, `*.wpc.views/`, `*.parts/` and `__pycache__/` are ignored for that reason.
- Parts files (`.wpc`) are not a stable format; a change that breaks old files needs no migration but should say so.

## Licence of contributions

Workpiece is licensed under MIT OR Apache-2.0. Unless you say otherwise, a contribution you submit is licensed the same way, without further terms. Only send code that you wrote or that you may license so, and name the origin of anything you copy.

## Reporting problems

Bugs and ideas go to the issue tracker; use the templates. Security problems go through [`SECURITY.md`](SECURITY.md), not a public issue.

## What CI runs

A push that changes only the site's pages and posts, the book or other texts builds and deploys the site, and nothing else; the application for the browser is taken as it was last built. Anything else runs the lints, the tests, the builds on Windows and macOS, and the site with the application built anew. To try a branch without a pull request: Actions > CI > Run workflow.

## Releasing

A release is made by raising the version and pushing to `main`:

1. In the root `Cargo.toml`, raise `version` under `[workspace.package]` (the Python package takes its version from there), and run `cargo check` once so that `Cargo.lock` follows.
2. In `CHANGELOG.md`, give what is under "Unreleased" the new version's heading.
3. Commit and push to `main`.

The CI run (`.github/workflows/ci.yml`) sees a version with no tag `v<version>`, builds the programs and wheels for Linux, Windows and macOS (`release.yml`) beside the lints and the tests, and once all of that has passed publishes a GitHub release `v<version>` with the archives (which makes the tag), and uploads the wheels and the sdist to PyPI, so that `pip install --upgrade workpiece` gets it. A push that leaves the version as it is releases nothing. The site's download buttons point at the files of the version in `Cargo.toml`.

PyPI needs setting up once (trusted publishing, no token): on pypi.org, project `workpiece` > Publishing > add a GitHub publisher with repository `geop-cad/Workpiece`, workflow `ci.yml` and environment `pypi` (a release that is out but not on PyPI: Actions > CI > Run workflow, with its tag); in the repository's settings, an environment named `pypi`.
