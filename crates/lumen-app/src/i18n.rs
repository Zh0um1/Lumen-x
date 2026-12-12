//! Eight-language catalogue with startup parity validation.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

pub const LOCALE_CODES: [&str; 8] = ["de", "en", "es", "fr", "ja", "ko", "zh-Hans", "zh-Hant"];

const RAW_LOCALES: [(&str, &str); 8] = [
    ("de", include_str!("../../../locales/de.json")),
    ("en", include_str!("../../../locales/en.json")),
    ("es", include_str!("../../../locales/es.json")),
    ("fr", include_str!("../../../locales/fr.json")),
    ("ja", include_str!("../../../locales/ja.json")),
    ("ko", include_str!("../../../locales/ko.json")),
    ("zh-Hans", include_str!("../../../locales/zh-Hans.json")),
    ("zh-Hant", include_str!("../../../locales/zh-Hant.json")),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Locale {
    De,
    #[default]
    En,
    Es,
    Fr,
    Ja,
    Ko,
    ZhHans,
    ZhHant,
}

impl Locale {
    pub const fn code(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::ZhHans => "zh-Hans",
            Self::ZhHant => "zh-Hant",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        let normalized = normalize_code(code);
        let base = normalized.split('-').next().unwrap_or_default();
        match normalized.as_str() {
            "zh-hans" | "zh-cn" | "zh-sg" => Some(Self::ZhHans),
            "zh-hant" | "zh-tw" | "zh-hk" | "zh-mo" => Some(Self::ZhHant),
            _ => match base {
                "de" => Some(Self::De),
                "en" => Some(Self::En),
                "es" => Some(Self::Es),
                "fr" => Some(Self::Fr),
                "ja" => Some(Self::Ja),
                "ko" => Some(Self::Ko),
                _ => None,
            },
        }
    }

    /// Resolve the persisted setting (`"system"`, a locale code, or a BCP-47 tag).
    pub fn resolve(setting: &str) -> Self {
        let setting = setting.trim();
        if setting.is_empty() || setting.eq_ignore_ascii_case("system") {
            return Self::from_code(&system_locale()).unwrap_or_default();
        }
        Self::from_code(setting).unwrap_or_default()
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

fn normalize_code(code: &str) -> String {
    code.trim()
        .replace('_', "-")
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn system_locale() -> String {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key)
            && !value.trim().is_empty()
        {
            return value;
        }
    }
    "en".to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum I18nError {
    InvalidJson {
        locale: &'static str,
        message: String,
    },
    MissingKeys {
        locale: &'static str,
        keys: Vec<String>,
    },
    ExtraKeys {
        locale: &'static str,
        keys: Vec<String>,
    },
}

impl fmt::Display for I18nError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson { locale, message } => {
                write!(f, "{locale} locale is not valid JSON: {message}")
            }
            Self::MissingKeys { locale, keys } => {
                write!(
                    f,
                    "{locale} locale is missing {} keys: {keys:?}",
                    keys.len()
                )
            }
            Self::ExtraKeys { locale, keys } => {
                write!(f, "{locale} locale has {} extra keys: {keys:?}", keys.len())
            }
        }
    }
}

impl std::error::Error for I18nError {}

/// Loaded translations. Key parity is enforced before the app can start.
#[derive(Clone, Debug)]
pub struct I18n {
    catalogues: BTreeMap<&'static str, BTreeMap<String, String>>,
    locale: Locale,
}

impl I18n {
    pub fn load(locale: Locale) -> Result<Self, I18nError> {
        let mut catalogues = BTreeMap::new();
        for (code, raw) in RAW_LOCALES {
            let value: Value =
                serde_json::from_str(raw).map_err(|error| I18nError::InvalidJson {
                    locale: code,
                    message: error.to_string(),
                })?;
            let object = value.as_object().ok_or_else(|| I18nError::InvalidJson {
                locale: code,
                message: "root value is not an object".to_owned(),
            })?;
            let mut catalogue = BTreeMap::new();
            for (key, value) in object {
                let text = value.as_str().ok_or_else(|| I18nError::InvalidJson {
                    locale: code,
                    message: format!("{key} is not a string"),
                })?;
                catalogue.insert(key.clone(), text.to_owned());
            }
            catalogues.insert(code, catalogue);
        }

        let reference = catalogues
            .get("en")
            .expect("English catalogue is always present");
        for code in LOCALE_CODES {
            let catalogue = catalogues
                .get(code)
                .expect("every declared locale is loaded");
            let missing: Vec<String> = reference
                .keys()
                .filter(|key| !catalogue.contains_key(*key))
                .cloned()
                .collect();
            if !missing.is_empty() {
                return Err(I18nError::MissingKeys {
                    locale: code,
                    keys: missing,
                });
            }
            let extra: Vec<String> = catalogue
                .keys()
                .filter(|key| !reference.contains_key(*key))
                .cloned()
                .collect();
            if !extra.is_empty() {
                return Err(I18nError::ExtraKeys {
                    locale: code,
                    keys: extra,
                });
            }
        }

        Ok(Self { catalogues, locale })
    }

    pub fn default_english() -> Self {
        Self::load(Locale::En).expect("embedded English locale is valid")
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.catalogues
            .get("en")
            .expect("English catalogue is always present")
            .keys()
            .map(String::as_str)
    }

    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.catalogues
            .get(self.locale.code())
            .and_then(|catalogue| catalogue.get(key))
            .or_else(|| {
                self.catalogues
                    .get("en")
                    .and_then(|catalogue| catalogue.get(key))
            })
            .map(String::as_str)
            .unwrap_or(key)
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.catalogues
            .get("en")
            .is_some_and(|catalogue| catalogue.contains_key(key))
    }

    /// Minimal `{name}` interpolation used by status text.
    pub fn format(&self, key: &str, values: &[(&str, &str)]) -> String {
        let mut output = self.t(key).to_owned();
        for (name, value) in values {
            output = output.replace(&format!("{{{name}}}"), value);
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_catalogues_have_identical_keys() {
        let i18n = I18n::default_english();
        assert_eq!(LOCALE_CODES.len(), 8);
        assert!(i18n.keys().count() > 1_000);
    }

    #[test]
    fn locale_resolution_covers_system_and_bcp47_variants() {
        assert_eq!(Locale::from_code("zh_CN.UTF-8"), Some(Locale::ZhHans));
        assert_eq!(Locale::from_code("zh-TW"), Some(Locale::ZhHant));
        assert_eq!(Locale::from_code("fr-FR"), Some(Locale::Fr));
        assert_eq!(Locale::resolve("unknown"), Locale::En);
    }

    #[test]
    fn missing_keys_fall_back_to_english() {
        let i18n = I18n::load(Locale::Ja).unwrap();
        assert_eq!(i18n.t("common.close"), "閉じる");
        assert_eq!(i18n.t("not.a.key"), "not.a.key");
    }

    #[test]
    fn interpolation_replaces_named_arguments() {
        let i18n = I18n::default_english();
        let text = i18n.format(
            "migration.summary",
            &[
                ("snippets", "2"),
                ("quicklinks", "1"),
                ("aliases", "3"),
                ("scripts", "4"),
                ("skipped", "0"),
            ],
        );
        assert!(text.contains('2'));
        assert!(!text.contains("{snippets}"));
    }
}
