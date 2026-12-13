# Verification

Run from the workspace root:

```sh
cargo fmt --all --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
cargo run --offline -p lumen-x -- --data-dir /tmp/lumen-x-smoke --smoke
cargo run --offline -p lumen-x -- --i18n-check
```

## Recorded results

- `cargo fmt --all --check`: pass.
- `cargo clippy --offline --workspace --all-targets -- -D warnings`: pass.
- `cargo test --offline --workspace`: pass (domain, net, preview, core, app,
  platform, UI; 110 tests total).
- `cargo check --offline --target x86_64-pc-windows-gnu -p lumen-x`: pass
  (includes the GPUI Kit launcher window and the Windows GUI-subsystem build).
- `cargo clippy --offline --target x86_64-pc-windows-gnu -p lumen-x --all-targets -- -D warnings`:
  pass.
- `cargo build --offline --workspace --release`: pass.
- `lumen-x --smoke`: `SMOKE OK`.
- `lumen-x --i18n-check`: 8 locales, 1,172 keys each.
- `lumen-x --search '2 + 2'`: typed `calc` hit with value `4`.
- `gitleaks dir crates|apps|vendor|docs|locales|.github`: no leaks found.

## Dependency audit

`serde_json` was upgraded from `1.0.151` to `1.0.157`, clearing the three
`serde_json` advisories previously recorded here. `cargo audit --no-fetch`
now reports only unmaintained/yanked dependency warnings (chrono, instant,
paste, rustls-pemfile, ttf-parser, zbus/zvariant, and a yanked serde patch
release pulled in by the GPUI dependency graph); it reports no vulnerability
advisories.

## Environment constraints

- The sandbox denies TCP socket creation. The three loopback transport tests
  detect `PermissionDenied` and print a skip notice; assertions still run in
  environments where loopback sockets are permitted.
- `quick-xml` and `zip` are provided as narrow local compatibility crates under
  `vendor/` and patched via `[patch.crates-io]`; `anyhow` now uses the real
  crates.io release required by GPUI.
- GPUI Kit `0.12.0` is compiled for macOS/Windows only. Linux CI keeps the
  headless path; cross-target `cargo check` was used to validate the Windows
  adapter locally, while macOS shader generation requires an Apple toolchain.

## Live checks still required

See `docs/ui-parity-matrix.md`. In particular: non-activating panels, IME,
AX/selection, tray, Quick Look/PDF, WebView isolation, code signing, installers,
1M-file performance, and long-run memory.

