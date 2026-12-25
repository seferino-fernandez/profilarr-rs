//! Exercises what only a real HTTP exchange shows: request headers, URL
//! encoding, redirects, timeouts, connection failures and the error-body cap
//! on the wire.

use std::assert_matches;
use std::io::Cursor;
use std::time::{Duration, Instant};

use profilarr_core::models::{
    BackupSchedule, BackupSettingsUpdate, CreateDatabaseInput, HealthStatus, UpdateDatabaseInput,
};
use profilarr_core::{Config, Error, Method, ProfilarrClient, SecretString, TimeoutKind};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket};
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockBuilder, MockServer, ResponseTemplate};

use crate::common::{
    announcement_id, assert_forbidden, at, backup_name, database_id, fixture, fixture_with, job_id,
    upload_name,
};

/// A mock Profilarr server and the configuration that points a client at it.
struct Upstream {
    server: MockServer,
}

impl Upstream {
    async fn start() -> Self {
        Self {
            server: MockServer::start().await,
        }
    }

    fn uri(&self) -> String {
        self.server.uri()
    }

    fn config(&self) -> Config {
        Config {
            base_url: self.uri().parse().unwrap(),
            api_key: Some(SecretString::from("test-key")),
            ..Config::default()
        }
    }

    fn client(&self) -> ProfilarrClient {
        ProfilarrClient::from_config(&self.config()).unwrap()
    }

    fn keyless(&self) -> ProfilarrClient {
        ProfilarrClient::builder()
            .base_url(self.uri().parse().unwrap())
            .build()
            .unwrap()
    }
}

const USER_AGENT: &str = concat!("profilarr-rs/", env!("CARGO_PKG_VERSION"));

fn authenticated(mock: MockBuilder) -> MockBuilder {
    mock.and(header("X-Api-Key", "test-key"))
        .and(header("User-Agent", USER_AGENT))
}

/// Serves one response that declares a 100-byte body, sends only
/// `body_prefix`, then never sends the rest.
///
/// wiremock delays whole responses, so it cannot reproduce a stalled body.
async fn stalled_body_server(status_line: &'static str, body_prefix: [u8; 2]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0_u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = socket.read(&mut buffer).await.unwrap();
            if read == 0 {
                return;
            }
            request.extend_from_slice(buffer.get(..read).unwrap());
        }
        let head = format!(
            "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: 100\r\n\r\n"
        );
        socket.write_all(head.as_bytes()).await.unwrap();
        socket.write_all(&body_prefix).await.unwrap();
        std::future::pending::<()>().await;
    });
    format!("http://{address}")
}

#[tokio::test]
async fn outcome_is_known_for_connect_failure() {
    // A socket that is bound but never listens keeps the port reserved for
    // the whole test, so no parallel test's server can take it, and the
    // kernel refuses every connection to it.
    let reserved = TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = reserved.local_addr().unwrap();
    let error = {
        let mut config = Upstream::start().await.config();
        config.base_url = format!("http://{address}").parse().unwrap();
        ProfilarrClient::from_config(&config).unwrap()
    }
    .databases()
    .create(&CreateDatabaseInput::new(
        "n",
        "https://example.test/db.git",
    ))
    .await
    .unwrap_err();
    assert!(matches!(&error, Error::Http(transport) if transport.is_connect()));
    assert!(!error.outcome_unknown());
    drop(reserved);
}

#[tokio::test]
async fn outcome_unknown_when_server_closes_after_request_head() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0_u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = socket.read(&mut buffer).await.unwrap();
            assert_ne!(read, 0, "client must send the request head");
            request.extend_from_slice(buffer.get(..read).unwrap());
        }
    });
    let error = {
        let mut config = Upstream::start().await.config();
        config.base_url = format!("http://{address}").parse().unwrap();
        ProfilarrClient::from_config(&config).unwrap()
    }
    .databases()
    .create(&CreateDatabaseInput::new(
        "n",
        "https://example.test/db.git",
    ))
    .await
    .unwrap_err();
    server.await.unwrap();
    let Error::Http(transport) = &error else {
        panic!("expected transport failure, got {error:?}");
    };
    assert!(!transport.is_connect(), "{transport}");
    assert!(error.outcome_unknown());
}

/// Mounts delayed backup download, backup upload, and database create routes.
async fn mount_delayed_transfers(server: &Upstream, delay: Duration) {
    authenticated(Mock::given(method("GET")).and(path("/api/v1/backups/backup-2026-07-21.tar.gz")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(vec![1, 2, 3])
                .set_delay(delay),
        )
        .mount(&server.server)
        .await;
    authenticated(Mock::given(method("POST")).and(path("/api/v1/backups/upload")))
        .respond_with(
            ResponseTemplate::new(201)
                .set_body_json(fixture("upload_backup"))
                .set_delay(delay),
        )
        .mount(&server.server)
        .await;
    authenticated(Mock::given(method("POST")).and(path("/api/v1/databases")))
        .respond_with(
            ResponseTemplate::new(201)
                .set_body_json(fixture("create_database"))
                .set_delay(delay),
        )
        .mount(&server.server)
        .await;
}

fn assert_timeout(error: &Error, kind: TimeoutKind, setting: &str) {
    assert!(
        matches!(error, Error::Timeout { kind: actual_kind } if *actual_kind == kind),
        "expected {kind:?} timeout, got {error:?}"
    );
    assert!(error.is_timeout());
    let message = error.to_string();
    assert!(
        message.starts_with("request timed out (raise "),
        "{message}"
    );
    assert!(message.contains(setting), "{message}");
}

async fn mount_health(server: &Upstream, status_code: u16, status: &str) {
    Mock::given(method("GET"))
        .and(path("/api/v1/health"))
        .respond_with(
            ResponseTemplate::new(status_code).set_body_json(fixture_with(
                "get_health",
                |health| {
                    health["status"] = json!(status);
                },
            )),
        )
        .mount(&server.server)
        .await;
}

#[tokio::test]
async fn keyless_health_check_decodes_report_and_sends_no_api_key() {
    let server = Upstream::start().await;
    mount_health(&server, 200, "healthy").await;

    let mut config = server.config();
    config.api_key = None;
    let health = ProfilarrClient::from_config(&config)
        .unwrap()
        .system()
        .health()
        .await
        .unwrap();

    assert_eq!(health.status, HealthStatus::Healthy);
    assert_eq!(health.timestamp, at("2026-07-21T12:00:00Z"));
    let requests = server.server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let request = requests.first().unwrap();
    assert!(request.headers.get("X-Api-Key").is_none());
    assert_eq!(request.headers.get("User-Agent").unwrap(), USER_AGENT);
}

#[tokio::test]
async fn health_check_sends_configured_api_key() {
    let server = Upstream::start().await;
    mount_health(&server, 200, "healthy").await;
    let config = server.config();

    ProfilarrClient::from_config(&config)
        .unwrap()
        .system()
        .health()
        .await
        .unwrap();

    let requests = server.server.received_requests().await.unwrap();
    let request = requests.first().unwrap();
    assert_eq!(request.headers.get("X-Api-Key").unwrap(), "test-key");
}

#[tokio::test]
async fn health_check_reports_setup_redirect_without_following_it() {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/health"))
        .respond_with(ResponseTemplate::new(303).insert_header("Location", "/auth/setup"))
        .mount(&server.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/auth/setup"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>setup</html>"))
        .mount(&server.server)
        .await;

    let mut config = server.config();
    config.api_key = None;
    let error = ProfilarrClient::from_config(&config)
        .unwrap()
        .system()
        .health()
        .await
        .unwrap_err();

    assert!(matches!(
        &error,
        Error::SetupIncomplete { status: 303, location: Some(location) } if location == "/auth/setup"
    ));
    assert_eq!(
        error.to_string(),
        "Profilarr has not finished first-run setup (redirected to /auth/setup)"
    );
    let requests = server.server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.url.path() != "/auth/setup")
    );
}

#[tokio::test]
async fn health_check_reports_other_redirect_as_redirected() {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/health"))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", "/oauth2/sign_in"))
        .mount(&server.server)
        .await;

    let mut config = server.config();
    config.api_key = None;
    let error = ProfilarrClient::from_config(&config)
        .unwrap()
        .system()
        .health()
        .await
        .unwrap_err();

    assert!(matches!(
        &error,
        Error::Redirected { status: 302, location: Some(location) } if location == "/oauth2/sign_in"
    ));
    assert!(!error.to_string().contains("first-run setup"));
    let requests = server.server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.url.path() != "/oauth2/sign_in")
    );
}

#[tokio::test]
async fn keyed_operation_reports_setup_redirect_without_following_it() {
    let server = Upstream::start().await;
    authenticated(Mock::given(method("GET")).and(path("/api/v1/status")))
        .respond_with(ResponseTemplate::new(303).insert_header("Location", "/auth/setup"))
        .mount(&server.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/auth/setup"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>setup</html>"))
        .mount(&server.server)
        .await;

    let error = server.client().system().status().await.unwrap_err();

    assert!(matches!(
        &error,
        Error::SetupIncomplete { status: 303, location: Some(location) } if location == "/auth/setup"
    ));
    let requests = server.server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.url.path() != "/auth/setup")
    );
}

#[tokio::test]
async fn setup_redirect_matches_resolved_location_path_ignoring_query() {
    let server = Upstream::start().await;
    let location = "/auth/setup?next=%2Fapi%2Fv1%2Fstatus";
    authenticated(Mock::given(method("GET")).and(path("/api/v1/status")))
        .respond_with(ResponseTemplate::new(303).insert_header("Location", location))
        .mount(&server.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/auth/setup"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>setup</html>"))
        .mount(&server.server)
        .await;

    let error = server.client().system().status().await.unwrap_err();

    assert!(matches!(
        &error,
        Error::SetupIncomplete { status: 303, location: Some(raw) } if raw == location
    ));
    let requests = server.server.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| request.url.path() != "/auth/setup")
    );
}

#[tokio::test]
async fn keyed_operation_does_not_send_api_key_to_cross_origin_redirect() {
    let server = Upstream::start().await;
    let target = Upstream::start().await;
    let target_url = format!("{}/sign_in", target.uri());
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&target.server)
        .await;
    authenticated(Mock::given(method("GET")).and(path("/api/v1/arr")))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", target_url.as_str()))
        .mount(&server.server)
        .await;

    let error = server.client().arr().list().await.unwrap_err();

    assert!(matches!(
        &error,
        Error::Redirected { status: 302, location: Some(location) } if *location == target_url
    ));
    assert!(target.server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn redirect_without_location_is_redirected() {
    let server = Upstream::start().await;
    authenticated(Mock::given(method("GET")).and(path("/api/v1/status")))
        .respond_with(ResponseTemplate::new(307))
        .mount(&server.server)
        .await;

    let error = server.client().system().status().await.unwrap_err();

    assert!(matches!(
        error,
        Error::Redirected {
            status: 307,
            location: None
        }
    ));
}

#[tokio::test]
async fn backup_download_does_not_follow_redirect() {
    let server = Upstream::start().await;
    let target = Upstream::start().await;
    let target_url = format!("{}/backup-2026-07-21.tar.gz", target.uri());
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![1, 2, 3]))
        .mount(&target.server)
        .await;
    authenticated(Mock::given(method("GET")).and(path("/api/v1/backups/backup-2026-07-21.tar.gz")))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", target_url.as_str()))
        .mount(&server.server)
        .await;

    let mut downloaded = Vec::new();
    let error = server
        .client()
        .backups()
        .download(&backup_name("backup-2026-07-21.tar.gz"), &mut downloaded)
        .await
        .unwrap_err();

    assert!(matches!(
        &error,
        Error::Redirected { status: 302, location: Some(location) } if *location == target_url
    ));
    assert_eq!(downloaded, [] as [u8; 0]);
    assert!(target.server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn keyless_health_check_honors_configured_timeout() {
    let base_url = stalled_body_server("200 OK", *b"{\"").await;
    let mut config = Upstream::start().await.config();
    config.base_url = base_url.parse().unwrap();
    config.api_key = None;
    config.http.timeout = Duration::from_secs(1);

    let error = ProfilarrClient::from_config(&config)
        .unwrap()
        .system()
        .health()
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Timeout {
            kind: TimeoutKind::Request,
            ..
        }
    ));
}

fn matches_multipart(mut window: &[u8], part: &[(&[u8], bool)]) -> bool {
    part.iter().all(|(segment, case_insensitive)| {
        let Some((received, rest)) = window.split_at_checked(segment.len()) else {
            return false;
        };
        window = rest;
        if *case_insensitive {
            received.eq_ignore_ascii_case(segment)
        } else {
            received == *segment
        }
    })
}

#[tokio::test]
async fn backup_upload_sends_gzip_file_part_with_caller_filename() {
    let server = Upstream::start().await;
    authenticated(Mock::given(method("POST")).and(path("/api/v1/backups/upload")))
        .respond_with(ResponseTemplate::new(201).set_body_json(fixture("upload_backup")))
        .mount(&server.server)
        .await;

    server
        .client()
        .backups()
        .upload(
            &upload_name("Source-Backup.tar.gz"),
            Cursor::new(vec![1, 2, 3]),
            3,
        )
        .await
        .unwrap();

    let requests = server.server.received_requests().await.unwrap();
    let [request] = requests.as_slice() else {
        panic!("expected one upload request, got {}", requests.len());
    };
    // Header names are case-insensitive; everything else must match exactly.
    let part: [(&[u8], bool); 4] = [
        (b"Content-Disposition", true),
        (
            b": form-data; name=\"file\"; filename=\"Source-Backup.tar.gz\"\r\n",
            false,
        ),
        (b"Content-Type", true),
        (b": application/gzip\r\n\r\n\x01\x02\x03\r\n", false),
    ];
    let part_len = part.iter().map(|(segment, _)| segment.len()).sum();
    assert!(
        request
            .body
            .windows(part_len)
            .any(|window| matches_multipart(window, &part)),
        "{}",
        String::from_utf8_lossy(&request.body)
    );
}

/// Profilarr answers 403 to a multipart POST without its own origin.
#[tokio::test]
async fn backup_upload_sends_the_server_origin_without_the_base_path() {
    let server = Upstream::start().await;
    authenticated(Mock::given(method("POST")).and(path("/profilarr/api/v1/backups/upload")))
        .and(header("origin", server.uri().as_str()))
        .respond_with(ResponseTemplate::new(201).set_body_json(fixture("upload_backup")))
        .mount(&server.server)
        .await;
    let mut config = server.config();
    config.base_url = format!("{}/profilarr", server.uri()).parse().unwrap();

    ProfilarrClient::from_config(&config)
        .unwrap()
        .backups()
        .upload(
            &upload_name("Source-Backup.tar.gz"),
            Cursor::new(vec![1, 2, 3]),
            3,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn failed_error_body_reads_keep_what_the_status_says() {
    for (status_line, expected) in [
        (
            "401 Unauthorized",
            "authentication failed (401); check your Profilarr API key",
        ),
        (
            "403 Forbidden",
            "permission denied (403): the API key does not have access to this permission area",
        ),
        (
            "429 Too Many Requests",
            "rate limited (429); retry after 60 s",
        ),
    ] {
        let base_url = stalled_body_server(status_line, *b"{\"").await;
        let client = {
            let mut config = Upstream::start().await.config();
            config.base_url = base_url.clone().parse().unwrap();
            config.http.timeout = Duration::from_millis(100);
            config.http.transfer_timeout = Duration::from_millis(100);
            ProfilarrClient::from_config(&config).unwrap()
        };

        let error = client.system().status().await.unwrap_err();

        assert_eq!(error.to_string(), expected);
    }
}

#[tokio::test]
async fn transfers_outlast_the_timeout_within_the_transfer_timeout() {
    let server = Upstream::start().await;
    mount_delayed_transfers(&server, Duration::from_millis(300)).await;
    let client = {
        let mut config = server.config();
        config.http.timeout = Duration::from_millis(100);
        config.http.transfer_timeout = Duration::from_secs(5);
        ProfilarrClient::from_config(&config).unwrap()
    };

    let mut downloaded = Vec::new();
    let written = client
        .backups()
        .download(&backup_name("backup-2026-07-21.tar.gz"), &mut downloaded)
        .await
        .unwrap();
    assert_eq!(written, 3);
    assert_eq!(downloaded, vec![1, 2, 3]);
    let uploaded = client
        .backups()
        .upload(&upload_name("source.tar.gz"), Cursor::new(vec![1, 2, 3]), 3)
        .await
        .unwrap();
    assert_eq!(uploaded.size, 7);
    let input =
        CreateDatabaseInput::new("Dictionarry", "https://github.com/Dictionarry-Hub/database");
    let created = client.databases().create(&input).await.unwrap();
    assert_eq!(created.id, Some(database_id(7)));
}

/// Asserts that a transfer operation outlived the request timeout and failed
/// only once the transfer timeout elapsed.
fn assert_transfer_timeout(error: &Error, started: Instant, request: Duration, transfer: Duration) {
    let elapsed = started.elapsed();
    assert!(
        elapsed >= transfer && elapsed > request,
        "failed after {elapsed:?}; the request limit must not govern a transfer"
    );
    assert_timeout(
        error,
        TimeoutKind::Transfer,
        "PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS",
    );
}

#[tokio::test]
async fn transfers_outlive_the_timeout_and_fail_at_the_transfer_timeout() {
    let server = Upstream::start().await;
    mount_delayed_transfers(&server, Duration::from_secs(2)).await;
    let request = Duration::from_millis(50);
    let transfer = Duration::from_millis(300);
    let client = {
        let mut config = server.config();
        config.http.timeout = request;
        config.http.transfer_timeout = transfer;
        ProfilarrClient::from_config(&config).unwrap()
    };

    let download_started = Instant::now();
    let download_error = client
        .backups()
        .download(&backup_name("backup-2026-07-21.tar.gz"), &mut Vec::new())
        .await
        .unwrap_err();
    assert_transfer_timeout(&download_error, download_started, request, transfer);
    let upload_started = Instant::now();
    let upload_error = client
        .backups()
        .upload(&upload_name("source.tar.gz"), Cursor::new(vec![1, 2, 3]), 3)
        .await
        .unwrap_err();
    assert_transfer_timeout(&upload_error, upload_started, request, transfer);
    let input =
        CreateDatabaseInput::new("Dictionarry", "https://github.com/Dictionarry-Hub/database");
    let create_started = Instant::now();
    let create_error = client.databases().create(&input).await.unwrap_err();
    assert_transfer_timeout(&create_error, create_started, request, transfer);
}

#[tokio::test]
async fn ordinary_operations_fail_with_timeout() {
    let server = Upstream::start().await;
    authenticated(Mock::given(method("GET")).and(path("/api/v1/databases")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(fixture("list_databases"))
                .set_delay(Duration::from_secs(2)),
        )
        .mount(&server.server)
        .await;
    let request = Duration::from_millis(100);
    let client = {
        let mut config = server.config();
        config.http.timeout = request;
        config.http.transfer_timeout = Duration::from_secs(5);
        ProfilarrClient::from_config(&config).unwrap()
    };

    let error = client.databases().list().await.unwrap_err();
    assert_timeout(&error, TimeoutKind::Request, "PROFILARR_HTTP_TIMEOUT_SECS");
}

#[tokio::test]
async fn download_stalled_body_fails_at_the_transfer_timeout() {
    let base_url = stalled_body_server("200 OK", *b"\x01\x02").await;
    let request = Duration::from_millis(100);
    let transfer = Duration::from_millis(400);
    let client = {
        let mut config = Upstream::start().await.config();
        config.base_url = base_url.clone().parse().unwrap();
        config.http.timeout = request;
        config.http.transfer_timeout = transfer;
        ProfilarrClient::from_config(&config).unwrap()
    };

    let started = Instant::now();
    let mut downloaded = Vec::new();
    let error = client
        .backups()
        .download(&backup_name("backup-2026-07-21.tar.gz"), &mut downloaded)
        .await
        .unwrap_err();
    assert!(
        started.elapsed() >= transfer,
        "the request limit must not govern a download"
    );
    assert_timeout(
        &error,
        TimeoutKind::Transfer,
        "PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS",
    );
    assert_eq!(downloaded, vec![1, 2]);
}

#[tokio::test]
async fn json_stalled_body_fails_at_the_timeout() {
    let base_url = stalled_body_server("200 OK", *b"[{").await;
    let request = Duration::from_millis(300);
    let client = {
        let mut config = Upstream::start().await.config();
        config.base_url = base_url.clone().parse().unwrap();
        config.http.timeout = request;
        config.http.transfer_timeout = Duration::from_secs(1);
        ProfilarrClient::from_config(&config).unwrap()
    };

    let error = client.databases().list().await.unwrap_err();
    assert_timeout(&error, TimeoutKind::Request, "PROFILARR_HTTP_TIMEOUT_SECS");
}

#[tokio::test]
async fn error_stalled_body_fails_at_the_timeout() {
    let base_url = stalled_body_server("500 Internal Server Error", *b"{\"").await;
    let request = Duration::from_millis(300);
    let client = {
        let mut config = Upstream::start().await.config();
        config.base_url = base_url.clone().parse().unwrap();
        config.http.timeout = request;
        config.http.transfer_timeout = Duration::from_secs(1);
        ProfilarrClient::from_config(&config).unwrap()
    };

    let error = client.system().status().await.unwrap_err();
    assert_timeout(&error, TimeoutKind::Request, "PROFILARR_HTTP_TIMEOUT_SECS");
}

#[tokio::test]
async fn numeric_ids_reach_the_server_as_encoded_path_segments() {
    let server = Upstream::start().await;
    authenticated(Mock::given(method("GET")).and(path("/profilarr/api/v1/databases/7")))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("get_database")))
        .mount(&server.server)
        .await;
    authenticated(Mock::given(method("GET")).and(path("/profilarr/api/v1/jobs/44")))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("get_job")))
        .mount(&server.server)
        .await;

    let client = {
        let mut config = server.config();
        config.base_url = format!("{}/profilarr?tenant=ignored", server.uri())
            .parse()
            .unwrap();
        ProfilarrClient::from_config(&config).unwrap()
    };
    assert_eq!(
        client.databases().get(database_id(7)).await.unwrap().id,
        Some(database_id(7))
    );
    assert_eq!(
        client.jobs().get(job_id(44)).await.unwrap().id,
        Some(job_id(44))
    );

    let requests = server.server.received_requests().await.unwrap();
    let paths: Vec<_> = requests
        .iter()
        .map(|request| (request.url.path(), request.url.query()))
        .collect();
    assert_eq!(
        paths,
        [
            ("/profilarr/api/v1/databases/7", None),
            ("/profilarr/api/v1/jobs/44", None)
        ]
    );
}

#[tokio::test]
async fn every_request_carries_the_api_key_and_user_agent() {
    let server = Upstream::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"error": "Not found"})))
        .mount(&server.server)
        .await;
    let client = server.client();
    let database = CreateDatabaseInput::new("db", "https://example.test/db.git");
    let update = UpdateDatabaseInput {
        name: Some("Updated".to_string()),
        ..UpdateDatabaseInput::default()
    };
    let settings = BackupSettingsUpdate {
        schedule: Some(BackupSchedule::Weekly),
        ..BackupSettingsUpdate::default()
    };
    let backup = &backup_name("backup-2026-07-21.tar.gz");
    let welcome = announcement_id("welcome");

    let results = [
        client.system().health().await.map(drop),
        client.system().status().await.map(drop),
        client.system().openapi().await.map(drop),
        client.arr().list().await.map(drop),
        client.databases().list().await.map(drop),
        client.databases().get(database_id(7)).await.map(drop),
        client.databases().create(&database).await.map(drop),
        client
            .databases()
            .update(database_id(7), &update)
            .await
            .map(drop),
        client.databases().delete(database_id(7)).await,
        client.databases().sync(database_id(7)).await.map(drop),
        client.jobs().get(job_id(42)).await.map(drop),
        client.backups().list().await.map(drop),
        client.backups().create().await.map(drop),
        client
            .backups()
            .download(backup, &mut Vec::new())
            .await
            .map(drop),
        client.backups().delete(backup).await.map(drop),
        client
            .backups()
            .upload(&upload_name("source.tar.gz"), Cursor::new(vec![1, 2, 3]), 3)
            .await
            .map(drop),
        client.backups().settings().await.map(drop),
        client.backups().update_settings(&settings).await.map(drop),
        client.announcements().list().await.map(drop),
        client.announcements().get(&welcome).await.map(drop),
        client
            .request(Method::GET, ["api", "v1", "custom"])
            .send_empty()
            .await,
    ];

    for result in &results {
        assert!(
            matches!(result, Err(Error::Api(api)) if api.status() == 404 && api.message() == "Not found")
                || matches!(result, Err(Error::NotFound { .. })),
            "{result:?}"
        );
    }
    let requests = server.server.received_requests().await.unwrap();
    assert_eq!(requests.len(), results.len());
    assert_api_key_and_user_agent(&requests);
}

/// Asserts that each request carries the API key once and the user agent.
fn assert_api_key_and_user_agent(requests: &[wiremock::Request]) {
    for request in requests {
        assert_eq!(
            request.headers.get("X-Api-Key").unwrap(),
            "test-key",
            "{}",
            request.url
        );
        assert_eq!(
            request.headers.get_all("X-Api-Key").iter().count(),
            1,
            "{}",
            request.url
        );
        assert_eq!(
            request.headers.get("User-Agent").unwrap(),
            USER_AGENT,
            "{}",
            request.url
        );
    }
}

#[tokio::test]
async fn keyless_client_checks_health_without_an_api_key() {
    let server = Upstream::start().await;
    mount_health(&server, 200, "healthy").await;

    let health = server.keyless().system().health().await.unwrap();

    assert_eq!(health.status, HealthStatus::Healthy);
    let requests = server.server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let request = requests.first().unwrap();
    assert!(request.headers.get("X-Api-Key").is_none());
    assert_eq!(request.headers.get("User-Agent").unwrap(), USER_AGENT);
}

#[tokio::test]
async fn keyed_client_sends_the_api_key_on_health() {
    let server = Upstream::start().await;
    mount_health(&server, 200, "healthy").await;

    server.client().system().health().await.unwrap();

    let requests = server.server.received_requests().await.unwrap();
    let request = requests.first().unwrap();
    assert_eq!(request.headers.get("X-Api-Key").unwrap(), "test-key");
}

#[tokio::test]
async fn timeout_limits_each_request() {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/arr"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(fixture("list_arr_instances.empty"))
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&server.server)
        .await;
    let client = ProfilarrClient::builder()
        .base_url(server.uri().parse().unwrap())
        .api_key(SecretString::from("test-key"))
        .timeout(Duration::from_millis(200))
        .build()
        .unwrap();

    let error = client.arr().list().await.unwrap_err();

    assert!(matches!(error, Error::Timeout { .. }), "{error:?}");
}

#[tokio::test]
async fn a_supplied_http_client_sends_the_api_key_and_keeps_its_own_headers() {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/arr"))
        .and(header("X-Api-Key", "test-key"))
        .and(header("User-Agent", USER_AGENT))
        .and(header("X-Gateway", "home"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("list_arr_instances.empty")))
        .expect(1)
        .mount(&server.server)
        .await;
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("X-Gateway", "home".parse().unwrap());
    let client = ProfilarrClient::builder()
        .base_url(server.uri().parse().unwrap())
        .api_key(SecretString::from("test-key"))
        .http_client(
            reqwest::Client::builder()
                .user_agent("other")
                .default_headers(headers),
        )
        .build()
        .unwrap();

    let arrs = client.arr().list().await.unwrap();

    assert_eq!(arrs.len(), 0);
}

#[tokio::test]
async fn a_supplied_http_client_never_follows_a_redirect() {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/arr"))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", "/elsewhere"))
        .mount(&server.server)
        .await;
    Mock::given(path("/elsewhere"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(0)
        .mount(&server.server)
        .await;
    let client = ProfilarrClient::builder()
        .base_url(server.uri().parse().unwrap())
        .api_key(SecretString::from("test-key"))
        .http_client(reqwest::Client::builder().redirect(reqwest::redirect::Policy::limited(10)))
        .build()
        .unwrap();

    let error = client.arr().list().await.unwrap_err();

    assert_matches!(error, Error::Redirected { status: 302, .. });
}

#[tokio::test]
async fn raw_request_sends_the_api_key_query_and_json_body() {
    let server = Upstream::start().await;
    Mock::given(method("PUT"))
        .and(path("/api/v1/custom/a%2Fb"))
        .and(query_param("page", "2"))
        .and(header("X-Api-Key", "test-key"))
        .and(header("User-Agent", USER_AGENT))
        .and(body_json(json!({"name": "n"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .expect(1)
        .mount(&server.server)
        .await;

    let value: Value = server
        .client()
        .request(Method::PUT, ["api", "v1", "custom", "a/b"])
        .query("page", 2)
        .json(&json!({"name": "n"}))
        .send()
        .await
        .unwrap();

    assert_eq!(value, json!({"ok": true}));
}

#[tokio::test]
async fn raw_request_does_not_follow_redirects() {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/raw"))
        .respond_with(ResponseTemplate::new(301).insert_header("Location", "/moved"))
        .mount(&server.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/moved"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(0)
        .mount(&server.server)
        .await;

    let error = server
        .client()
        .request(Method::GET, ["raw"])
        .send::<Value>()
        .await
        .unwrap_err();

    assert!(
        matches!(error, Error::Redirected { status: 301, .. }),
        "{error:?}"
    );
}

#[cfg(feature = "config")]
#[tokio::test]
async fn from_config_without_a_key_builds_a_keyless_client() {
    let server = Upstream::start().await;
    mount_health(&server, 200, "healthy").await;
    let config = Config {
        base_url: server.uri().parse().unwrap(),
        ..Config::default()
    };

    let client = ProfilarrClient::from_config(&config).unwrap();

    client.system().health().await.unwrap();
    assert!(matches!(
        client.arr().list().await.unwrap_err(),
        Error::MissingApiKey
    ));
}

/// Serves `body` as the JSON body of a 403 and returns the error the client
/// maps it to.
async fn forbidden_error(body: String) -> Error {
    let server = Upstream::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/arr"))
        .respond_with(
            ResponseTemplate::new(403).set_body_raw(body.into_bytes(), "application/json"),
        )
        .mount(&server.server)
        .await;
    server.client().arr().list().await.unwrap_err()
}

/// Builds `{"error":"aaa..."}` padded to exactly `len` bytes.
fn padded_error_body(len: usize) -> (String, String) {
    let overhead = r#"{"error":""}"#.len();
    let message = "a".repeat(len.checked_sub(overhead).unwrap());
    let body = format!(r#"{{"error":"{message}"}}"#);
    assert_eq!(body.len(), len);
    (body, message)
}

#[tokio::test]
async fn forbidden_body_at_the_size_limit_keeps_its_message() {
    let (body, message) = padded_error_body(8_192);

    let error = forbidden_error(body).await;

    assert_forbidden(&error, &message);
}

#[tokio::test]
async fn forbidden_body_over_the_size_limit_is_cut_and_says_so() {
    let (body, _message) = padded_error_body(8_193);

    let error = forbidden_error(body.clone()).await;

    let kept = body.strip_suffix('}').unwrap();
    assert_forbidden(&error, &format!("{kept}… (cut at 8192 bytes)"));
}
