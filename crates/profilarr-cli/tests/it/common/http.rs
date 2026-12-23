//! A loopback listener that answers one HTTP request with a fixed response,
//! for the few checks that need what only HTTP carries: request headers, the
//! first-run setup redirect, and the configuration path from the process
//! environment to a real client.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread::JoinHandle;

/// One answered request: the base URL to point the CLI at, and the request
/// head once it arrives.
pub(crate) struct OneShot {
    address: SocketAddr,
    served: JoinHandle<String>,
}

impl OneShot {
    /// Listens on a free loopback port and answers the first request with
    /// `status` (such as `"200 OK"`), `headers` and the JSON `body`.
    #[expect(clippy::unwrap_used, reason = "test setup must bind a loopback port")]
    pub(crate) fn answer(status: &str, headers: &[(&str, &str)], body: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in headers {
            response.extend([name, ": ", value, "\r\n"]);
        }
        response.push_str("\r\n");
        response.push_str(body);
        let served = std::thread::spawn(move || serve(&listener, response.as_bytes()));
        Self { address, served }
    }

    /// The base URL of the listener.
    pub(crate) fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// The head of the request answered, lower-cased, or an empty string
    /// when none arrived.
    #[expect(
        clippy::unwrap_used,
        reason = "a panic in the serving thread is a broken test"
    )]
    pub(crate) fn request(self) -> String {
        // Unblocks the listener when the CLI never connected; otherwise it
        // stays queued and is never read.
        drop(TcpStream::connect(self.address));
        self.served.join().unwrap()
    }
}

/// Reads one request head from the first connection and writes `response`.
fn serve(listener: &TcpListener, response: &[u8]) -> String {
    let Ok((stream, _)) = listener.accept() else {
        return String::new();
    };
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    while reader.read_line(&mut head).is_ok_and(|read| read > 2) {}
    if reader.into_inner().write_all(response).is_err() {
        return String::new();
    }
    head.to_ascii_lowercase()
}
