//! Single-source-of-truth cross-platform launcher domain engines for Lumen.
//!
//! Zero UI dependencies, serde-ready, preserving formal invariants
//! `INV-71`, `INV-72`, `INV-73`, `INV-74`, and `INV-75`.

pub mod ai_tools;
pub mod bookmarks;
pub mod calc;
pub mod crypto;
pub mod frecency;
pub mod search_fusion;
pub mod snippets;
pub mod update_envelope;
pub mod window_layout;

pub(crate) const MAX_JSON_NESTING: usize = 128;

/// Bounds `{`/`[` nesting outside strings before recursive JSON deserialization.
pub(crate) fn json_nesting_exceeds(bytes: &[u8], max: usize) -> bool {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &byte in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max {
                    return true;
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}
