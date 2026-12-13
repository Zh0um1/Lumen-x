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
| `apps/lumen-x` | GPUI Kit window on macOS/Windows, lifecycle, CLI/smoke harness |

`lumen-domain`, `lumen-net`, and `lumen-preview` retain their original tests.
The workspace vendors small offline-compatible subsets of `quick-xml` and
`zip` for the migrated preview crates. `anyhow` now resolves to the real
crates.io release so GPUI's error paths compile unchanged.

## Build and run

```sh
cargo build --workspace
cargo test --workspace
cargo run -p lumen-x
cargo run -p lumen-x -- --data-dir /tmp/lumen-x-data --index . --search Cargo
cargo run -p lumen-x -- --data-dir /tmp/lumen-x-data --smoke
cargo run -p lumen-x -- --i18n-check
```

On macOS and Windows, running `lumen-x` without CLI flags opens the GPUI Kit
launcher window. `--headless` forces the terminal REPL. `--search`, `--smoke`,
and `--i18n-check` remain deterministic CLI paths for CI.

`--data-dir` is also available through `LUMEN_X_DATA_DIR`. The launcher reuses
the legacy `Lumen` data root by default:

- macOS: `~/Library/Application Support/Lumen`
- Windows: `%LOCALAPPDATA%\Lumen` or portable `<exe>/data`

Settings migrate once into `lumen-x-settings.json`; legacy settings and
`Snippets/snippets.json` remain untouched as rollback sources.

## Current status

Implemented:

- GPUI Kit launcher window with a native titlebar, focused search input,
  clickable result rows, keyboard selection, preview pane, open/copy actions,
  onboarding banner, and recoverable error overlay;
- background startup indexing of `search_scope` (or Desktop/Documents/Downloads),
  with the active query rerun when the index is ready;
- macOS `.app` packaging (ad-hoc signed) and Windows GUI-subsystem release builds;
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

Still hardware- or scope-gated:

- live macOS/Windows acceptance of non-activating panels, global hotkey wake,
  IME composition, AX selection, tray, and WebView PDF/Office previews;
- image/PDF/Office rendering inside the preview pane (routing and bounded
  loading exist; the pane currently shows the typed placeholder/metadata);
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

