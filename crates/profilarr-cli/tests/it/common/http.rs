//! A loopback listener that answers one HTTP request with a fixed response,
//! for the few checks that need what only HTTP carries: request headers, the
//! first-run setup redirect, and the configuration path from the process
//! environment to a real client.

#[cfg(unix)]
use std::io::Read;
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
        let response = response(status, headers, body);
        let served = std::thread::spawn(move || serve(&listener, response.as_bytes()));
        Self { address, served }
    }

    /// Listens on a free loopback port, answers the first request with the
    /// start of a longer body, and holds the connection open until the client
    /// hangs up.
    #[cfg(unix)]
    #[expect(clippy::unwrap_used, reason = "test setup must bind a loopback port")]
    pub(crate) fn stall() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let served = std::thread::spawn(move || {
            let start = b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\npartial";
            let Some((head, mut stream)) = respond(&listener, start) else {
                return String::new();
            };
            // Ends when the client hangs up, cleanly or not.
            if let Err(_reset) = stream.read_to_end(&mut Vec::new()) {}
            head
        });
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
        // Unblocks the listener when the CLI never connected; otherwise the
        // listener has closed or nothing accepts this connection.
        drop(TcpStream::connect(self.address));
        self.served.join().unwrap()
    }
}

/// A response with `status`, `headers` and the JSON `body`, after which the
/// server hangs up.
pub(crate) fn response(status: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        response.extend([name, ": ", value, "\r\n"]);
    }
    response.push_str("\r\n");
    response.push_str(body);
    response
}

/// Answers the first connection with `response` and hangs up, returning the
/// request head.
fn serve(listener: &TcpListener, response: &[u8]) -> String {
    respond(listener, response).map_or_else(String::new, |(head, _hung_up)| head)
}

/// Reads one request head from the next connection and writes `response`,
/// returning the head, lower-cased, and the open connection.
pub(crate) fn respond(listener: &TcpListener, response: &[u8]) -> Option<(String, TcpStream)> {
    let (mut stream, _) = listener.accept().ok()?;
    let mut reader = BufReader::new(&stream);
    let mut head = String::new();
    while reader.read_line(&mut head).is_ok_and(|read| read > 2) {}
    stream.write_all(response).ok()?;
    Some((head.to_ascii_lowercase(), stream))
}
