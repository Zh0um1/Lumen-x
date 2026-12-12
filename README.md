# Lumen-x

Lumen-x is the GPUI/GPUI Kit rebuild of [Lumen](../Lumen). The repository is a
self-contained Rust workspace; the launcher owns one in-process search session
and never pays a JSON/FFI/IPC round trip per keystroke.

## Workspace

| Crate | Responsibility |
| --- | --- |
| `lumen-core` | Typed `SearchSession`, `Hit`, cancellation, bounded filesystem scan, and read-only SQLite index compatibility checks |
| `lumen-domain` | Migrated launcher domain engines (calc, snippets, frecency, bookmarks, window layout, update envelopes) |
| `lumen-net` | Migrated loopback HTTP/SSE transport |
| `lumen-preview` | Migrated Markdown, sanitizer, CSV/TSV, DOCX, and XLSX preview core |
| `lumen-app` | UI-independent `AppState`, generation-safe `SearchController`, command registry, settings, migration, i18n, index lease |
| `lumen-platform` | Platform traits and macOS/Windows-native adapters (Carbon/Win32 hotkeys, clipboard, file dialogs, keychain/secret-tool) |
| `lumen-ui` | GPUI-ready view model, design tokens, focus/overlay rules, typed UI events, headless renderer |
| `apps/lumen-x` | Lifecycle, dependency assembly, REPL/smoke harness |

`lumen-domain`, `lumen-net`, and `lumen-preview` retain their original tests.
The workspace vendors a small offline-compatible subset of `anyhow`,
`quick-xml`, and `zip` because the execution environment has no registry
network access. These shims cover exactly the API surface required by the
migrated crates; they are patched through `[patch.crates-io]`.

## Build and run

```sh
cargo build --workspace
cargo test --workspace
cargo run -p lumen-x -- --data-dir /tmp/lumen-x-data --index . --search Cargo
cargo run -p lumen-x -- --data-dir /tmp/lumen-x-data --smoke
cargo run -p lumen-x -- --i18n-check
```

`--data-dir` is also available through `LUMEN_X_DATA_DIR`. The launcher reuses
the legacy `Lumen` data root by default:

- macOS: `~/Library/Application Support/Lumen`
- Windows: `%LOCALAPPDATA%\Lumen` or portable `<exe>/data`

Settings migrate once into `lumen-x-settings.json`; legacy settings and
`Snippets/snippets.json` remain untouched as rollback sources.

## Current status

Implemented and verified headlessly:

- typed search cancellation/generation state machine with `expected_id` race tests,
  plus deterministic calculator and snippet instant results;
- legacy settings/snippet migration, corrupt-file protection, and eight-locale key parity;
- cross-process `index.lock` writer lease with stale-owner takeover;
- SQLite header compatibility/version detection and one-time index backup;
- bounded directory scanning (files, folders, `.app`/`.exe`/`.lnk`/`.msi` applications) and bounded native preview loading for
  Markdown/code/text/CSV/TSV/XLSX/image/PDF/Office/HTML, with load-time CSP
  injection for HTML;
- command registry with context-sensitive availability and shortcut conflict detection;
- overlay focus stack, preview isolation rules, cloud-placeholder protection, and design tokens;
- Carbon/Win32 hotkey adapters, loopback HTTP, clipboard/file-dialog/secret adapters;
- a runnable smoke path: scan → typed search → selection → preview → overlay → command dispatch.

Still dependency- or hardware-gated:

- the GPUI 0.12 element adapter. `gpui`/`gpui-kit` are not present in the
  offline registry, so `lumen-ui` exposes the stable view model and renderer
  boundary that the adapter consumes;
- live macOS/Windows verification of non-activating panels, IME, AX selection,
  tray, WebView previews, code signing, and installers;
- full SQLite query/index-write port. Startup compatibility, backup, and writer
  serialization are implemented; search currently runs over the in-process
  index and bounded scanner.

See `docs/ui-parity-matrix.md` for the itemized parity ledger and
`docs/verification.md` for command evidence.

## Verification

```sh
cargo fmt --all --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
cargo run --offline -p lumen-x -- --data-dir /tmp/lumen-x-smoke --smoke
```

`docs/verification.md` records the audit status. The offline lock still pins
`serde_json 1.0.151`; untrusted settings JSON is depth-bounded before
deserialization, and the dependency should be upgraded to `1.0.157+` once the
registry is reachable.

