//! GPUI Kit launcher window.
//!
//! The window owns the same [`AppState`] and [`SearchSession`] as the headless
//! launcher. Typing runs a typed in-process query, indexing is a background
//! task, and every row opens the real file through the platform adapter.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Theme as ComponentTheme, ThemeMode as ComponentThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FontWeight, Hsla, Render, Rgba, SharedString,
    Subscription, Window, WindowAppearance, WindowBounds, WindowOptions, div, px, size,
};
use lumen_app::{AppSettings, AppState, PanelMode, PanelOverlay, PreviewContent, instant_hits};
use lumen_core::{
    CancelToken, CoreError, Hit, HitKind, IndexBackend, IndexDocument, MemoryIndex, ScanOptions,
    ScanStats, SearchRequest, scan_directory,
};
use lumen_platform::PlatformServices;
use lumen_ui::design::{DARK, Theme as UiTheme, resolve_theme};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

const WINDOW_WIDTH: f32 = 820.0;
const WINDOW_HEIGHT: f32 = 560.0;
const PREVIEW_WIDTH: f32 = 320.0;
const MAX_INDEX_FILES_PER_ROOT: usize = 25_000;
const MAX_INDEX_DEPTH: usize = 8;
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(70);
const GUI_SMOKE_TIMEOUT: Duration = Duration::from_secs(20);

/// Open the production launcher window and run the GPUI event loop.
pub fn run(state: AppState, index_root: Option<PathBuf>, smoke: bool) -> Result<(), String> {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let window_options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)),
                    cx,
                )),
                window_min_size: Some(size(px(620.0), px(420.0))),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some(SharedString::new_static("Lumen-x")),
                    ..Default::default()
                }),
                app_id: Some("lumen-x".to_owned()),
                ..Default::default()
            };

            let view = gpui_kit::open_window(window_options, cx, |window, cx| {
                let roots = index_roots(index_root, &state.settings);
                let view = cx.new(|cx| LumenView::new(state, roots, window, cx));
                let input = view.read(cx).input.clone();
                input.update(cx, |input, cx| input.focus(window, cx));
                view.update(cx, |view, cx| view.apply_component_theme(window, cx));
                view
            });

            let (_, view) = match view {
                Ok(opened) => opened,
                Err(error) => {
                    eprintln!("lumen-x: failed to open the launcher window: {error}");
                    std::process::exit(1);
                }
            };
            if smoke {
                let attempts = GUI_SMOKE_TIMEOUT.as_millis() / 100;
                cx.spawn(async move |cx| {
                    for _ in 0..attempts {
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                        if cx.update(|cx| view.read(cx).smoke_ready()) {
                            break;
                        }
                    }
                    match cx.update(|cx| view.read(cx).smoke_status()) {
                        Ok(()) => {
                            println!("GUI SMOKE OK");
                            cx.update(|cx| cx.quit());
                        }
                        Err(message) => {
                            eprintln!("GUI SMOKE FAILED: {message}");
                            std::process::exit(1);
                        }
                    }
                })
                .detach();
            }
            std::mem::forget(cx.on_window_closed(|cx, _| cx.quit()));
        });
    Ok(())
}

fn index_roots(explicit: Option<PathBuf>, settings: &AppSettings) -> Vec<PathBuf> {
    index_roots_in(explicit, settings, &home_directory())
}

fn index_roots_in(
    explicit: Option<PathBuf>,
    settings: &AppSettings,
    home: &std::path::Path,
) -> Vec<PathBuf> {
    if let Some(root) = explicit {
        return vec![root];
    }
    if !settings.search_scope.is_empty() {
        return settings
            .search_scope
            .iter()
            .filter(|path| path.is_dir())
            .cloned()
            .collect();
    }

    let mut roots = Vec::new();
    for name in ["Desktop", "Documents", "Downloads"] {
        let candidate = home.join(name);
        if candidate.is_dir() {
            roots.push(candidate);
        }
    }
    if roots.is_empty() {
        roots.push(home.to_path_buf());
    }
    roots
}

fn home_directory() -> PathBuf {
    #[cfg(windows)]
    let variable = "USERPROFILE";
    #[cfg(not(windows))]
    let variable = "HOME";

    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

#[derive(Clone, Debug, Default)]
struct SharedIndex(Arc<RwLock<MemoryIndex>>);

impl SharedIndex {
    fn poisoned() -> CoreError {
        CoreError::Backend("index lock was poisoned".to_owned())
    }
}

impl IndexBackend for SharedIndex {
    fn upsert(&mut self, documents: Vec<IndexDocument>) -> lumen_core::Result<()> {
        self.0
            .write()
            .map_err(|_| Self::poisoned())?
            .upsert(documents)
    }

    fn remove(&mut self, id: u64) -> lumen_core::Result<()> {
        self.0.write().map_err(|_| Self::poisoned())?.remove(id)
    }

    fn clear(&mut self) -> lumen_core::Result<()> {
        self.0.write().map_err(|_| Self::poisoned())?.clear()
    }

    fn len(&self) -> usize {
        self.0.read().map(|index| index.len()).unwrap_or(0)
    }

    fn search(
        &self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> lumen_core::Result<Vec<Hit>> {
        self.0
            .read()
            .map_err(|_| Self::poisoned())?
            .search(request, cancel)
    }
}

struct LumenView {
    state: AppState,
    index: SharedIndex,
    services: PlatformServices,
    input: Entity<InputState>,
    preview_generation: u64,
    _input_subscription: Subscription,
    _appearance_subscription: Subscription,
    _index_task: Option<gpui_kit::Task<()>>,
    _search_task: Option<gpui_kit::Task<()>>,
    _preview_task: Option<gpui_kit::Task<()>>,
}

impl LumenView {
    fn new(
        state: AppState,
        roots: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = state.t("search.placeholder").to_owned();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let input_subscription = cx.subscribe(&input, Self::on_input_event);
        let appearance_subscription = cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_component_theme(window, cx);
            cx.notify();
        });
        let mut view = Self {
            state,
            index: SharedIndex::default(),
            services: PlatformServices::native(),
            input,
            preview_generation: 0,
            _input_subscription: input_subscription,
            _appearance_subscription: appearance_subscription,
            _index_task: None,
            _search_task: None,
            _preview_task: None,
        };
        view.state.indexing.running = true;
        view.state.indexing.message = Some("Preparing the local index...".to_owned());
        view.start_indexing(roots, cx);
        view.request_search(cx);
        view
    }

    fn apply_component_theme(&self, window: &mut Window, cx: &mut App) {
        let resolved = resolve_theme(self.state.theme, window_is_dark(window));
        let mode = if resolved == DARK {
            ComponentThemeMode::Dark
        } else {
            ComponentThemeMode::Light
        };
        ComponentTheme::change(mode, Some(window), cx);
    }

    fn smoke_ready(&self) -> bool {
        !self.state.indexing.running
    }

    fn smoke_status(&self) -> Result<(), String> {
        if self.state.indexing.running {
            return Err("indexing did not finish before the GUI smoke timeout".to_owned());
        }
        if let Some(PanelOverlay::Error { message, .. }) = self.state.active_overlay() {
            return Err(format!("startup error overlay: {message}"));
        }
        Ok(())
    }

    fn start_indexing(&mut self, roots: Vec<PathBuf>, cx: &mut Context<Self>) {
        if roots.is_empty() {
            self.state.indexing.running = false;
            self.state.indexing.message = Some("No search folders were found.".to_owned());
            self.state.push_overlay(PanelOverlay::Error {
                message: "No readable search folders were found. Configure search_scope in the settings file or pass --index <dir>.".to_owned(),
                recoverable: true,
            });
            return;
        }
        let options = ScanOptions {
            max_files: MAX_INDEX_FILES_PER_ROOT,
            max_depth: MAX_INDEX_DEPTH,
            include_hidden: self.state.settings.include_hidden,
            ..Default::default()
        };
        self.state.indexing.running = true;
        self.state.indexing.message = Some(format!(
            "Indexing {} folder{}...",
            roots.len(),
            if roots.len() == 1 { "" } else { "s" }
        ));

        let index = self.index.clone();
        self._index_task = Some(cx.spawn(async move |this, cx| {
            let (stats, error) = cx
                .background_spawn(async move {
                    let (documents, stats) = scan_roots(&roots, &options);
                    let mut target = index;
                    (
                        stats,
                        target
                            .upsert(documents)
                            .err()
                            .map(|error| error.to_string()),
                    )
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.state.indexing.running = false;
                view.state.indexing.scanned = stats.visited;
                view.state.indexing.indexed = stats.indexed;
                view.state.indexing.message = Some(format!(
                    "Indexed {} item{}{}",
                    stats.indexed,
                    if stats.indexed == 1 { "" } else { "s" },
                    if stats.truncated {
                        " (bounded scan)"
                    } else {
                        ""
                    }
                ));
                if let Some(error) = error {
                    view.state.push_overlay(PanelOverlay::Error {
                        message: format!("Indexing failed: {error}"),
                        recoverable: true,
                    });
                }
                view.request_search(cx);
                cx.notify();
            });
        }));
    }

    fn on_input_event(
        &mut self,
        _input: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.close_preview();
                self.state.mode = PanelMode::Search;
                self.request_search(cx);
            }
            InputEvent::PressEnter { .. } => self.open_selected(cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn request_search(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let mut request = SearchRequest::new(query).with_limit(self.state.settings.max_results);
        request.include_hidden = self.state.settings.include_hidden;
        let ticket = self.state.search.begin(request.clone());
        let cancel = self.state.search.cancel_token().clone();
        let index = self.index.clone();
        let query = request.query.clone();
        self._search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            if cancel.is_cancelled() {
                return;
            }
            let result = cx
                .background_spawn(async move {
                    lumen_core::search_cancellable(&index, &request, &cancel)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(mut hits) => {
                        let mut fused = instant_hits(&query, &view.state.settings);
                        fused.append(&mut hits);
                        fused.truncate(view.state.settings.max_results);
                        view.state.search.accept(ticket, Ok(fused));
                    }
                    Err(error) => {
                        view.state.search.accept(ticket, Err(error));
                    }
                }
                view.state.sync_search_selection();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn select_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.state.active_overlay().is_some() || index >= self.state.hits().len() {
            return;
        }
        self.state.selected_index = Some(index);
        self.state.mode = PanelMode::Search;
        self.request_preview(cx);
    }

    fn preview_selected(&mut self, cx: &mut Context<Self>) {
        if self.state.active_overlay().is_none() && self.state.selected_hit().is_some() {
            self.request_preview(cx);
        }
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        if self.state.active_overlay().is_some() {
            return;
        }
        let Some(hit) = self.state.selected_hit().cloned() else {
            return;
        };
        if !hit.passive_preview_allowed() {
            self.state.push_overlay(PanelOverlay::Error {
                message: format!(
                    "{} is stored online-only. Download a local copy before opening it.",
                    hit.display
                ),
                recoverable: true,
            });
            cx.notify();
            return;
        }
        if let Some(path) = hit.path.as_deref() {
            if let Err(error) = self.services.file_dialog.open(path) {
                self.state.push_overlay(PanelOverlay::Error {
                    message: format!("Could not open {}: {error}", path.display()),
                    recoverable: true,
                });
                cx.notify();
            }
            return;
        }

        let text = hit
            .snippet
            .clone()
            .filter(|_| hit.kind != HitKind::Calculator)
            .unwrap_or_else(|| hit.display.clone());
        if let Err(error) = self.services.clipboard.write_text(&text) {
            self.state.push_overlay(PanelOverlay::Error {
                message: format!("Could not copy the result: {error}"),
                recoverable: true,
            });
        }
        cx.notify();
    }

    fn copy_selected(&mut self, cx: &mut Context<Self>) {
        if self.state.active_overlay().is_some() {
            return;
        }
        let Some(hit) = self.state.selected_hit() else {
            return;
        };
        let text = hit
            .path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| hit.display.clone());
        if let Err(error) = self.services.clipboard.write_text(&text) {
            self.state.push_overlay(PanelOverlay::Error {
                message: format!("Could not copy to the clipboard: {error}"),
                recoverable: true,
            });
        }
        cx.notify();
    }

    fn dismiss_overlay(&mut self, cx: &mut Context<Self>) {
        self.state.close_top_overlay();
        cx.notify();
    }

    fn close_preview(&mut self) {
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.state.close_preview();
    }

    fn request_preview(&mut self, cx: &mut Context<Self>) {
        if self.state.active_overlay().is_some() {
            return;
        }
        let Some(hit) = self.state.selected_hit().cloned() else {
            return;
        };
        self.preview_generation = self.preview_generation.wrapping_add(1);
        let generation = self.preview_generation;
        self.state.preview = None;
        self.state.mode = PanelMode::Search;

        let title = hit.display.clone();
        let path = hit.path.clone();
        let preview_hit = hit.clone();
        if !hit.passive_preview_allowed() {
            self.state.preview = Some(PreviewContent::from_title(
                title,
                path.as_deref(),
                Some(&preview_hit),
            ));
            cx.notify();
            return;
        }
        let selected_id = hit.id;
        self._preview_task = Some(cx.spawn(async move |this, cx| {
            let content = cx
                .background_spawn(async move {
                    PreviewContent::from_title(title, path.as_deref(), Some(&preview_hit))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                let still_selected = view
                    .state
                    .selected_hit()
                    .is_some_and(|hit| hit.id == selected_id);
                if view.preview_generation == generation && still_selected {
                    view.state.preview = Some(content);
                    view.state.mode = PanelMode::Search;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn on_key_down(
        &mut self,
        event: &gpui_kit::KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.active_overlay().is_some() {
            if event.keystroke.key == "escape" {
                self.dismiss_overlay(cx);
            }
            cx.stop_propagation();
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => {
                self.state.select_next();
                if self.state.preview.is_some() {
                    self.request_preview(cx);
                }
                cx.stop_propagation();
                cx.notify();
            }
            "up" => {
                self.state.select_previous();
                if self.state.preview.is_some() {
                    self.request_preview(cx);
                }
                cx.stop_propagation();
                cx.notify();
            }
            "tab" => {
                self.preview_selected(cx);
                cx.stop_propagation();
            }
            "escape" => {
                if self.state.preview.is_some() {
                    self.close_preview();
                } else {
                    self.input.update(cx, |input, cx| {
                        input.set_value("", _window, cx);
                    });
                    self.state.search.reset();
                    self.state.selected_index = None;
                    self.preview_generation = self.preview_generation.wrapping_add(1);
                }
                cx.stop_propagation();
                cx.notify();
            }
            _ => {}
        }
    }

    fn render_header(&self, theme: UiTheme) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(color(theme.sidebar_background))
            .border_b_1()
            .border_color(color(theme.hairline))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(10.0))
                                    .h(px(10.0))
                                    .rounded_full()
                                    .bg(color(theme.amber)),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Lumen"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(theme.text_tertiary))
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme.text_tertiary))
                            .child(self.state.locale().code()),
                    ),
            )
            .child(
                Input::new(&self.input)
                    .id("lumen-search")
                    .cleanable(true)
                    .disabled(self.state.active_overlay().is_some())
                    .w_full()
                    .h(px(44.0)),
            )
    }

    fn render_body(&self, cx: &mut Context<Self>, theme: UiTheme) -> impl IntoElement {
        let preview_open = self.state.preview.is_some();
        div()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.0))
            .child(self.render_results(cx, theme))
            .children(preview_open.then(|| self.render_preview(cx, theme)))
    }

    fn render_results(&self, cx: &mut Context<Self>, theme: UiTheme) -> impl IntoElement {
        let query = self.input.read(cx).value().to_string();
        let hits = self.state.hits();
        let body = if hits.is_empty() {
            let (title, message) = if self.state.indexing.running {
                (
                    "Building your local index".to_owned(),
                    self.state
                        .indexing
                        .message
                        .clone()
                        .unwrap_or_else(|| "Scanning your search folders.".to_owned()),
                )
            } else if query.trim().is_empty() {
                (
                    self.state.t("search.recent_section").to_owned(),
                    "Type to search, or press an arrow key to browse indexed files.".to_owned(),
                )
            } else {
                (
                    "No matching results".to_owned(),
                    format!("Nothing matched {query:?} in the current index."),
                )
            };
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .p_8()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(color(theme.text_secondary))
                        .text_center()
                        .child(message),
                )
                .into_any_element()
        } else {
            let mut list = div()
                .id("lumen-results")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .p_2();
            for (index, hit) in hits.iter().enumerate() {
                list = list.child(self.render_row(index, hit, cx, theme));
            }
            list.into_any_element()
        };

        div().flex().flex_col().flex_1().min_w(px(0.0)).child(body)
    }

    fn render_row(
        &self,
        index: usize,
        hit: &Hit,
        cx: &mut Context<Self>,
        theme: UiTheme,
    ) -> impl IntoElement {
        let selected = self.state.selected_index == Some(index);
        let background = if selected {
            color(theme.nav_active_background)
        } else {
            Hsla::transparent_black()
        };
        let subtitle = hit
            .subtitle
            .clone()
            .or_else(|| hit.path.as_ref().map(|path| path.display().to_string()))
            .unwrap_or_default();
        let kind = hit_kind_label(hit.kind);

        div()
            .id(("lumen-row", index))
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded_md()
            .bg(background)
            .cursor_pointer()
            .hover(move |style| style.bg(color(theme.well_background)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _window, cx| {
                this.select_row(index, cx);
                let double_click = matches!(
                    event,
                    ClickEvent::Mouse(mouse) if mouse.up.click_count >= 2
                );
                if double_click {
                    this.open_selected(cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_sm()
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(hit.display.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(color(theme.text_tertiary))
                            .child(kind),
                    ),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(color(theme.text_secondary))
                    .child(subtitle),
            )
            .children(hit.snippet.clone().map(|snippet| {
                div()
                    .truncate()
                    .text_xs()
                    .text_color(color(theme.text_tertiary))
                    .child(snippet)
            }))
    }

    fn render_preview(&self, cx: &mut Context<Self>, theme: UiTheme) -> AnyElement {
        let Some(preview) = self.state.preview.as_ref() else {
            return div().into_any_element();
        };
        let title = self
            .state
            .selected_hit()
            .map(|hit| hit.display.clone())
            .unwrap_or_else(|| "Preview".to_owned());
        let body = preview_body(preview);
        let kind = preview.kind().to_ascii_uppercase();

        div()
            .flex()
            .flex_col()
            .w(px(PREVIEW_WIDTH))
            .flex_none()
            .min_h(px(0.0))
            .bg(color(theme.well_background))
            .border_l_1()
            .border_color(color(theme.hairline))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .p_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        Button::new("lumen-close-preview")
                            .ghost()
                            .compact()
                            .label(self.state.t("common.close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_preview();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .pb_2()
                    .text_xs()
                    .text_color(color(theme.text_tertiary))
                    .child(kind),
            )
            .child(
                div()
                    .id("lumen-preview-body")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .text_color(color(theme.text_secondary))
                    .child(body),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(color(theme.hairline))
                    .child(
                        Button::new("lumen-open-selected")
                            .primary()
                            .compact()
                            .label(self.state.t("common.open"))
                            .on_click(cx.listener(|this, _, _, cx| this.open_selected(cx))),
                    )
                    .child(
                        Button::new("lumen-copy-selected")
                            .secondary()
                            .compact()
                            .label(self.state.t("common.copy"))
                            .on_click(cx.listener(|this, _, _, cx| this.copy_selected(cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_footer(&self, theme: UiTheme) -> impl IntoElement {
        let status = if self.state.indexing.running {
            self.state
                .indexing
                .message
                .clone()
                .unwrap_or_else(|| "Indexing...".to_owned())
        } else if let Some(message) = &self.state.indexing.message {
            message.clone()
        } else {
            format!(
                "{} result{}",
                self.state.hits().len(),
                if self.state.hits().len() == 1 {
                    ""
                } else {
                    "s"
                }
            )
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_2()
            .bg(color(theme.sidebar_background))
            .border_t_1()
            .border_color(color(theme.hairline))
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(color(theme.text_tertiary))
                    .child(status),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(color(theme.text_tertiary))
                    .child("↑↓ navigate · Tab preview · Enter open · Esc clear"),
            )
    }

    fn render_overlay(&self, cx: &mut Context<Self>, theme: UiTheme) -> AnyElement {
        let Some(overlay) = self.state.active_overlay() else {
            return div().into_any_element();
        };
        let (title, message) = match overlay {
            PanelOverlay::Permission { service, message } => (service.clone(), message.clone()),
            PanelOverlay::FileDialog { title, path } => (
                title.clone(),
                path.as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
            ),
            PanelOverlay::Update { version, notes } => (version.clone(), notes.clone()),
            PanelOverlay::Error { message, .. } => ("Error".to_owned(), message.clone()),
        };

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(color(theme.canvas_background.with_alpha(0.82)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w(px(380.0))
                    .p_5()
                    .rounded_lg()
                    .bg(color(theme.card_background))
                    .border_1()
                    .border_color(color(theme.card_border))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(color(theme.text_secondary))
                            .child(message),
                    )
                    .child(
                        Button::new("lumen-overlay-dismiss")
                            .secondary()
                            .label(self.state.t("common.close"))
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_overlay(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for LumenView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = resolve_theme(self.state.theme, window_is_dark(window));
        let onboarding = self.state.mode == PanelMode::Onboarding;
        let overlay = self
            .state
            .active_overlay()
            .map(|_| self.render_overlay(cx, theme).into_any_element());

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(theme.canvas_background))
            .text_color(color(theme.text_primary))
            .capture_key_down(cx.listener(Self::on_key_down))
            .child(self.render_header(theme))
            .children(onboarding.then(|| self.render_onboarding(cx, theme)))
            .child(self.render_body(cx, theme))
            .child(self.render_footer(theme))
            .children(overlay)
    }
}

impl LumenView {
    fn render_onboarding(&self, cx: &mut Context<Self>, theme: UiTheme) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_2()
            .bg(color(theme.nav_active_background))
            .border_b_1()
            .border_color(color(theme.hairline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Welcome to Lumen-x"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme.text_secondary))
                            .child("Search your local files while indexing finishes in the background."),
                    ),
            )
            .child(
                Button::new("lumen-onboarding-dismiss")
                    .primary()
                    .compact()
                    .label("Get started")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state.mode = PanelMode::Search;
                        cx.notify();
                    })),
            )
    }
}

fn scan_roots(roots: &[PathBuf], options: &ScanOptions) -> (Vec<IndexDocument>, ScanStats) {
    let mut documents = Vec::new();
    let mut stats = ScanStats::default();
    for root in roots {
        let root_options = ScanOptions {
            max_total_body_bytes: options
                .max_total_body_bytes
                .saturating_sub(stats.body_bytes),
            ..options.clone()
        };
        let (mut found, found_stats) = scan_directory(root, &root_options);
        documents.append(&mut found);
        stats.visited += found_stats.visited;
        stats.indexed += found_stats.indexed;
        stats.skipped += found_stats.skipped;
        stats.unreadable += found_stats.unreadable;
        stats.bodies += found_stats.bodies;
        stats.body_bytes += found_stats.body_bytes;
        stats.truncated |= found_stats.truncated;
    }
    (documents, stats)
}

fn window_is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

fn color(value: lumen_ui::Color) -> Hsla {
    Rgba {
        r: value.r,
        g: value.g,
        b: value.b,
        a: value.a,
    }
    .into()
}

fn hit_kind_label(kind: HitKind) -> &'static str {
    match kind {
        HitKind::File => "FILE",
        HitKind::Folder => "FOLDER",
        HitKind::Application => "APP",
        HitKind::Command => "COMMAND",
        HitKind::Calculator => "CALC",
        HitKind::Clipboard => "CLIP",
        HitKind::Snippet => "SNIPPET",
        HitKind::Bookmark => "BOOKMARK",
        HitKind::Quicklink => "LINK",
        HitKind::Setting => "SETTING",
        HitKind::System => "SYSTEM",
        HitKind::Web => "WEB",
    }
}

fn preview_body(content: &PreviewContent) -> String {
    let body = match content {
        PreviewContent::Markdown { text } | PreviewContent::Text { text } => text.clone(),
        PreviewContent::Code { language, text } => format!("{language}\n\n{text}"),
        PreviewContent::Table { headers, rows } => {
            let mut lines = Vec::new();
            if !headers.is_empty() {
                lines.push(headers.join(" | "));
                lines.push("-".repeat(headers.join(" | ").len()));
            }
            lines.extend(rows.iter().map(|row| row.join(" | ")));
            lines.join("\n")
        }
        PreviewContent::Image { path } => format!("{}\n\nImage preview", path.display()),
        PreviewContent::Pdf { path, page } => {
            format!("{}\n\nPDF page {page}", path.display())
        }
        PreviewContent::Office { path } => {
            format!("{}\n\nOffice preview", path.display())
        }
        PreviewContent::Html { .. } => {
            "HTML is sanitized and routed to the isolated preview host.".to_owned()
        }
        PreviewContent::CloudPlaceholder { name, provider } => {
            format!("{name} is stored in {provider}. Download a local copy before previewing it.")
        }
        PreviewContent::Unsupported { reason } => reason.clone(),
    };
    body.chars().take(12_000).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_home(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "lumen-x-gui-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn explicit_index_root_wins() {
        let home = temp_home("explicit");
        let settings = AppSettings::default();
        assert_eq!(
            index_roots_in(Some(PathBuf::from("/tmp/index")), &settings, &home),
            vec![PathBuf::from("/tmp/index")]
        );
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn configured_scope_is_used_when_directories_exist() {
        let home = temp_home("scope");
        let scope = home.join("workspace");
        fs::create_dir_all(&scope).unwrap();
        let settings = AppSettings {
            search_scope: vec![scope.clone(), home.join("missing")],
            ..AppSettings::default()
        };
        assert_eq!(index_roots_in(None, &settings, &home), vec![scope]);

        let missing = AppSettings {
            search_scope: vec![home.join("missing-a"), home.join("missing-b")],
            ..AppSettings::default()
        };
        assert!(index_roots_in(None, &missing, &home).is_empty());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn default_roots_use_common_user_directories_then_home() {
        let home = temp_home("defaults");
        let documents = home.join("Documents");
        fs::create_dir_all(&documents).unwrap();
        assert_eq!(
            index_roots_in(None, &AppSettings::default(), &home),
            vec![documents]
        );

        fs::remove_dir_all(home.join("Documents")).unwrap();
        assert_eq!(
            index_roots_in(None, &AppSettings::default(), &home),
            vec![home.clone()]
        );
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn aggregate_body_budget_is_shared_across_roots() {
        let home = temp_home("multi-root-budget");
        let first = home.join("first");
        let second = home.join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("a.txt"), "aaaa").unwrap();
        fs::write(second.join("b.txt"), "bbbb").unwrap();
        let options = ScanOptions {
            max_body_bytes: 8,
            max_total_body_bytes: 5,
            ..ScanOptions::default()
        };
        let (documents, stats) = scan_roots(&[first, second], &options);
        assert_eq!(documents.len(), 2);
        assert_eq!(stats.bodies, 1);
        assert_eq!(stats.body_bytes, 4);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn preview_and_kind_labels_cover_typed_content() {
        assert_eq!(hit_kind_label(HitKind::Application), "APP");
        assert_eq!(
            preview_body(&PreviewContent::CloudPlaceholder {
                name: "report.pdf".to_owned(),
                provider: "iCloud".to_owned(),
            }),
            "report.pdf is stored in iCloud. Download a local copy before previewing it."
        );
    }
}
