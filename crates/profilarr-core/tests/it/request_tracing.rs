//! Pins what the transport records about each request in `tracing` output.

use std::cell::RefCell;
use std::io;
use std::sync::{Arc, Mutex, Once};

use profilarr_core::models::UpdateDatabaseInput;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_core::{Method, ProfilarrClient, SecretString};
use serde_json::json;
use tokio::net::TcpSocket;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::FmtSpan;

use crate::common::{client, database_id};

/// Collects everything the subscriber writes, for inspection after the run.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_poisoned| io::Error::other("capture buffer poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

thread_local! {
    /// Where this thread's `tracing` output goes, if anywhere.
    static CAPTURE: RefCell<Option<Captured>> = const { RefCell::new(None) };
}

/// Writes to the calling thread's capture and drops output when there is none.
struct ThreadCapture;

impl<'a> MakeWriter<'a> for ThreadCapture {
    type Writer = Box<dyn io::Write>;

    fn make_writer(&'a self) -> Self::Writer {
        match CAPTURE.with(|capture| capture.borrow().clone()) {
            Some(captured) => Box::new(captured),
            None => Box::new(io::sink()),
        }
    }
}

/// Installs one process-wide subscriber that writes to the calling thread's
/// capture.
///
/// A scoped `set_default` subscriber is not enough: while it is the only
/// scoped dispatcher, a callsite first hit on another test's thread caches
/// that thread's "no subscriber" interest, and the event is then never
/// recorded here.
fn install_subscriber() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter("profilarr_core=debug")
            .with_span_events(FmtSpan::NEW)
            .with_ansi(false)
            .with_writer(ThreadCapture)
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
    });
    // A callsite another thread registers while the subscriber is being
    // installed can miss it and cache no interest.
    tracing::callsite::rebuild_interest_cache();
}

/// Runs `call` and returns the core crate's `tracing` output.
async fn traced<T>(call: impl Future<Output = T>) -> String {
    install_subscriber();
    let captured = Captured::default();
    CAPTURE.with(|capture| capture.replace(Some(captured.clone())));
    let _result = call.await;
    CAPTURE.with(|capture| capture.replace(None));
    captured.text()
}

/// Runs a database update that carries a token in its body through `client`
/// and returns the core crate's `tracing` output.
async fn traced_update(client: &ProfilarrClient) -> String {
    let input = UpdateDatabaseInput {
        name: Some("body-sentinel".to_string()),
        personal_access_token: Some(SecretString::from("ghp_sentinel")),
        ..UpdateDatabaseInput::default()
    };
    traced(client.databases().update(database_id(7), &input)).await
}

/// Asserts that neither what a request carries nor what its response says is
/// in `output`.
fn assert_no_message_data(output: &str) {
    for leaked in [
        "test-key",
        "ghp_sentinel",
        "body-sentinel",
        "path-sentinel",
        "query-sentinel",
        "response-sentinel",
        "/databases/7",
    ] {
        assert!(!output.contains(leaked), "{leaked} in {output}");
    }
}

#[tokio::test]
async fn a_response_records_one_span_and_one_event_with_status_and_elapsed_time() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::PATCH,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::BAD_REQUEST)
            .with_json(&json!({"message": "response-sentinel rejected test-key"})),
    );

    let output = traced_update(&client(&upstream)).await;

    let span = r#"{method=PATCH route="/api/v1/databases/{id}"}"#;
    assert_eq!(output.matches(": new").count(), 1, "{output}");
    assert_eq!(output.lines().count(), 2, "{output}");
    let event = output.lines().nth(1).unwrap();
    assert!(event.contains(span), "{output}");
    assert!(event.contains("status=400"), "{output}");
    assert!(event.contains("elapsed_ms="), "{output}");
    assert_no_message_data(&output);
}

#[tokio::test]
async fn a_raw_request_records_neither_its_path_nor_its_query() {
    let client = client(&InMemory::new());

    let output = traced(
        client
            .request(Method::GET, ["path-sentinel"])
            .query("token", "query-sentinel")
            .send_empty(),
    )
    .await;

    assert!(
        output.contains(r#"{method=GET route="raw request"}"#),
        "{output}"
    );
    assert_no_message_data(&output);
}

#[tokio::test]
async fn a_transport_failure_records_one_event_with_elapsed_time() {
    // Bound but never listening, so every connection is refused.
    let reserved = TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = reserved.local_addr().unwrap();
    let client = ProfilarrClient::builder()
        .base_url(format!("http://{address}").parse().unwrap())
        .api_key(SecretString::from("test-key"))
        .build()
        .unwrap();

    let output = traced_update(&client).await;
    drop(reserved);

    assert_eq!(output.matches(": new").count(), 1, "{output}");
    assert_eq!(output.lines().count(), 2, "{output}");
    let event = output.lines().nth(1).unwrap();
    assert!(
        event.contains(r#"route="/api/v1/databases/{id}""#),
        "{output}"
    );
    assert!(event.contains("status=\"failed\""), "{output}");
    assert!(event.contains("elapsed_ms="), "{output}");
    assert_no_message_data(&output);
}
