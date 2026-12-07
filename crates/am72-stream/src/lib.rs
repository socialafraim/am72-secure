//! In-memory HTTP server for video playback.
//!
//! Decrypted bytes stay in RAM; the player points its video surface at a
//! loopback URL that answers `Range` requests with 206, so seeking works
//! without ever writing a temporary file (ADR-0010).
//!
//! The server binds `127.0.0.1:0` (a random free port), serves one random path
//! and refuses everything else, and stops when the [`MemoryStream`] is dropped.

#![forbid(unsafe_code)]

use std::io::Cursor;
use std::sync::Arc;
use std::thread;

use am72_core::{Am72Error, Code};
use tiny_http::{Header, Method, Response, Server, StatusCode};

/// A running loopback server. Dropping it stops the server.
pub struct MemoryStream {
    url: String,
    server: Arc<Server>,
}

impl std::fmt::Debug for MemoryStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryStream").field("url", &self.url).finish_non_exhaustive()
    }
}

impl MemoryStream {
    /// The URL to hand to the video surface.
    pub fn url(&self) -> &str {
        &self.url
    }
}

impl Drop for MemoryStream {
    fn drop(&mut self) {
        // `unblock` makes the accept loop return, which ends the thread.
        self.server.unblock();
    }
}

/// Serve `data` over a loopback URL until the returned value is dropped.
pub fn serve(data: Arc<Vec<u8>>, mime: &'static str) -> Result<MemoryStream, Am72Error> {
    use rand::RngCore;

    let mut token = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut token);
    let path = format!("/{}/stream", hex(&token));

    let server = Server::http("127.0.0.1:0")
        .map_err(|_| Am72Error::error(Code::NotImplemented).with_detail("cannot bind loopback"))?;
    let port = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| {
            Am72Error::error(Code::NotImplemented).with_detail("loopback address is not an IP")
        })?
        .port();
    let url = format!("http://127.0.0.1:{port}{path}");

    let server = Arc::new(server);
    let worker = Arc::clone(&server);
    let expected = path.clone();
    thread::spawn(move || {
        for request in worker.incoming_requests() {
            if request.method() != &Method::Get || request.url() != expected {
                let _ = request.respond(Response::empty(StatusCode(403)));
                continue;
            }
            let total = data.len();
            let range = request
                .headers()
                .iter()
                .find(|h| h.field.equiv("Range"))
                .and_then(|h| parse_range(h.value.as_str(), total));

            if let Some((start, end)) = range {
                let slice = data[start..=end].to_vec();
                let chunk_len = slice.len();
                let mut response = Response::from_data(slice).with_status_code(StatusCode(206));
                for (name, value) in [
                    ("Content-Type", mime.to_string()),
                    ("Accept-Ranges", "bytes".to_string()),
                    ("Content-Range", format!("bytes {start}-{end}/{total}")),
                    ("Content-Length", chunk_len.to_string()),
                ] {
                    if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
                        response.add_header(header);
                    }
                }
                let _ = request.respond(response);
                continue;
            }

            let headers: Vec<Header> = [("Content-Type", mime), ("Accept-Ranges", "bytes")]
                .iter()
                .filter_map(|(name, value)| {
                    Header::from_bytes(name.as_bytes(), value.as_bytes()).ok()
                })
                .collect();
            let response = Response::new(
                StatusCode(200),
                headers,
                Cursor::new((*data).clone()),
                Some(total),
                None,
            );
            let _ = request.respond(response);
        }
    });

    Ok(MemoryStream { url, server })
}

/// Parse a single `Range` header against a total length.
///
/// Accepts `bytes=start-end`, `bytes=start-` and `bytes=-suffix`. Returns
/// `None` when the header is absent, malformed or unsatisfiable, which makes
/// the caller serve the whole body instead.
pub fn parse_range(header: &str, total: usize) -> Option<(usize, usize)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    // Only the first range of a multi-range request is honoured.
    let spec = spec.split(',').next()?.trim();
    let (start_raw, end_raw) = spec.split_once('-')?;
    let last = total - 1;

    if start_raw.is_empty() {
        let suffix: usize = end_raw.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, last));
    }

    let start: usize = start_raw.parse().ok()?;
    if start > last {
        return None;
    }
    let end = if end_raw.is_empty() { last } else { end_raw.parse::<usize>().ok()?.min(last) };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    #[test]
    fn range_parsing_covers_the_forms_a_player_sends() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=0-5000", 1000), Some((0, 999)));
        assert_eq!(parse_range("bytes=0-0", 1), Some((0, 0)));
        assert_eq!(parse_range("bytes=1000-", 1000), None);
        assert_eq!(parse_range("bytes=-0", 1000), None);
        assert_eq!(parse_range("bytes=99-50", 1000), None);
        assert_eq!(parse_range("items=0-10", 1000), None);
        assert_eq!(parse_range("bytes=0-10", 0), None);
    }

    fn request(url: &str, range: Option<&str>) -> Result<String, Box<dyn std::error::Error>> {
        let without_scheme = url.trim_start_matches("http://");
        let (authority, path) = without_scheme.split_once('/').ok_or("bad url")?;
        let mut stream = TcpStream::connect(authority)?;
        let mut head =
            format!("GET /{path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
        if let Some(range) = range {
            head.push_str(&format!("Range: {range}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        let mut body = String::new();
        stream.read_to_string(&mut body)?;
        Ok(body)
    }

    #[test]
    fn a_range_request_returns_206_with_the_right_slice() -> Result<(), Box<dyn std::error::Error>>
    {
        let data = Arc::new(b"0123456789".to_vec());
        let stream = serve(Arc::clone(&data), "video/mp4")?;
        let response = request(stream.url(), Some("bytes=2-5"))?;
        assert!(response.starts_with("HTTP/1.1 206"), "response was {response}");
        assert!(response.contains("Content-Range: bytes 2-5/10"), "response was {response}");
        assert!(response.ends_with("2345"), "response was {response}");
        Ok(())
    }

    #[test]
    fn a_plain_request_returns_the_whole_body() -> Result<(), Box<dyn std::error::Error>> {
        let data = Arc::new(b"abcdef".to_vec());
        let stream = serve(Arc::clone(&data), "video/mp4")?;
        let response = request(stream.url(), None)?;
        assert!(response.starts_with("HTTP/1.1 200"), "response was {response}");
        assert!(response.ends_with("abcdef"), "response was {response}");
        Ok(())
    }

    #[test]
    fn an_unknown_path_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let data = Arc::new(b"secret".to_vec());
        let stream = serve(Arc::clone(&data), "video/mp4")?;
        let mut url = stream.url().to_string();
        url.push_str("-other");
        let response = request(&url, None)?;
        assert!(response.starts_with("HTTP/1.1 403"), "response was {response}");
        Ok(())
    }
}
