//! Bounded JSON nesting checks for untrusted local inputs.

/// Maximum nesting accepted before recursive deserialization.
pub const MAX_JSON_NESTING: usize = 128;

/// Counts `{`/`[` nesting outside strings. Closing tokens only decrement so a
/// malformed document cannot underflow; rejection is intentionally coarse.
pub(crate) fn nesting_exceeds(bytes: &[u8], max: usize) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_counts_only_structural_tokens() {
        assert!(!nesting_exceeds(br#"{"a":[1,2]}"#, 4));
        assert!(nesting_exceeds(br#"{"a":[[[[1]]]]}"#, 4));
        assert!(!nesting_exceeds(br#"{"a":"[[[[[["}"#, 1));
        assert!(!nesting_exceeds(br#"{"a":"\\\"[[[]"}"#, 1));
    }
}
