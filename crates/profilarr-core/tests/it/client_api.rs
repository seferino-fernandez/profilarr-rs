//! Exercises client construction and the raw request builder.

use profilarr_core::testing::{Canned, InMemory, RecordedBody, RecordedRequest, StatusCode};
use profilarr_core::{ConfigError, Error, Method, ProfilarrClient, SecretString};
use serde_json::{Value, json};

use crate::common::{client, fixture, keyless};

#[tokio::test]
async fn keyless_client_refuses_authenticated_calls_before_sending() {
    let upstream = InMemory::new();

    let error = keyless(&upstream).databases().list().await.unwrap_err();

    assert!(matches!(error, Error::MissingApiKey), "{error:?}");
    assert_eq!(upstream.requests(), []);
}

#[test]
fn build_rejects_a_blank_api_key() {
    for key in ["", "   "] {
        let error = ProfilarrClient::builder()
            .api_key(SecretString::from(key))
            .build()
            .unwrap_err();
        assert!(
            matches!(error, Error::Config(ConfigError::InvalidApiKey { .. })),
            "{error:?}"
        );
    }
}

#[test]
fn build_rejects_a_blank_api_key_with_an_in_memory_transport() {
    let error = ProfilarrClient::builder()
        .api_key(SecretString::from(" "))
        .transport(InMemory::new())
        .build()
        .unwrap_err();

    assert!(
        matches!(error, Error::Config(ConfigError::InvalidApiKey { .. })),
        "{error:?}"
    );
}

#[test]
fn builder_defaults_to_the_local_profilarr_url() {
    let client = ProfilarrClient::builder().build().unwrap();

    assert_eq!(
        format!("{client:?}"),
        r#"ProfilarrClient { base_url: "http://localhost:6868/", .. }"#
    );
}

#[tokio::test]
async fn raw_request_sends_its_path_query_in_order_and_json_body() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::PUT,
        "raw request",
        Canned::json(&json!({"ok": true})),
    );

    let value: Value = client(&upstream)
        .request(Method::PUT, ["api", "v1", "custom", "a/b"])
        .query("page", 2)
        .query("filter", "a b")
        .json(&json!({"name": "first"}))
        .json(&json!({"name": "n"}))
        .send()
        .await
        .unwrap();

    assert_eq!(value, json!({"ok": true}));
    assert_eq!(
        upstream.requests(),
        [RecordedRequest {
            method: Method::PUT,
            route: "raw request",
            path: ["api", "v1", "custom", "a/b"].map(String::from).into(),
            query: vec![
                ("page".to_string(), "2".to_string()),
                ("filter".to_string(), "a b".to_string()),
            ],
            body: RecordedBody::Json(json!({"name": "n"})),
        }]
    );
}

#[tokio::test]
async fn raw_request_reports_an_unserializable_body_before_sending() {
    let upstream = InMemory::new();
    let body = std::collections::HashMap::from([((1, 2), "not a JSON object key")]);

    let error = client(&upstream)
        .request(Method::POST, ["raw"])
        .json(&body)
        .send_empty()
        .await
        .unwrap_err();

    assert!(
        matches!(error, Error::InvalidInput { field: "body", .. }),
        "{error:?}"
    );
    assert_eq!(upstream.requests(), []);
}

#[tokio::test]
async fn raw_request_returns_bytes_and_accepts_empty_bodies() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "raw request",
        Canned::status(StatusCode::OK).with_body("not json"),
    );
    upstream.respond(
        Method::DELETE,
        "raw request",
        Canned::status(StatusCode::NO_CONTENT),
    );
    let client = client(&upstream);

    let bytes = client
        .request(Method::GET, ["raw"])
        .send_bytes()
        .await
        .unwrap();
    client
        .request(Method::DELETE, ["raw"])
        .send_empty()
        .await
        .unwrap();

    assert_eq!(bytes.as_ref(), b"not json");
    assert_eq!(upstream.requests().len(), 2);
}

#[test]
fn raw_request_debug_shows_no_url_or_key() {
    let client = ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .build()
        .unwrap();

    let request = client.request(Method::GET, ["api", "v1", "arr"]);

    assert_eq!(format!("{request:?}"), "Request { .. }");
}

#[tokio::test]
async fn raw_request_rejects_dot_segments_before_sending() {
    let upstream = InMemory::new();
    let client = client(&upstream);

    for segment in [".", ".."] {
        let error = client
            .request(Method::GET, ["api", segment, "admin"])
            .send::<Value>()
            .await
            .unwrap_err();
        assert!(
            matches!(error, Error::InvalidInput { field: "path", .. }),
            "{error:?}"
        );
    }
    assert_eq!(upstream.requests(), []);
}

#[tokio::test]
async fn raw_request_names_itself_in_decode_errors() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "raw request",
        Canned::status(StatusCode::OK).with_body("nope"),
    );

    let error = client(&upstream)
        .request(Method::GET, ["raw"])
        .send::<Value>()
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            Error::Deserialization {
                endpoint: "raw request",
                ..
            }
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn raw_request_maps_unsuccessful_statuses() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "raw request",
        Canned::status(StatusCode::INTERNAL_SERVER_ERROR)
            .with_json(&json!({"error": "test-key boom"})),
    );
    let client = client(&upstream);

    let error = client
        .request(Method::GET, ["raw"])
        .send_bytes()
        .await
        .unwrap_err();
    let empty = client
        .request(Method::GET, ["raw"])
        .send_empty()
        .await
        .unwrap_err();

    let Error::Api(api) = error else {
        panic!("{error:?}");
    };
    assert_eq!(api.status(), 500);
    assert_eq!(api.message(), "test-key boom");
    assert!(matches!(empty, Error::Api(_)), "{empty:?}");
}

#[tokio::test]
async fn in_memory_serves_responses_in_order_and_repeats_the_last() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::status(StatusCode::SERVICE_UNAVAILABLE),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances.empty")),
    );
    let client = client(&upstream);

    assert!(matches!(
        client.arr().list().await.unwrap_err(),
        Error::Api(api) if api.status() == 503
    ));
    assert_eq!(client.arr().list().await.unwrap(), []);
    assert_eq!(client.clone().arr().list().await.unwrap(), []);
    assert_eq!(upstream.requests().len(), 3);
}

#[tokio::test]
async fn in_memory_answers_an_unregistered_route_with_404() {
    let upstream = InMemory::new();

    let error = client(&upstream).arr().list().await.unwrap_err();

    let Error::Api(api) = error else {
        panic!("{error:?}");
    };
    assert_eq!(api.status(), 404);
    assert_eq!(api.message(), "no canned response for GET /api/v1/arr");
}

#[tokio::test]
async fn in_memory_reports_a_header_http_cannot_carry() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances.empty")).with_header("bad header", "x"),
    );

    let error = client(&upstream).arr().list().await.unwrap_err();

    assert!(
        matches!(
            error,
            Error::InvalidInput {
                field: "canned header",
                ..
            }
        ),
        "{error:?}"
    );
}
