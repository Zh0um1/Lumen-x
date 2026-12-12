//! Typed non-file results (calculator and snippets) fused ahead of file hits.

use crate::settings::AppSettings;
use lumen_core::{Availability, Hit, HitKind};

const INSTANT_ID_NAMESPACE: u64 = 1 << 63;

/// Returns deterministic instant-answer hits for `query`.
///
/// Calculator results rank above snippets, which rank above ordinary file
/// hits. Both kinds are passive: they never touch the filesystem or network.
pub fn instant_hits(query: &str, settings: &AppSettings) -> Vec<Hit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }

    let mut hits = Vec::new();
    if let Some(result) = lumen_domain::calc::evaluate(query) {
        hits.push(Hit {
            id: stable_id("calc", query),
            path: None,
            display: result.display,
            subtitle: Some(query.to_owned()),
            kind: HitKind::Calculator,
            score: 10_000.0,
            matched_by: "calculator".to_owned(),
            snippet: result.detail,
            pdf_page: None,
            availability: Availability::Verified,
        });
    }

    let lower = query.to_lowercase();
    for snippet in &settings.snippets {
        let alias = snippet.alias.trim().to_lowercase();
        let title = snippet.title.trim().to_lowercase();
        let body = snippet.body.to_lowercase();
        let (score, matched_by) = if alias == lower {
            (9_000.0, "snippet-alias")
        } else if alias.starts_with(&lower) {
            (8_000.0, "snippet-alias")
        } else if title.contains(&lower) {
            (7_000.0, "snippet-title")
        } else if body.contains(&lower) {
            (6_000.0, "snippet-body")
        } else {
            continue;
        };
        let display = if snippet.title.trim().is_empty() {
            snippet.alias.clone()
        } else {
            snippet.title.clone()
        };
        let id_key = if snippet.id.trim().is_empty() {
            snippet.alias.as_str()
        } else {
            snippet.id.as_str()
        };
        hits.push(Hit {
            id: stable_id("snippet", id_key),
            path: None,
            display,
            subtitle: Some(format!("/{}", snippet.alias)),
            kind: HitKind::Snippet,
            score,
            matched_by: matched_by.to_owned(),
            snippet: Some(snippet.body.trim().chars().take(240).collect()),
            pdf_page: None,
            availability: Availability::Verified,
        });
    }

    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.display.cmp(&right.display))
    });
    hits
}

fn stable_id(namespace: &str, key: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in namespace.bytes().chain([0]).chain(key.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash | INSTANT_ID_NAMESPACE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSnippet;

    fn settings() -> AppSettings {
        let mut settings = AppSettings::default();
        settings.snippets.push(AppSnippet {
            id: "sig".to_owned(),
            alias: "sig".to_owned(),
            title: "Email signature".to_owned(),
            body: "Best regards, Lumen".to_owned(),
            pinned: true,
            created_at: 0,
            updated_at: 0,
        });
        settings
    }

    #[test]
    fn calculator_results_are_typed_and_rank_first() {
        let hits = instant_hits("2 + 2", &settings());
        assert_eq!(hits[0].kind, HitKind::Calculator);
        assert_eq!(hits[0].display, "4");
        assert!(hits[0].score > 9_000.0);
        assert!(hits[0].path.is_none());
    }

    #[test]
    fn snippets_match_alias_title_and_body() {
        let hits = instant_hits("sig", &settings());
        assert_eq!(hits[0].kind, HitKind::Snippet);
        assert_eq!(hits[0].matched_by, "snippet-alias");
        assert_eq!(hits[0].subtitle.as_deref(), Some("/sig"));
        assert_eq!(
            instant_hits("email", &settings())[0].matched_by,
            "snippet-title"
        );
        assert_eq!(
            instant_hits("regards", &settings())[0].matched_by,
            "snippet-body"
        );
    }

    #[test]
    fn ids_are_stable_and_namespaced() {
        let first = instant_hits("sig", &settings())[0].id;
        let second = instant_hits("sig", &settings())[0].id;
        assert_eq!(first, second);
        assert_ne!(first & INSTANT_ID_NAMESPACE, 0);
    }
}
