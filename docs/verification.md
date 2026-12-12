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
- `cargo build --offline --workspace --release`: pass.
- `lumen-x --smoke`: `SMOKE OK`.
- `lumen-x --i18n-check`: 8 locales, 1,172 keys each.
- `lumen-x --search '2 + 2'`: typed `calc` hit with value `4`.
- `gitleaks dir crates|apps|vendor|docs|locales|.github`: no leaks found.

## Dependency audit

`cargo audit --no-fetch` loads 1,641 advisories from the local RustSec mirror
and reports three `serde_json 1.0.151` advisories:

- `RUSTSEC-2026-0650` (stack overflow while parsing deeply nested untrusted
  `Value` inputs), patched in `>=1.0.157`;
- `RUSTSEC-2026-0649` (`RawValue` map validation), patched in `>=1.0.157`;
- `RUSTSEC-2026-0659` (non-UTF-8 bool map-key error text), patched in
  `>=1.0.156`.

The registry cache only contains `1.0.151` and the sandbox cannot reach
crates.io, so the lock cannot be upgraded here. Mitigation: every untrusted
JSON ingest path rejects nesting beyond `MAX_JSON_NESTING` (128) before
recursive deserialization: settings/snippets/lock files in `lumen-app`, calc /
bookmarks / frecency / snippets / update envelopes in `lumen-domain`, and
provider SSE frames in `lumen-net`. The embedded locale catalogues are trusted.
The code does not use `RawValue`, and the remaining advisory is an
error-message path. Upgrade `serde_json` to `1.0.157+` when registry access is
available and rerun `cargo audit --no-fetch`.

## Environment constraints

- The sandbox denies TCP socket creation. The three loopback transport tests
  detect `PermissionDenied` and print a skip notice; assertions still run in
  environments where loopback sockets are permitted.
- No registry network access. `anyhow`, `quick-xml`, and `zip` are provided as
  narrow local compatibility crates under `vendor/` and patched via
  `[patch.crates-io]`.
- GPUI/GPUI Kit are not present in the offline registry. The GPUI element
  adapter, screenshots, and live desktop checks are therefore pending; the
  view model, focus rules, actions, design tokens, and headless renderer are
  verified.

## Live checks still required

See `docs/ui-parity-matrix.md`. In particular: non-activating panels, IME,
AX/selection, tray, Quick Look/PDF, WebView isolation, code signing, installers,
1M-file performance, and long-run memory.

