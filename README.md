# locksprout

**One new dev dependency. 64 new lockfile entries. Which ones came with it?**

locksprout compares two npm lockfiles and shows one shortest dependency path to each change. It runs offline, reads no `node_modules` directory and never executes package scripts.

[Download v0.1.0](https://github.com/ChangkeunJ/locksprout/releases/tag/v0.1.0) · [Download the interactive HTML demo](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-demo.html) · [한국어](README.ko.md) · [MIT](LICENSE)

```sh
locksprout --demo --format html > review.html
```

[![locksprout traces esbuild back to Vite, showing 64 added locations, 53 optional additions and 2 install script markers](docs/preview.png)](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-demo.html)

The [example app](examples/) added `vite@7.3.1`. Of the 64 added locations, **53 are marked optional** and **2 have an install script marker**. Some are binaries for other operating systems. The lockfile records possible install locations, so your machine may install fewer packages.

## Install

Extract the archive and run `./locksprout --demo` from the extracted folder. In PowerShell, use `.\locksprout.exe --demo`. Node.js and npm are optional.

| Platform | x86-64 | ARM64 |
| --- | --- | --- |
| Linux | [Static](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-linux-x86_64.tar.gz) | [Static](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-linux-aarch64.tar.gz) |
| macOS 13+ | [Intel](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-macos-x86_64.tar.gz) | [Apple silicon](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-macos-aarch64.tar.gz) |
| Windows 10+ | [ZIP](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/locksprout-v0.1.0-windows-x86_64.zip) | — |

[SHA-256 checksums](https://github.com/ChangkeunJ/locksprout/releases/download/v0.1.0/SHA256SUMS) · The Windows and macOS builds have no publisher certificate. The macOS binaries are cross-compiled and have not been tested on a Mac.

Or install from source with Rust 1.89+ and Cargo.

```sh
cargo install --locked --git https://github.com/ChangkeunJ/locksprout --tag v0.1.0
```

## Review your lockfile

From the root of a Git checkout with local changes to `package-lock.json`, compare the last commit to your working copy.

```sh
git show HEAD:package-lock.json | locksprout - package-lock.json --format html > review.html
```

Open `review.html` locally. Select a package to trace its path. Filter by additions, removals, optional packages or script markers. Search for an ancestor such as `rollup` to find paths through it. Export JSON includes every entry, even when a filter is active.

For saved files, pass the **before** and **after** versions in that order.

```sh
locksprout before.json after.json
locksprout before.json after.json --format json > changes.json
```

To explain every copy of one package in a single lockfile, use `--why`.

```sh
locksprout package-lock.json --why esbuild
locksprout --demo --why @esbuild/linux-x64
```

```text
= @esbuild/linux-x64@0.27.7 [optional] [dev]
  root → vite (dev) → esbuild (dependency) → @esbuild/linux-x64 (optional)
  node_modules/@esbuild/linux-x64
```

## Give a pull request a dependency budget

```sh
locksprout before.json after.json --max-added 20 --fail-on-scripts \
  --format markdown >> "$GITHUB_STEP_SUMMARY"
```

| Rule | Exits with 1 when |
| --- | --- |
| `--max-added N` | More than N locations are added, including optional ones |
| `--fail-on-scripts` | An added or changed location has `hasInstallScript` in the new lockfile |
| `--deny NAME` | An added or changed location matches this installed alias or declared name. Exact and repeatable. |

Exit **0** means success. Exit **1** includes the report and all policy violations. Exit **2** indicates an error, including an unknown name in lookup mode. Rules apply to comparisons only. A script marker does not tell you which commands run, whether they will run on your platform, or whether a package is safe.

## What counts as a change?

- **Locations.** Compare `packages` in npm lockfile versions 2 and 3. Each `node_modules` location counts separately. A hoisted package moving to another location produces an addition and a removal. Direct requirement changes are reported separately, including range edits that keep the same resolved version.
- **Fields.** Track name, version, source, integrity, development and optional flags, script markers, links and dependency declarations. A license or funding change alone is ignored. Raw registry URLs, integrity values and requested ranges are omitted. Review names, versions and paths before sharing a report.
- **Paths.** Resolve each dependency from the nearest nested location outward, then traverse from the root in breadth-first order. Each location gets one shortest explanation. A shared package can have other parents. Added and changed entries use the new graph. Removed entries use the previous one.
- **Workspaces.** Local links are followed only when their targets are present in the same lockfile. Top-level local links are additional starting points. Unreachable entries stay visible with an empty chain. The graph follows recorded dependencies, peers, optional dependencies and project development dependencies. It does not solve version ranges or simulate platform selection.
- **Formats.** Version 1 JSON includes `summary`, `direct`, `entries` and `violations`. Each entry includes its location, before/after metadata, changed fields and a chain of named hops. Markdown shows up to 50 direct changes and 100 entries. Text, JSON and HTML retain the full list.

Each input is limited to 64 MiB and 100,000 package records plus the root. Additional limits apply to deeply nested paths, graph edges and expanded explanations. Use `--why NAME` to narrow a large report.

## Development

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- --demo --why esbuild
```

The [before](examples/before.json) and [after](examples/after.json) fixtures were produced with npm using `--package-lock-only --ignore-scripts`. The checked-in data fixes the example counts as registry versions change.

[MIT License](LICENSE) © 2026 ChangkeunJ
