# Lumen-x Architecture

```text
lumen-core      typed search/index contracts, cancellation, scan, SQLite header checks
lumen-domain    pure domain engines (migrated)
lumen-net       loopback HTTP/SSE (migrated)
lumen-preview   Markdown/HTML/CSV/DOCX/XLSX (migrated)
      │
lumen-app       AppState · SearchController · CommandRegistry · Settings · i18n · lock
      │
lumen-platform  Hotkey · Tray · Clipboard · Selection · FileDialog · QuickSwitch
                · WindowManagement · Http · SecretStore · Updater
      │
lumen-ui        design tokens · view model · focus/overlay rules · typed events
      │
apps/lumen-x    lifecycle assembly + headless REPL/smoke
```

## Search generations

`SearchController::begin` increments `generation`, assigns a new `expected_id`,
cancels the previous token, and returns a `SearchTicket`. A worker result is
committed only when both fields match the current controller state. A timeout
clears `expected_id`, so a late result is stale even if the generation has not
changed. Cancelled workers return the panel to `Idle` without committing hits.

`lumen_app::instant_hits` deterministically fuses calculator and snippet hits
ahead of backend file hits. Instant IDs set a dedicated high-bit namespace and
are derived from stable keys, so they do not depend on process state.

## Overlays

`OverlayStack` separates transient permission/file-dialog/update/error surfaces
from `PanelMode`. Only the top overlay receives input. `Escape` resolves to
`CloseOverlay` while an overlay exists and `HideLauncher` otherwise.

## Preview isolation

Markdown, code, tables, images, and text are native view-model content.
`PreviewContent::from_title` reads local files with byte caps (2 MiB Markdown,
4 MiB text/HTML, 16 MiB OOXML) and parses CSV/TSV/XLSX into bounded tables.
HTML runs through the strict offline sanitizer and receives a
`default-src 'none'` CSP at load time; PDF, Office, and HTML remain marked
`isolated_webview` and must be hosted in a separate preview window so they
never cover GPUI overlays. Cloud placeholders short-circuit extension dispatch
and can only be materialized by an explicit user action.

## Data migration

- Existing index root is reused in place.
- A read-only SQLite header check validates magic, page size, text encoding,
  `application_id` (`LUMN`), and `user_version` (current 5, legacy 1–4).
- Unsupported databases are rejected before any backup or write.
- The first supported startup creates one `index.sqlite.lumen-x-backup-v1`.
- `index.lock` serializes writers; a stale dead-PID lease is taken over.
- Settings migrate once to `lumen-x-settings.json`; legacy files are never
  deleted. Corrupt new settings are reported and never overwritten.

## Platform boundary

Business and view-model code never branches on the target OS. Native code is
contained in `lumen-platform`:

- Carbon `RegisterEventHotKey` on macOS, Win32 `RegisterHotKey` on Windows;
- clipboard/file-dialog/keychain helpers through stable command or FFI adapters;
- a loopback-only HTTP client for local model providers;
- traits for tray, selection, quick switch, window management, and signed
  updates so missing native implementations surface as recoverable overlays.

