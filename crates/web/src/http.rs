//! As much of HTTP as browsers need: one request for each connection.

use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::time::{Duration, Instant};

const LONGEST_HEAD: usize = 32 * 1024;
const MOST_HEADERS: usize = 64;
/// A browser that sends or takes nothing for so long does not get an answer.
const PATIENCE: Duration = Duration::from_secs(20);
/// Nobody may keep others out with a request that never ends.
const LONGEST_FOR_HEAD: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug)]
pub struct Request {
    pub method: Method,
    /// Without what follows a `?`.
    pub path: String,
    headers: Vec<(String, String)>,
    /// What was read after the head.
    pub rest: Vec<u8>,
}

/// Which page a request comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// Our own, or a program, which does not say.
    Here,
    /// A file, or a page of another computer at home.
    Nearby,
    /// Any page of the internet, which could act without the user knowing.
    Far,
}

impl Request {
    pub fn read(stream: &mut TcpStream) -> io::Result<Self> {
        stream.set_write_timeout(Some(PATIENCE))?;
        let end = Instant::now() + LONGEST_FOR_HEAD;
        let mut read = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            // No time at all would mean to wait for ever.
            stream.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let mut part = [0; 4096];
            let length = stream.read(&mut part)?;
            if length == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            read.extend_from_slice(&part[..length]);
            if let Some(request) = Self::parse(&read)? {
                stream.set_read_timeout(Some(PATIENCE))?;
                return Ok(request);
            }
            if read.len() > LONGEST_HEAD {
                return Err(invalid("the head of the request is too long"));
            }
        }
    }

    /// `None` if more has to be read.
    fn parse(read: &[u8]) -> io::Result<Option<Self>> {
        let mut headers = [httparse::EMPTY_HEADER; MOST_HEADERS];
        let mut head = httparse::Request::new(&mut headers);
        let status = head.parse(read).map_err(|error| invalid(&error.to_string()))?;
        let httparse::Status::Complete(length) = status else { return Ok(None) };
        let method = match head.method {
            Some("GET") => Method::Get,
            Some("POST") => Method::Post,
            _ => return Err(invalid("this method is not supported")),
        };
        let path = head.path.unwrap_or_default().split(['?', '#']).next().unwrap_or_default();
        let header = |header: &httparse::Header| {
            (header.name.to_ascii_lowercase(), String::from_utf8_lossy(header.value).into_owned())
        };
        let headers = head.headers.iter().map(header).collect();
        let rest = read[length..].to_vec();
        Ok(Some(Self { method, path: path.into(), headers, rest }))
    }

    /// `name` is in lower case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str())
    }

    /// The body of a request that is not longer than `most`.
    pub fn body(&mut self, stream: &mut TcpStream, most: usize) -> io::Result<Vec<u8>> {
        let length = self.header("content-length").and_then(|length| length.parse().ok());
        let length: usize = length.ok_or_else(|| invalid("the length is missing"))?;
        if length > most {
            return Err(invalid("the file is too large"));
        }
        let mut body = std::mem::take(&mut self.rest);
        body.truncate(length);
        let left = (length - body.len()) as u64;
        stream.take(left).read_to_end(&mut body)?;
        if body.len() < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(body)
    }

    /// Whether the browser asked for this computer by a name that only works at home. A page of the internet
    /// can give its own name the address of this computer, and would then count as ours.
    pub fn is_for_this_computer(&self) -> bool {
        self.header("host").is_none_or(|host| is_near(name_of(host)))
    }

    pub fn from(&self) -> From {
        let Some(origin) = self.header("origin") else { return From::Here };
        if origin == "null" {
            return From::Nearby;
        }
        let Some((_, page)) = origin.split_once("://") else { return From::Far };
        if self.header("host") == Some(page) {
            From::Here
        } else if is_private(name_of(page)) {
            From::Nearby
        } else {
            From::Far
        }
    }
}

/// A host without its port.
fn name_of(host: &str) -> &str {
    if let Some(address) = host.strip_prefix('[') {
        return address.split(']').next().unwrap_or_default();
    }
    host.split(':').next().unwrap_or_default()
}

fn is_near(name: &str) -> bool {
    const AT_HOME: &[&str] =
        &[".local", ".lan", ".home", ".internal", ".home.arpa", ".fritz.box", ".localhost"];
    let name = name.to_ascii_lowercase();
    name.parse::<IpAddr>().is_ok()
        || !name.contains('.')
        || AT_HOME.iter().any(|ending| name.ends_with(ending))
}

fn is_private(name: &str) -> bool {
    match name.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            address.is_loopback() || address.is_private() || address.is_link_local()
        }
        Ok(IpAddr::V6(address)) => address.is_loopback() || address.is_unique_local(),
        Err(_) => is_near(name),
    }
}

fn invalid(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text)
}

pub struct Response<'a> {
    pub status: &'static str,
    pub kind: &'static str,
    /// Further lines of the head, each with its end.
    pub headers: &'a str,
    pub body: &'a [u8],
}

impl Response<'_> {
    pub fn write(&self, stream: &mut TcpStream) -> io::Result<()> {
        let Self { status, kind, headers, body } = self;
        let length = body.len();
        // No other page may show ours in a frame, where a click could be led astray.
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n{headers}\
             X-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\n\
             Cache-Control: no-cache\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(headers: &str) -> Request {
        let text = format!("GET /config?x=1 HTTP/1.1\r\n{headers}\r\nrest");
        Request::parse(text.as_bytes()).unwrap().unwrap()
    }

    #[test]
    fn reads_a_request() {
        let request = request("Host: desk:9999\r\nX-A: b\r\n");
        assert_eq!((request.method, request.path.as_str()), (Method::Get, "/config"));
        assert_eq!((request.header("x-a"), request.rest.as_slice()), (Some("b"), &b"rest"[..]));
        assert!(Request::parse(b"GET / HTTP/1.1\r\nHost: a").unwrap().is_none());
        assert!(Request::parse(b"DELETE / HTTP/1.1\r\n\r\n").is_err());
        assert!(Request::parse(b"\0\r\n\r\n").is_err());
    }

    #[test]
    fn tells_our_pages_from_those_of_the_internet() {
        for (host, origin, from) in [
            ("192.168.1.5:9999", "http://192.168.1.5:9999", From::Here),
            ("192.168.1.5:9999", "http://192.168.1.7", From::Nearby),
            ("desk:9999", "null", From::Nearby),
            ("localhost:9999", "http://localhost:8000", From::Nearby),
            ("localhost:9999", "https://example.org", From::Far),
            ("localhost:9999", "http://8.8.8.8", From::Far),
            ("localhost:9999", "nonsense", From::Far),
        ] {
            let request = request(&format!("Host: {host}\r\nOrigin: {origin}\r\n"));
            assert_eq!(request.from(), from, "{origin} at {host}");
        }
        assert_eq!(request("").from(), From::Here);
    }

    #[test]
    fn only_answers_to_names_of_this_computer() {
        for (host, is_ours) in [
            ("127.0.0.1:9999", true),
            ("[::1]:9999", true),
            ("desk.fritz.box:9999", true),
            ("Desk.local", true),
            ("example.org:9999", false),
        ] {
            let request = request(&format!("Host: {host}\r\n"));
            assert_eq!(request.is_for_this_computer(), is_ours, "{host}");
        }
    }
}
