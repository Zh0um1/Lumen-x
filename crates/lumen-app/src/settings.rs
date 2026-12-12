//! Versioned settings, tolerant one-time migration, and validation.

use crate::json::nesting_exceeds;
use crate::paths::DataPaths;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
pub const MIN_CLIPBOARD_LIMIT: usize = 20;
pub const MAX_CLIPBOARD_LIMIT: usize = 1_000;
pub const MIN_RESULTS: usize = 1;
pub const MAX_RESULTS: usize = 500;
pub use crate::json::MAX_JSON_NESTING;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultFileAction {
    #[default]
    Open,
    Reveal,
    CopyPath,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Prerelease,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiProviderConfig {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub api_format: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickSwitchFolder {
    pub name: String,
    pub path: PathBuf,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinnedApp {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSnippet {
    pub id: String,
    pub alias: String,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    #[serde(alias = "createdAt")]
    pub created_at: u64,
    #[serde(alias = "updatedAt")]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub locale: String,
    pub theme_mode: ThemeMode,
    pub reduce_motion: bool,
    pub hotkey: String,
    pub default_file_action: DefaultFileAction,
    pub max_results: usize,
    pub include_hidden: bool,
    pub fuzzy_search: bool,
    pub search_scope: Vec<PathBuf>,
    pub clipboard_enabled: bool,
    pub clipboard_limit: usize,
    pub selection_enabled: bool,
    pub bookmarks_enabled: bool,
    pub currency_auto_refresh: bool,
    pub agent_enabled: bool,
    pub agent_thinking_level: String,
    pub agent_approval_policy: String,
    pub translation_target: String,
    pub embedding_backend: String,
    pub update_channel: UpdateChannel,
    pub folder_aliases: BTreeMap<String, PathBuf>,
    pub quick_switch_folders: Vec<QuickSwitchFolder>,
    pub pinned_apps: Vec<PinnedApp>,
    pub snippets: Vec<AppSnippet>,
    pub ai_providers: Vec<AiProviderConfig>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            locale: "system".to_owned(),
            theme_mode: ThemeMode::System,
            reduce_motion: false,
            hotkey: "alt+space".to_owned(),
            default_file_action: DefaultFileAction::Open,
            max_results: 50,
            include_hidden: false,
            fuzzy_search: true,
            search_scope: Vec::new(),
            clipboard_enabled: false,
            clipboard_limit: 200,
            selection_enabled: true,
            bookmarks_enabled: true,
            currency_auto_refresh: true,
            agent_enabled: true,
            agent_thinking_level: "auto".to_owned(),
            agent_approval_policy: "auto_safe".to_owned(),
            translation_target: "zh-CN".to_owned(),
            embedding_backend: "gemma".to_owned(),
            update_channel: UpdateChannel::Stable,
            folder_aliases: BTreeMap::new(),
            quick_switch_folders: Vec::new(),
            pinned_apps: Vec::new(),
            snippets: Vec::new(),
            ai_providers: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        let bytes = fs::read(path).map_err(SettingsError::Io)?;
        if nesting_exceeds(&bytes, MAX_JSON_NESTING) {
            return Err(SettingsError::Corrupt {
                path: path.to_path_buf(),
                message: format!("JSON nesting exceeds {MAX_JSON_NESTING} levels"),
            });
        }
        let mut settings: Self =
            serde_json::from_slice(&bytes).map_err(|error| SettingsError::Corrupt {
                path: path.to_path_buf(),
                message: error.to_string(),
            })?;
        settings.normalize();
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let mut normalized = self.clone();
        normalized.normalize();
        let bytes = serde_json::to_vec_pretty(&normalized)
            .map_err(|error| SettingsError::Serialize(error.to_string()))?;
        write_private_atomic(path, &bytes).map_err(SettingsError::Io)
    }

    pub fn validate(&self) -> Vec<SettingsIssue> {
        let mut issues = Vec::new();
        if self.locale.trim().is_empty() {
            issues.push(SettingsIssue::new("locale", "locale must not be empty"));
        } else if !self.locale.eq_ignore_ascii_case("system")
            && crate::i18n::Locale::from_code(&self.locale).is_none()
        {
            issues.push(SettingsIssue::new(
                "locale",
                "locale must be system or one of the shipped locale codes",
            ));
        }
        if self.hotkey.trim().is_empty() {
            issues.push(SettingsIssue::new("hotkey", "hotkey must not be empty"));
        }
        if !(MIN_RESULTS..=MAX_RESULTS).contains(&self.max_results) {
            issues.push(SettingsIssue::new(
                "max_results",
                format!("max_results must be between {MIN_RESULTS} and {MAX_RESULTS}"),
            ));
        }
        if !(MIN_CLIPBOARD_LIMIT..=MAX_CLIPBOARD_LIMIT).contains(&self.clipboard_limit) {
            issues.push(SettingsIssue::new(
                "clipboard_limit",
                format!(
                    "clipboard_limit must be between {MIN_CLIPBOARD_LIMIT} and {MAX_CLIPBOARD_LIMIT}"
                ),
            ));
        }
        let mut aliases = BTreeSet::new();
        for (alias, path) in &self.folder_aliases {
            let alias = alias.trim();
            if alias.is_empty() {
                issues.push(SettingsIssue::new(
                    "folder_aliases",
                    "alias must not be empty",
                ));
            } else if !aliases.insert(alias.to_lowercase()) {
                issues.push(SettingsIssue::new(
                    "folder_aliases",
                    format!("duplicate folder alias {alias:?}"),
                ));
            }
            if path.as_os_str().is_empty() {
                issues.push(SettingsIssue::new(
                    "folder_aliases",
                    format!("folder alias {alias:?} has an empty path"),
                ));
            }
        }
        let mut snippet_aliases = BTreeSet::new();
        for snippet in &self.snippets {
            let alias = snippet.alias.trim().to_lowercase();
            if alias.is_empty() {
                issues.push(SettingsIssue::new(
                    "snippets",
                    "snippet alias must not be empty",
                ));
            } else if !snippet_aliases.insert(alias) {
                issues.push(SettingsIssue::new(
                    "snippets",
                    format!("duplicate snippet alias {:?}", snippet.alias),
                ));
            }
            if snippet.body.len() > 32 * 1024 {
                issues.push(SettingsIssue::new(
                    "snippets",
                    format!("snippet {:?} exceeds 32 KiB", snippet.alias),
                ));
            }
        }
        for provider in &self.ai_providers {
            if provider.id.trim().is_empty() {
                issues.push(SettingsIssue::new(
                    "ai_providers",
                    "provider id must not be empty",
                ));
            }
            if !(provider.base_url.starts_with("http://")
                || provider.base_url.starts_with("https://"))
            {
                issues.push(SettingsIssue::new(
                    "ai_providers",
                    format!("provider {:?} has an invalid base URL", provider.id),
                ));
            }
        }
        issues
    }

    pub fn normalize(&mut self) {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        let locale = self.locale.trim();
        self.locale = if locale.eq_ignore_ascii_case("system") {
            "system".to_owned()
        } else {
            crate::i18n::Locale::from_code(locale)
                .unwrap_or(crate::i18n::Locale::En)
                .code()
                .to_owned()
        };
        self.clipboard_limit = self
            .clipboard_limit
            .clamp(MIN_CLIPBOARD_LIMIT, MAX_CLIPBOARD_LIMIT);
        self.max_results = self.max_results.clamp(MIN_RESULTS, MAX_RESULTS);
        self.hotkey = normalize_hotkey(&self.hotkey);
        self.folder_aliases
            .retain(|alias, path| !alias.trim().is_empty() && !path.as_os_str().is_empty());
        self.snippets
            .retain(|snippet| !snippet.alias.trim().is_empty());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsIssue {
    pub field: &'static str,
    pub message: String,
}

impl SettingsIssue {
    fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

#[derive(Debug)]
pub enum SettingsError {
    Io(io::Error),
    Corrupt { path: PathBuf, message: String },
    Serialize(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "settings I/O error: {error}"),
            Self::Corrupt { path, message } => {
                write!(
                    f,
                    "{} is corrupt and was not modified: {message}",
                    path.display()
                )
            }
            Self::Serialize(message) => write!(f, "settings serialization error: {message}"),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Corrupt { .. } | Self::Serialize(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub source: Option<PathBuf>,
    pub imported_settings: bool,
    pub imported_snippets: usize,
    pub skipped_snippets: usize,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct LoadedSettings {
    pub settings: AppSettings,
    pub report: MigrationReport,
    pub created: bool,
}

/// Load `lumen-x-settings.json`, or migrate legacy settings exactly once.
///
/// Legacy files are read-only inputs. A corrupt new settings file is reported
/// and never overwritten.
pub fn load_or_migrate(paths: &DataPaths) -> Result<LoadedSettings, SettingsError> {
    paths.ensure().map_err(SettingsError::Io)?;
    let target = paths.settings();
    if target.is_file() {
        return Ok(LoadedSettings {
            settings: AppSettings::load(&target)?,
            report: MigrationReport::default(),
            created: false,
        });
    }

    let mut report = MigrationReport::default();
    let mut settings = match find_legacy_source(paths) {
        Some((path, value)) => {
            report.source = Some(path);
            report.imported_settings = true;
            migrate_value(&value)
        }
        None => AppSettings::default(),
    };

    let snippets_path = paths.legacy_snippets();
    if snippets_path.is_file() {
        match import_snippets(&snippets_path) {
            Ok((snippets, skipped)) => {
                if !snippets.is_empty() {
                    settings.snippets = snippets;
                }
                report.imported_snippets = settings.snippets.len();
                report.skipped_snippets = skipped;
            }
            Err(message) => report.notes.push(message),
        }
    }

    settings.normalize();
    settings.save(&target)?;
    Ok(LoadedSettings {
        settings,
        report,
        created: true,
    })
}

fn find_legacy_source(paths: &DataPaths) -> Option<(PathBuf, Value)> {
    for path in paths.legacy_json_settings() {
        if path.is_file()
            && let Ok(bytes) = fs::read(&path)
            && !nesting_exceeds(&bytes, MAX_JSON_NESTING)
            && let Ok(value) = serde_json::from_slice(&bytes)
        {
            return Some((path, value));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(value) = macos_defaults() {
            return Some((
                PathBuf::from("io.github.surfire.lumen (UserDefaults)"),
                value,
            ));
        }
    }
    None
}

fn migrate_value(value: &Value) -> AppSettings {
    let mut settings = AppSettings::default();
    if let Some(locale) = first_string(value, &["locale", "language"]) {
        settings.locale = locale;
    }
    if let Some(theme) = first_string(value, &["theme_mode", "theme"]) {
        settings.theme_mode = parse_theme(&theme);
    }
    if let Some(version) = value.get("schema_version").and_then(Value::as_u64) {
        settings.schema_version = u32::try_from(version).unwrap_or(SETTINGS_SCHEMA_VERSION);
    }
    if let Some(hotkey) = value.get("hotkey").or_else(|| value.get("hot_key")) {
        settings.hotkey = migrate_hotkey(hotkey);
    }
    if let Some(max_results) = first_usize(
        value,
        &["max_results", "maxResults", "result_limit", "resultLimit"],
    ) {
        settings.max_results = max_results;
    }
    if let Some(action) = first_string(value, &["default_file_action", "defaultFileAction"]) {
        settings.default_file_action = match action.to_ascii_lowercase().as_str() {
            "reveal" | "show" => DefaultFileAction::Reveal,
            "copy_path" | "copy" => DefaultFileAction::CopyPath,
            _ => DefaultFileAction::Open,
        };
    }
    copy_bool(value, &["include_hidden"], &mut settings.include_hidden);
    copy_bool(value, &["fuzzy_search"], &mut settings.fuzzy_search);
    copy_bool(
        value,
        &["clipboard_enabled"],
        &mut settings.clipboard_enabled,
    );
    copy_bool(
        value,
        &["selection_enabled"],
        &mut settings.selection_enabled,
    );
    copy_bool(
        value,
        &["bookmarks_enabled"],
        &mut settings.bookmarks_enabled,
    );
    copy_bool(
        value,
        &["currency_auto_refresh"],
        &mut settings.currency_auto_refresh,
    );
    copy_bool(value, &["agent_enabled"], &mut settings.agent_enabled);
    if let Some(limit) = first_usize(value, &["clipboard_limit"]) {
        settings.clipboard_limit = limit;
    }
    if let Some(level) = first_string(value, &["agent_thinking_level"]) {
        settings.agent_thinking_level = level;
    }
    if let Some(policy) = first_string(value, &["agent_approval_policy"]) {
        settings.agent_approval_policy = policy;
    }
    if let Some(target) = first_string(
        value,
        &[
            "translation_target",
            "translation_target_lang",
            "translationTarget",
        ],
    ) {
        settings.translation_target = target;
    }
    if let Some(backend) = first_string(value, &["embedding_backend"]) {
        settings.embedding_backend = backend;
    }
    if let Some(channel) = first_string(value, &["update_channel"]) {
        settings.update_channel = if channel.eq_ignore_ascii_case("prerelease") {
            UpdateChannel::Prerelease
        } else {
            UpdateChannel::Stable
        };
    }
    if let Some(scope) = value
        .get("search_scope")
        .or_else(|| value.get("scope_paths"))
        .and_then(Value::as_array)
    {
        settings.search_scope = scope
            .iter()
            .filter_map(Value::as_str)
            .map(PathBuf::from)
            .collect();
    }
    if let Some(aliases) = value.get("folder_aliases").and_then(Value::as_object) {
        for (alias, path) in aliases {
            if let Some(path) = path.as_str() {
                settings
                    .folder_aliases
                    .insert(alias.clone(), PathBuf::from(path));
            }
        }
    }
    if let Some(folders) = value.get("quick_switch_folders").and_then(Value::as_array) {
        settings.quick_switch_folders = folders
            .iter()
            .filter_map(|folder| {
                Some(QuickSwitchFolder {
                    name: folder.get("name")?.as_str()?.to_owned(),
                    path: PathBuf::from(folder.get("path")?.as_str()?),
                    pinned: folder
                        .get("pinned")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect();
    }
    if let Some(apps) = value.get("pinned_apps").and_then(Value::as_array) {
        settings.pinned_apps = apps
            .iter()
            .filter_map(|app| {
                Some(PinnedApp {
                    name: app.get("name")?.as_str()?.to_owned(),
                    path: PathBuf::from(app.get("path")?.as_str()?),
                })
            })
            .collect();
    }
    if let Some(providers) = value
        .get("ai_providers")
        .or_else(|| value.get("providers"))
        .and_then(Value::as_array)
    {
        settings.ai_providers = providers
            .iter()
            .filter_map(|provider| {
                Some(AiProviderConfig {
                    id: provider.get("id")?.as_str()?.to_owned(),
                    name: provider
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    base_url: provider
                        .get("base_url")
                        .or_else(|| provider.get("baseUrl"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    model: provider
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    api_format: provider
                        .get("api_format")
                        .or_else(|| provider.get("apiFormat"))
                        .and_then(Value::as_str)
                        .unwrap_or("openai_chat")
                        .to_owned(),
                })
            })
            .collect();
    }
    settings
}

fn parse_theme(raw: &str) -> ThemeMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "light" => ThemeMode::Light,
        "dark" => ThemeMode::Dark,
        _ => ThemeMode::System,
    }
}

fn normalize_hotkey(raw: &str) -> String {
    let mut parts: Vec<String> = raw
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .map(|part| match part.as_str() {
            "cmd" | "command" | "meta" | "super" | "win" => "cmd".to_owned(),
            "option" | "opt" => "alt".to_owned(),
            "control" => "ctrl".to_owned(),
            " " | "spacebar" | "space" => "space".to_owned(),
            _ => part,
        })
        .collect();
    parts.sort_by_key(|part| match part.as_str() {
        "ctrl" => 0,
        "alt" => 1,
        "shift" => 2,
        "cmd" => 3,
        _ => 4,
    });
    parts.dedup();
    parts.join("+")
}

fn migrate_hotkey(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return normalize_hotkey(text);
    }
    let vk = value
        .get("vk")
        .or_else(|| value.get("code"))
        .and_then(Value::as_u64)
        .unwrap_or(0x20);
    let modifiers = value.get("modifiers").and_then(Value::as_u64).unwrap_or(1);
    let key = match vk {
        0x20 | 49 => "space".to_owned(),
        0x0D => "enter".to_owned(),
        0x1B => "escape".to_owned(),
        0x09 => "tab".to_owned(),
        _ if (0x30..=0x39).contains(&vk) => char::from(b'0' + (vk - 0x30) as u8).to_string(),
        _ if (0x41..=0x5A).contains(&vk) => char::from(b'a' + (vk - 0x41) as u8).to_string(),
        _ => "space".to_owned(),
    };
    let mut parts = Vec::new();
    if modifiers & 0x0002 != 0 {
        parts.push("ctrl");
    }
    if modifiers & 0x0001 != 0 {
        parts.push("alt");
    }
    if modifiers & 0x0004 != 0 {
        parts.push("shift");
    }
    if modifiers & 0x0008 != 0 {
        parts.push("cmd");
    }
    parts.push(&key);
    parts.join("+")
}

fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .map(ToOwned::to_owned)
}

fn first_usize(value: &Value, keys: &[&str]) -> Option<usize> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_u64))
        .and_then(|value| usize::try_from(value).ok())
}

fn copy_bool(value: &Value, keys: &[&str], target: &mut bool) {
    if let Some(value) = keys
        .iter()
        .find_map(|key| value.get(*key).and_then(Value::as_bool))
    {
        *target = value;
    }
}

fn import_snippets(path: &Path) -> Result<(Vec<AppSnippet>, usize), String> {
    let bytes = fs::read(path).map_err(|error| format!("cannot read Snippets: {error}"))?;
    if nesting_exceeds(&bytes, MAX_JSON_NESTING) {
        return Err(format!(
            "Snippets file nesting exceeds {MAX_JSON_NESTING} levels and was left untouched"
        ));
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Snippets file is corrupt and was left untouched: {error}"))?;
    let entries = value
        .get("snippets")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .ok_or_else(|| "Snippets file does not contain a snippet array".to_owned())?;
    let mut snippets = Vec::new();
    let mut skipped = 0usize;
    let mut aliases = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let alias = entry
            .get("alias")
            .or_else(|| entry.get("shortcut"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let body = entry
            .get("body")
            .or_else(|| entry.get("content"))
            .or_else(|| entry.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if alias.is_empty() || body.is_empty() || !aliases.insert(alias.clone()) {
            skipped += 1;
            continue;
        }
        snippets.push(AppSnippet {
            id: entry
                .get("id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("legacy-{index}")),
            alias,
            title: entry
                .get("title")
                .or_else(|| entry.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            body: body.to_owned(),
            pinned: entry
                .get("pinned")
                .or_else(|| entry.get("pinnedToHome"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            created_at: entry
                .get("created_at")
                .or_else(|| entry.get("createdAt"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
            updated_at: entry
                .get("updated_at")
                .or_else(|| entry.get("updatedAt"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
        });
    }
    Ok((snippets, skipped))
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&temporary, path)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn macos_defaults() -> Option<Value> {
    let output = std::process::Command::new("defaults")
        .args(["export", "io.github.surfire.lumen", "-"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_plist(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(target_os = "macos")]
fn parse_plist(xml: &str) -> Option<Value> {
    let mut object = serde_json::Map::new();
    let mut rest = xml;
    while let Some(key_start) = rest.find("<key>") {
        rest = &rest[key_start + 5..];
        let key_end = rest.find("</key>")?;
        let key = rest[..key_end].to_owned();
        rest = &rest[key_end + 6..];
        let value_start = rest.find('<')?;
        rest = &rest[value_start..];
        if let Some(after) = rest.strip_prefix("<string>") {
            let end = after.find("</string>")?;
            object.insert(key, Value::String(after[..end].to_owned()));
            rest = &after[end + 9..];
        } else if let Some(after) = rest.strip_prefix("<integer>") {
            let end = after.find("</integer>")?;
            let number = after[..end].parse::<u64>().ok()?;
            object.insert(key, Value::Number(number.into()));
            rest = &after[end + 10..];
        } else if rest.starts_with("<true/>") {
            object.insert(key, Value::Bool(true));
            rest = &rest[7..];
        } else if rest.starts_with("<false/>") {
            object.insert(key, Value::Bool(false));
            rest = &rest[8..];
        } else if rest.starts_with("<real>") {
            let after = &rest[6..];
            let end = after.find("</real>")?;
            if let Ok(number) = after[..end].parse::<f64>()
                && let Some(number) = serde_json::Number::from_f64(number)
            {
                object.insert(key, Value::Number(number));
            }
            rest = &after[end + 7..];
        } else {
            // Nested arrays/dicts are not part of the migrated scalar settings.
            let end = rest.find("</dict>").unwrap_or(rest.len());
            rest = &rest[end..];
        }
    }
    Some(Value::Object(object))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "lumen-x-settings-{}-{}-{name}",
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
    fn fresh_install_writes_versioned_defaults() {
        let root = temp_root("fresh");
        let paths = DataPaths::from_root(&root);
        let loaded = load_or_migrate(&paths).unwrap();
        assert!(loaded.created);
        assert_eq!(loaded.settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert!(paths.settings().is_file());
        assert_eq!(
            AppSettings::load(&paths.settings()).unwrap(),
            loaded.settings
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_windows_settings_are_migrated_without_deleting_the_source() {
        let root = temp_root("legacy");
        let paths = DataPaths::from_root(&root);
        let legacy = root.join("windows-settings.json");
        fs::write(
            &legacy,
            r#"{
                "locale": "ja",
                "theme_mode": "dark",
                "hotkey": {"modifiers": 1, "vk": 32},
                "maxResults": 77,
                "clipboard_enabled": true,
                "clipboard_limit": 50,
                "folder_aliases": {"docs": "/Users/me/Documents"},
                "quick_switch_folders": [{"name": "Work", "path": "/work", "pinned": true}]
            }"#,
        )
        .unwrap();
        let loaded = load_or_migrate(&paths).unwrap();
        assert!(loaded.report.imported_settings);
        assert_eq!(loaded.report.source.as_deref(), Some(legacy.as_path()));
        assert_eq!(loaded.settings.locale, "ja");
        assert_eq!(loaded.settings.theme_mode, ThemeMode::Dark);
        assert_eq!(loaded.settings.hotkey, "alt+space");
        assert_eq!(loaded.settings.max_results, 77);
        assert_eq!(loaded.settings.clipboard_limit, 50);
        assert_eq!(
            loaded.settings.folder_aliases.get("docs"),
            Some(&PathBuf::from("/Users/me/Documents"))
        );
        assert_eq!(loaded.settings.quick_switch_folders.len(), 1);
        assert!(legacy.is_file(), "legacy source must remain as rollback");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hotkey_objects_keep_modifiers_for_letters_and_digits() {
        assert_eq!(
            migrate_hotkey(&serde_json::json!({"modifiers": 0x0002 | 0x0004, "vk": 0x41})),
            "ctrl+shift+a"
        );
        assert_eq!(
            migrate_hotkey(&serde_json::json!({"modifiers": 0x0002, "vk": 0x37})),
            "ctrl+7"
        );
        assert_eq!(
            migrate_hotkey(&serde_json::json!({"modifiers": 0, "vk": 0x41})),
            "a"
        );
    }

    #[test]
    fn corrupt_new_settings_are_never_overwritten() {
        let root = temp_root("corrupt");
        let paths = DataPaths::from_root(&root);
        fs::write(paths.settings(), b"{ not json").unwrap();
        let before = fs::read(paths.settings()).unwrap();
        assert!(matches!(
            load_or_migrate(&paths),
            Err(SettingsError::Corrupt { .. })
        ));
        assert_eq!(fs::read(paths.settings()).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deeply_nested_settings_are_rejected_without_being_rewritten() {
        let root = temp_root("deep");
        let paths = DataPaths::from_root(&root);
        let depth = MAX_JSON_NESTING + 1;
        let mut text = String::new();
        text.push_str("{\"padding\":");
        for _ in 0..depth {
            text.push('[');
        }
        for _ in 0..depth {
            text.push(']');
        }
        text.push('}');
        fs::write(paths.settings(), &text).unwrap();
        let before = fs::read(paths.settings()).unwrap();
        assert!(matches!(
            load_or_migrate(&paths),
            Err(SettingsError::Corrupt { .. })
        ));
        assert_eq!(fs::read(paths.settings()).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn snippets_are_imported_once_and_duplicate_aliases_are_skipped() {
        let root = temp_root("snippets");
        let paths = DataPaths::from_root(&root);
        fs::create_dir_all(paths.legacy_snippets().parent().unwrap()).unwrap();
        fs::write(
            paths.legacy_snippets(),
            r#"{"snippets":[
                {"id":"1","alias":"sig","title":"Signature","body":"Best,","pinned":true},
                {"id":"2","alias":"SIG","body":"duplicate"},
                {"id":"3","alias":"","body":"missing alias"}
            ]}"#,
        )
        .unwrap();
        let loaded = load_or_migrate(&paths).unwrap();
        assert_eq!(loaded.report.imported_snippets, 1);
        assert_eq!(loaded.report.skipped_snippets, 2);
        assert_eq!(loaded.settings.snippets[0].alias, "sig");
        assert!(paths.legacy_snippets().is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validation_reports_real_boundaries() {
        let mut settings = AppSettings {
            clipboard_limit: 2,
            max_results: 0,
            locale: "xx".into(),
            ..AppSettings::default()
        };
        settings.snippets.push(AppSnippet {
            alias: "dup".into(),
            body: "a".into(),
            ..AppSnippet::default()
        });
        settings.snippets.push(AppSnippet {
            alias: "DUP".into(),
            body: "b".into(),
            ..AppSnippet::default()
        });
        let fields: Vec<_> = settings
            .validate()
            .into_iter()
            .map(|issue| issue.field)
            .collect();
        assert!(fields.contains(&"clipboard_limit"));
        assert!(fields.contains(&"max_results"));
        assert!(fields.contains(&"locale"));
        assert!(fields.contains(&"snippets"));
    }
}
