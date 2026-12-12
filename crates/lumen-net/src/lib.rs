//! Unified pure-std HTTP/1.1 loopback keep-alive transport, provider endpoint
//! normalization, and RFC 8895 / LLM SSE streaming parser for Lumen.

pub mod endpoint;
pub mod loopback;
pub mod sse;
pub mod transport;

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

pub use endpoint::{
    MAX_API_KEY_BYTES, MAX_MODEL_ID_BYTES, MAX_URL_BYTES, ParsedLoopback, ProviderApiFormat,
    is_loopback_base_url, normalize_models_endpoint, normalize_provider_endpoint,
    parse_loopback_http, validate_api_key, validate_model_id,
};
pub use loopback::{LoopbackHttpPool, ResponseLimits};
pub use sse::{
    MAX_SSE_EVENT_BYTES, MAX_SSE_LINE_BYTES, ProviderSseEvent, SseFrame, SseParser, StreamFormat,
    StreamSniffer, ThinkDelta, ThinkTagSplitter, decode_anthropic_sse_frame,
    decode_openai_sse_frame, sanitize_error_body,
};
pub use transport::{
    DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_REQUEST_TIMEOUT_SECS, HttpMethod, HttpResponse,
    HttpStreamOutcome, HttpStreamRequest, HttpTransport, HybridHttpTransport,
};
