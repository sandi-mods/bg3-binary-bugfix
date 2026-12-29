//! Sends a report to the server.

use crate::win::{self, wide, Handle};
use std::ptr::null;

const SERVER: Server = Server { host: "reports.binary-bugfix.robertsandiford.co.uk", port: 443, is_encrypted: true };
const PATH: &str = "/v1/reports";
const HEADERS: &str = "Content-Type: text/plain; charset=utf-8\r\n";
const TIMEOUT_MS: i32 = 15_000;
const LONGEST_ANSWER: usize = 4096;

struct Server {
    host: &'static str,
    port: u16,
    is_encrypted: bool,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// `number` identifies the report to us. `fixed_in` is the version that no longer has this crash.
    Stored { number: Option<String>, fixed_in: Option<String> },
    TooManyReports,
    Failed(String),
}

pub fn send(report: &str) -> Outcome {
    // A development build can use a server on this computer.
    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("BINARY_BUGFIX_LOCAL_SERVER_PORT").ok().and_then(|port| port.parse().ok()) {
        return send_to(&Server { host: "127.0.0.1", port, is_encrypted: false }, report);
    }
    send_to(&SERVER, report)
}

fn send_to(server: &Server, report: &str) -> Outcome {
    match post(server, report) {
        Ok((status, answer)) => outcome(status, &answer),
        Err(code) => Outcome::Failed(format!("the server could not be reached, error {code}")),
    }
}

/// nginx can answer with a page of its own, so the status decides.
fn outcome(status: u32, answer: &str) -> Outcome {
    match status {
        200 => Outcome::Stored { number: json_text(answer, "report"), fixed_in: json_text(answer, "fixed_in") },
        429 => Outcome::TooManyReports,
        _ => Outcome::Failed(format!("the server answered {status}")),
    }
}

/// A text value that is safe to show: a few letters, digits, dots and hyphens.
fn json_text(json: &str, key: &str) -> Option<String> {
    let (_, after_key) = json.split_once(&format!("\"{key}\""))?;
    let value = after_key.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let (value, _) = value.split_once('"')?;
    let is_plain = value.chars().all(|letter| letter.is_ascii_alphanumeric() || ".-_".contains(letter));
    (is_plain && (1..=40).contains(&value.len())).then(|| value.to_owned())
}

/// Closes its WinHTTP handle at the end.
struct Internet(Handle);

impl Internet {
    /// Err has the Windows error code.
    fn new(handle: Handle) -> Result<Self, u32> {
        if handle.is_null() { Err(last_error()) } else { Ok(Self(handle)) }
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        unsafe { win::WinHttpCloseHandle(self.0) };
    }
}

fn last_error() -> u32 {
    unsafe { win::GetLastError() }
}

fn check(ok: i32) -> Result<(), u32> {
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

fn post(server: &Server, report: &str) -> Result<(u32, String), u32> {
    let security = if server.is_encrypted { win::WINHTTP_FLAG_SECURE } else { 0 };
    let (host, path, headers) = (wide(server.host), wide(PATH), wide(HEADERS));
    let size = report.len() as u32;
    unsafe {
        let session = Internet::new(win::WinHttpOpen(wide("BinaryBugfixReporter").as_ptr(), win::WINHTTP_AUTOMATIC_PROXY, null(), null(), 0))?;
        check(win::WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS))?;
        let connection = Internet::new(win::WinHttpConnect(session.0, host.as_ptr(), server.port, 0))?;
        let request = win::WinHttpOpenRequest(connection.0, wide("POST").as_ptr(), path.as_ptr(), null(), null(), null(), security);
        let request = Internet::new(request)?;
        check(win::WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, report.as_ptr().cast(), size, size, 0))?;
        check(win::WinHttpReceiveResponse(request.0, null()))?;

        let mut status = 0u32;
        let mut status_size = 4;
        let query = win::WINHTTP_QUERY_STATUS_CODE | win::WINHTTP_QUERY_FLAG_NUMBER;
        check(win::WinHttpQueryHeaders(request.0, query, null(), (&raw mut status).cast(), &mut status_size, null()))?;
        Ok((status, read_answer(&request)))
    }
}

/// What has arrived counts, even if the connection breaks: the status is known by then.
unsafe fn read_answer(request: &Internet) -> String {
    let mut answer = Vec::new();
    let mut part = [0u8; 1024];
    while answer.len() < LONGEST_ANSWER {
        let mut read = 0;
        let ok = win::WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read);
        if ok == 0 || read == 0 {
            break;
        }
        answer.extend(&part[..read as usize]);
    }
    String::from_utf8_lossy(&answer).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Answers one request. Returns its text.
    fn answer_once(answer: &'static str) -> (Server, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut part = [0; 4096];
            while !request.ends_with(b"end of report\n") {
                let read = connection.read(&mut part).unwrap();
                request.extend(&part[..read]);
            }
            connection.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (Server { host: "127.0.0.1", port, is_encrypted: false }, thread)
    }

    #[test]
    fn a_report_is_posted_and_its_number_comes_back() {
        let (server, request) = answer_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 41\r\n\r\n{\"report\": \"k3f9\",  \"fixed_in\": \"0.1.3\" }",
        );
        let outcome = send_to(&server, "first line\nd\u{e9}j\u{e0} vu\nend of report\n");
        let request = request.join().unwrap();
        assert!(request.starts_with("POST /v1/reports HTTP/1.1\r\n"), "{request}");
        assert!(request.contains("Content-Type: text/plain; charset=utf-8\r\n"), "{request}");
        assert!(request.ends_with("\r\n\r\nfirst line\nd\u{e9}j\u{e0} vu\nend of report\n"), "{request}");
        assert_eq!(outcome, Outcome::Stored { number: Some("k3f9".to_owned()), fixed_in: Some("0.1.3".to_owned()) });
    }

    #[test]
    fn a_page_from_nginx_is_a_failure() {
        let (server, request) = answer_once("HTTP/1.1 413 Too Large\r\nContent-Length: 6\r\n\r\n<html>");
        assert_eq!(send_to(&server, "end of report\n"), Outcome::Failed("the server answered 413".to_owned()));
        request.join().unwrap();
    }

    #[test]
    fn no_server_is_a_failure() {
        let closed_port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let outcome = send_to(&Server { host: "127.0.0.1", port: closed_port, is_encrypted: false }, "report");
        assert!(matches!(outcome, Outcome::Failed(reason) if reason.contains("could not be reached")));
    }

    #[test]
    fn the_status_decides() {
        assert_eq!(outcome(429, ""), Outcome::TooManyReports);
        assert_eq!(outcome(200, "<html>"), Outcome::Stored { number: None, fixed_in: None });
        assert!(matches!(outcome(503, r#"{"report": "k3f9"}"#), Outcome::Failed(_)));
    }

    #[test]
    fn only_short_plain_values_are_shown() {
        assert_eq!(json_text(r#"{"fixed_in":"0.1.3"}"#, "fixed_in"), Some("0.1.3".to_owned()));
        assert_eq!(json_text(r#"{"fixed_in": null}"#, "fixed_in"), None);
        assert_eq!(json_text(r#"{"fixed_in": "see http://example.com"}"#, "fixed_in"), None);
        assert_eq!(json_text(&format!(r#"{{"report": "{}"}}"#, "x".repeat(41)), "report"), None);
    }
}
