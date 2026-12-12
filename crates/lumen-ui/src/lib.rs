//! GPUI-ready presentation layer.
//!
//! This crate maps [`lumen_app::AppState`] into a stable view model and typed
//! effects. The GPUI 0.12 element adapter consumes the same view model; it is
//! kept out of this crate's dependency graph so headless CI can verify layout,
//! focus, preview isolation, and keyboard dispatch without a GPU/desktop.

pub mod design;
pub mod events;
pub mod renderer;
pub mod view_model;

pub use design::{Color, DARK, DesignTokens, LIGHT, TOKENS, Theme, resolve_theme};
pub use events::{
    UiEffect, UiEvent, action_context, apply_edit, focus_for, handle as handle_event,
};
pub use renderer::{HeadlessRenderer, Renderer};
pub use view_model::{
    EmptyStateModel, FocusTarget, LauncherViewModel, OverlayModel, PreviewPaneModel,
    ResultRowModel, SearchBarModel, StatusModel, WindowKind,
};
