use crate::error::{PlatformError, PlatformResult};
use crate::traits::{HttpResponse, HttpService};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Minimal HTTP/1.1 client restricted to loopback endpoints.
///
/// Remote provider traffic must go through the platform TLS stack instead of
/// this std-only transport.
#[derive(Clone, Debug, Default)]
pub struct LoopbackHttp;

impl LoopbackHttp {
    pub fn new() -> Self {
        Self
    }

    fn request(
        &mut self,
        method: &str,
        url: &str,
        body: Option<(&str, &[u8])>,
    ) -> PlatformResult<HttpResponse> {
        if url.bytes().any(|byte| matches!(byte, b'\r' | b'\n')) {
            return Err(PlatformError::Denied(
                "HTTP URL must not contain line breaks".to_owned(),
            ));
        }
        let parsed = ParsedUrl::parse(url)?;
        if !parsed.is_loopback() {
            return Err(PlatformError::Denied(
                "remote HTTP is only allowed through the native TLS transport".to_owned(),
            ));
        }
        let address = resolve(&parsed.host, parsed.port)?;
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut request = format!(
            "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: */*\r\n",
            parsed.path_and_query,
            parsed.host_header()
        );
        if let Some((content_type, body)) = body {
            request.push_str(&format!(
                "Content-Type: {content_type}\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes())?;
        if let Some((_, body)) = body {
            stream.write_all(body)?;
        }
        stream.flush()?;

        let mut response = Vec::new();
        stream.read_to_end(&mut response)?;
        parse_response(&response)
    }
}

impl HttpService for LoopbackHttp {
    fn get(&mut self, url: &str) -> PlatformResult<HttpResponse> {
        self.request("GET", url, None)
    }

    fn post_json(&mut self, url: &str, body: &[u8]) -> PlatformResult<HttpResponse> {
        self.request("POST", url, Some(("application/json", body)))
    }

    fn backend_name(&self) -> &'static str {
        "loopback"
    }
}

#[derive(Clone, Debug)]
struct ParsedUrl {
    host: String,
    port: u16,
    path_and_query: String,
}

impl ParsedUrl {
    fn parse(url: &str) -> PlatformResult<Self> {
        let rest = url
            .strip_prefix("http://")
            .ok_or(PlatformError::Unsupported("non-http URL"))?;
        let (authority, path_and_query) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (
                host,
                port.parse::<u16>()
                    .map_err(|_| PlatformError::message("invalid HTTP port"))?,
            ),
            _ => (authority, 80),
        };
        if host.is_empty() {
            return Err(PlatformError::message("HTTP URL has no host"));
        }
        Ok(Self {
            host: host.to_owned(),
            port,
            path_and_query: path_and_query.to_owned(),
        })
    }

    fn host_header(&self) -> String {
        if self.port == 80 {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn is_loopback(&self) -> bool {
        self.host.eq_ignore_ascii_case("localhost")
            || self
                .host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    }
}

fn resolve(host: &str, port: u16) -> PlatformResult<SocketAddr> {
    let mut addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| PlatformError::message(format!("cannot resolve {host}: {error}")))?;
    addresses
        .next()
        .ok_or_else(|| PlatformError::message(format!("{host} resolved to no addresses")))
}

fn parse_response(response: &[u8]) -> PlatformResult<HttpResponse> {
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| PlatformError::message("HTTP response has no header terminator"))?;
    let header_text = std::str::from_utf8(&response[..split])
        .map_err(|_| PlatformError::message("HTTP headers are not UTF-8"))?;
    let mut lines = header_text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| PlatformError::message("HTTP response has no status line"))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| PlatformError::message("HTTP status line is malformed"))?
        .parse::<u16>()
        .map_err(|_| PlatformError::message("HTTP status code is malformed"))?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let mut body = response[split + 4..].to_vec();
    let chunked = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding") && value.eq_ignore_ascii_case("chunked")
    });
    if chunked {
        body = decode_chunked(&body)?;
    }
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn decode_chunked(input: &[u8]) -> PlatformResult<Vec<u8>> {
    let mut output = Vec::new();
    let mut rest = input;
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| PlatformError::message("truncated chunk header"))?;
        let size_text = std::str::from_utf8(&rest[..line_end])
            .map_err(|_| PlatformError::message("chunk size is not ASCII"))?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| PlatformError::message("invalid chunk size"))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok(output);
        }
        if rest.len() < size + 2 {
            return Err(PlatformError::message("truncated chunk body"));
        }
        output.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_parser_only_accepts_loopback_http() {
        assert!(
            ParsedUrl::parse("http://127.0.0.1:11434/v1")
                .unwrap()
                .is_loopback()
        );
        assert!(
            ParsedUrl::parse("http://localhost/v1")
                .unwrap()
                .is_loopback()
        );
        assert!(
            !ParsedUrl::parse("http://example.com/v1")
                .unwrap()
                .is_loopback()
        );
        assert!(ParsedUrl::parse("https://127.0.0.1/v1").is_err());
    }

    #[test]
    fn request_urls_cannot_inject_headers() {
        let mut http = LoopbackHttp::new();
        let error = http
            .get("http://127.0.0.1:1/\r\nX-Injected: yes")
            .unwrap_err();
        assert!(matches!(error, PlatformError::Denied(_)));
    }

    #[test]
    fn chunked_decoder_handles_hex_sizes() {
        assert_eq!(
            decode_chunked(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n").unwrap(),
            b"Wikipedia"
        );
    }

    #[test]
    fn response_parser_extracts_status_headers_and_body() {
        let response =
            parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-A: b\r\n\r\nhi").unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.header("x-a"), Some("b"));
        assert_eq!(response.body, b"hi");
    }
}
