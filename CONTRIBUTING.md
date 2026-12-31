# Contributing

AuthorAssist is alpha software with one maintainer, who reviews and merges every change.

## Issues

Bug reports and ideas are welcome as GitHub issues. Include the version or commit, your operating system, and the steps. **Do not paste your manuscript, API keys, or access tokens.** Make up a short example that shows the same problem.

Report a vulnerability privately; see [`SECURITY.md`](SECURITY.md).

## Pull requests

Open an issue first and wait for a reply before you write code. Pull requests may be limited to collaborators while the project is in alpha.

- [`docs/v1-design.md`](docs/v1-design.md) is the design. A change that contradicts it needs a decision there first.
- Keep one topic per pull request, with tests.
- Follow [`docs/dependencies.md`](docs/dependencies.md) before you add or change a dependency.
- Use invented names and prose in tests and fixtures.
- By contributing, you agree that your work is licensed under the [MIT License](LICENSE).

## Setup and checks

The [README](README.md#build-from-source) lists what you need. Before you open a pull request:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace
npm test
npm run check:types -w authorassist-desktop
npm run check:lint -w authorassist-desktop
npm run check:guards -w authorassist-desktop
```

A full build needs a lot of memory and disk. On a desktop machine, run one cargo command at a time with `CARGO_BUILD_JOBS=2`.

Coding agents must also follow [`AGENTS.md`](AGENTS.md).
