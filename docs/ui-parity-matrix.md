# Lumen-x UI Parity Matrix

Status values: **verified** (automated/headless evidence), **ported** (source
exists but live UI adapter is not wired), **pending** (not implemented), or
**hardware-gated** (requires a real macOS/Windows desktop).

The matrix is intentionally conservative. Full parity is not claimed until every
row is `verified` on both target operating systems.

## Shell and panel lifecycle

| Surface | Legacy reference | Status | Evidence / remaining |
| --- | --- | --- | --- |
| Search launcher panel | macOS `LauncherViews`, Windows `windows/ui` | ported | GPUI Kit window in `apps/lumen-x/src/gui.rs`; live screenshot acceptance pending |
| Non-activating floating panel | AppKit `NSPanel` / `WS_EX_NOACTIVATE` | hardware-gated | Platform trait exists; live AppKit/Win32 subclassing pending |
| Global hotkey wake/hide | Carbon / Win32 `RegisterHotKey` | ported | `lumen-platform::hotkey`; live registration untested here |
| Multi-monitor placement | `PanelGeometryController` | ported | `center_in_work_area` + monitor trait; native enumeration pending |
| Loss-of-focus dismissal | AppKit/Win32 focus handling | pending | Requires GPUI/AppKit/Win32 window owner |
| IME composition | platform text input | hardware-gated | Requires GPUI adapter and live desktop |

## Search and results

| Surface | Legacy reference | Status | Evidence / remaining |
| --- | --- | --- | --- |
| Typed search request/result path | `SearchSession`, Windows `query_gen`/`results_gen` | verified | `lumen-core` + `SearchController` tests |
| Stale-result rejection (`generation` + `expected_id`) | Windows query consistency | verified | `crates/lumen-app/src/search.rs` race tests |
| Cancellation/timeout | Windows/macOS search controllers | verified | cancellation and late-result tests |
| Name/pinyin/path/body lanes | `name_fast`, query fusion | ported | Basic typed lanes implemented; full pinyin/FTS ranking pending |
| Calculator and snippet instant results | inline calc / snippet library | verified | Typed `HitKind::Calculator`/`Snippet` fusion with stable IDs |
| Folders and application bundles | launcher result families | verified | Scanner emits `HitKind::Folder`/`Application`; app bundles are not descended |
| Keyboard navigation | launcher key handlers | verified | `events` + action registry tests |
| Selection and empty/loading state | launcher views | ported | GPUI rows, selection, onboarding banner, indexing status, and empty states wired |
| Result actions (open/reveal/copy/pin/ignore) | macOS/Windows action catalogs | ported | Open/reveal/copy commands; pin/ignore/secondary actions pending |
| Recent/home list | launcher home | pending | Empty state exists; frecency UI pending |
| Search syntax/filtering/sorting | launcher query parser | pending | Not yet ported |

## Preview

| Surface | Legacy reference | Status | Evidence / remaining |
| --- | --- | --- | --- |
| Markdown/code/text | inline preview | verified | `lumen-preview` tests + bounded file loading in `lumen-app` |
| CSV/TSV/XLSX table | `lumen-preview` | verified | Original invariant tests + bounded table loading tests |
| DOCX structured preview | `lumen-preview` office extractor | verified | Original adversarial DOCX/XLSX tests pass |
| Images | inline preview | ported | Dispatch only; GPUI image decode/render pending |
| PDF page preview | Quick Look/web preview | hardware-gated | Isolated-WebView routing rule implemented; native host pending |
| Office/HTML isolated window | document web preview | hardware-gated | `isolated_webview` flag, load-time strict CSP, and sanitizer exist; native host pending |
| Cloud placeholder zero-download | cloud guard | verified | `Hit::passive_preview_allowed` + placeholder dispatch tests |

## Settings, onboarding, i18n

| Surface | Legacy reference | Status | Evidence / remaining |
| --- | --- | --- | --- |
| Eight languages | `locales/*.json` | verified | Startup parity check; 1,172 keys per locale |
| Settings schema/defaults | Windows/macOS settings | ported | Versioned `AppSettings`, validation, atomic save |
| Legacy settings migration | `windows-settings.json` / `settings.json` / UserDefaults | ported | JSON fixtures + macOS plist parser; live defaults read untested |
| Snippet migration | `Snippets/snippets.json` | verified | Import/dedup/corrupt-source tests |
| Settings search/validation | settings views | ported | Validation issue list; GPUI panes pending |
| Onboarding/permission flow | `OnboardingView` | ported | First-run banner and permission/error overlay exist; full permission walkthrough pending |
| Light/dark tokens | `LumenTheme` | verified | Exact palette extracted into `lumen-ui::design` |
| Screenshot baselines | existing visual language | pending | Requires GPUI renderer |

## Advanced surfaces

| Surface | Legacy reference | Status | Evidence / remaining |
| --- | --- | --- | --- |
| Agent window | `AgentWindow` | pending | Mode + overlay contract only |
| Translation | `TranslationPanel` | pending | Command/mode contract only |
| Clipboard history | `ClipboardStore` | pending | Command/mode contract; persistence/capture pending |
| Quick switch | folder pins | pending | Mode + service trait |
| Tray menu | AppKit/Win32 tray | pending | Trait exists; native implementation pending |
| Selection/AX actions | `SelectionContextBridge` | pending | Trait exists; native AX/COM implementation pending |
| Window management | `WindowManagement.swift` | pending | Placement geometry verified; native move/resize pending |
| Signed updates | `LauncherUpdater` | ported | Envelope verification in `lumen-domain`; download/install host pending |

## Security boundaries

| Boundary | Status | Evidence |
| --- | --- | --- |
| Cloud placeholders never passively previewed | verified | Core + UI dispatch tests |
| HTML CSP/sanitizer | verified | `lumen-preview` INV-78 tests |
| OOXML DTD/traversal rejection | verified | `lumen-preview` office tests |
| Loopback-only std HTTP | verified | URL/chunked/response tests |
| Secrets never in settings JSON | verified | SecretStore boundary; file store absent |
| Index writer serialization | verified | Lock conflict/stale takeover tests |
| Unsupported index refused before backup | verified | Header compatibility tests |

## Live acceptance checklist

These items require real hardware and remain open:

1. macOS 14+: non-activating panel, IME, AX selection, Quick Look/PDF, tray,
   signing/notarization, update install.
2. Windows 10/11 x64: `WS_EX_NOACTIVATE`, focus retention, IME, WebView PDF/Office,
   tray, installer/portable upgrade.
3. 1M-file index/search, cold start, first paint, keystroke latency, and memory
   budgets.
4. GPUI UI test/screenshot baselines for every matrix row.

