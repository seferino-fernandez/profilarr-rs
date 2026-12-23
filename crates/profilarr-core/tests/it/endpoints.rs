//! Exercises every typed operation against an in-memory Profilarr: the exact
//! request each one sends, and how its response is decoded or mapped to an
//! error.

use std::io::Cursor;
use std::time::{Duration, SystemTime};

use profilarr_core::models::{
    AnnouncementId, ArrInstanceId, ArrType, BackupName, BackupSchedule, BackupSettingsUpdate,
    ConflictStrategy, CreateDatabaseInput, DatabaseId, HealthStatus, JobRunStatus,
    MAX_BACKUP_UPLOAD_BYTES, StatusSyncStrategy, UpdateDatabaseInput,
};
use profilarr_core::testing::{Canned, InMemory, RecordedBody, RecordedRequest, StatusCode};
use profilarr_core::{
    Bytes, Error, JobWaitOptions, Method, ProfilarrClient, SecretString, TimeoutKind,
};
use serde_json::{Value, json};

use crate::common::{
    FORBIDDEN_FALLBACK, announcement_id, assert_forbidden, at, backup_name, client,
    client_with_key, database_id, fixture, fixture_with, job_id, keyless, sent, sent_empty,
    upload_name, without_nulls,
};

/// Answers `method` on `route` with `status` and `body` as JSON.
fn reply(upstream: &InMemory, method: Method, route: &'static str, status: u16, body: &Value) {
    upstream.respond(
        method,
        route,
        Canned::status(StatusCode::from_u16(status).unwrap()).with_json(body),
    );
}

/// Answers `method` on `route` with `status` and `body` sent as given.
fn reply_raw(
    upstream: &InMemory,
    method: Method,
    route: &'static str,
    status: u16,
    body: impl Into<Bytes>,
) {
    upstream.respond(
        method,
        route,
        Canned::status(StatusCode::from_u16(status).unwrap()).with_body(body),
    );
}

/// Returns the status and message of an [`Error::Api`], or status 0 and the
/// error's `Debug` form for any other error, so a comparison shows it.
fn api_error(error: &Error) -> (u16, String) {
    if let Error::Api(api) = error {
        (api.status(), api.message().to_string())
    } else {
        (0, format!("{error:?}"))
    }
}

#[tokio::test]
async fn outcome_unknown_for_success_with_non_json_body() {
    let upstream = InMemory::new();
    reply_raw(
        &upstream,
        Method::POST,
        "/api/v1/databases",
        200,
        "not JSON",
    );

    let error = client(&upstream)
        .databases()
        .create(&CreateDatabaseInput::new(
            "n",
            "https://example.test/db.git",
        ))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Deserialization { .. }));
    assert!(error.outcome_unknown());
    assert_eq!(upstream.requests().len(), 1);
}

/// An OpenAPI body whose spacing and key order a JSON round trip would change.
const OPENAPI_BODY: &[u8] = b"{ \"paths\": {},\n  \"openapi\": \"3.1.0\" }";

#[tokio::test]
async fn system_operations_match_wire_contract() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&fixture("get_health")),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::json(&fixture("get_status")),
    );
    reply_raw(
        &upstream,
        Method::GET,
        "/api/v1/openapi.json",
        200,
        OPENAPI_BODY,
    );

    let client = client(&upstream);
    assert_eq!(
        client.system().health().await.unwrap().status.to_string(),
        "healthy"
    );
    assert_eq!(client.system().status().await.unwrap().uptime, 42);
    assert_eq!(client.system().openapi().await.unwrap(), OPENAPI_BODY);
    assert_eq!(
        upstream.requests(),
        [
            sent_empty(Method::GET, "/api/v1/health", &["api", "v1", "health"]),
            sent_empty(Method::GET, "/api/v1/status", &["api", "v1", "status"]),
            sent_empty(
                Method::GET,
                "/api/v1/openapi.json",
                &["api", "v1", "openapi.json"]
            ),
        ]
    );
}

#[tokio::test]
async fn status_decodes_every_database_and_arr_field() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::json(&fixture("get_status")),
    );

    let status = client(&upstream).system().status().await.unwrap();

    assert_eq!(status.jobs.active, 1);
    assert_eq!(status.jobs.scheduled, 15);

    let [database] = status.databases.as_slice() else {
        panic!("expected one database, got {:?}", status.databases);
    };
    assert_eq!(database.id, Some(database_id(7)));
    assert_eq!(database.name, "Dictionarry");
    assert!(database.enabled);
    assert_eq!(database.last_synced_at, Some(at("2026-07-21T11:00:00Z")));
    assert_eq!(database.sync_strategy, StatusSyncStrategy::Auto);
    assert_eq!(database.counts.custom_formats, 120);
    assert_eq!(database.counts.quality_profiles, 14);
    assert_eq!(database.counts.regular_expressions, 260);
    assert_eq!(database.counts.delay_profiles, 3);

    let [arr] = status.arrs.as_slice() else {
        panic!("expected one Arr instance, got {:?}", status.arrs);
    };
    assert_eq!(arr.id.map(ArrInstanceId::get), Some(3));
    assert_eq!(arr.name, "Series");
    assert_eq!(arr.arr_type, ArrType::Sonarr);
    assert!(!arr.enabled);
    assert_eq!(arr.sync.quality_profiles.count, 5);
    assert_eq!(arr.sync.quality_profiles.status, "failed");
    assert_eq!(
        arr.sync.quality_profiles.last_synced_at,
        Some(at("2026-07-21T10:00:00Z"))
    );
    assert!(arr.sync.delay_profiles.configured);
    assert_eq!(arr.sync.delay_profiles.status, "idle");
    assert_eq!(
        arr.sync.delay_profiles.last_synced_at,
        Some(at("2026-07-21T09:00:00Z"))
    );
    assert!(!arr.sync.media_management.configured);
    assert_eq!(arr.sync.media_management.status, "pending");
    assert_eq!(arr.sync.media_management.last_synced_at, None);
    let drift = arr.drift.as_ref().unwrap();
    assert_eq!(drift.last_checked_at, at("2026-07-21T11:30:00Z"));
    assert!(drift.drifted);
    assert_eq!(drift.details.quality_profiles, 2);
    assert_eq!(drift.details.delay_profiles, 1);
    assert_eq!(drift.details.media_management, 4);
}

#[tokio::test]
async fn status_decodes_an_unknown_arr_type() {
    let upstream = InMemory::new();
    let mut body = fixture("get_status");
    body["arrs"][0]["type"] = json!("chaptarr");
    upstream.respond(Method::GET, "/api/v1/status", Canned::json(&body));

    let status = client(&upstream).system().status().await.unwrap();

    let [arr] = status.arrs.as_slice() else {
        panic!("expected one Arr instance, got {:?}", status.arrs);
    };
    assert_eq!(arr.arr_type, ArrType::Other("chaptarr".into()));
}

#[tokio::test]
async fn health_decodes_unhealthy_503_report() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/health",
        503,
        &fixture("get_health.unhealthy"),
    );

    let health = client(&upstream).system().health().await.unwrap();
    assert_eq!(health.status, HealthStatus::Unhealthy);
    assert_eq!(health.timestamp, at("2026-07-21T12:00:00Z"));
}

#[tokio::test]
async fn health_503_with_undecodable_body_is_api_error() {
    let upstream = InMemory::new();
    reply_raw(
        &upstream,
        Method::GET,
        "/api/v1/health",
        503,
        "upstream down for test-key",
    );

    let error = client(&upstream).system().health().await.unwrap_err();

    assert_eq!(
        api_error(&error),
        (503, "upstream down for ********".to_string())
    );
}

#[tokio::test]
async fn health_oversized_503_body_keeps_limit_error() {
    let upstream = InMemory::new();
    let mut oversized = fixture("get_health.unhealthy");
    oversized["timestamp"] = json!("x".repeat(9_000));
    reply(&upstream, Method::GET, "/api/v1/health", 503, &oversized);

    let (status, message) = api_error(&client(&upstream).system().health().await.unwrap_err());

    assert_eq!(status, 503);
    assert!(
        message.contains("exceeded the 8192-byte limit"),
        "{message}"
    );
}

#[tokio::test]
async fn health_500_remains_api_error() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/health",
        500,
        &fixture("get_health.unhealthy"),
    );

    assert!(matches!(
        client(&upstream).system().health().await.unwrap_err(),
        Error::Api(api) if api.status() == 500
    ));
}

#[tokio::test]
async fn health_503_allowance_does_not_apply_to_other_operations() {
    let upstream = InMemory::new();
    let unhealthy = fixture("get_health.unhealthy");
    reply(&upstream, Method::GET, "/api/v1/status", 503, &unhealthy);
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        503,
        &fixture("list_arr_instances.empty"),
    );

    let client = client(&upstream);
    assert!(matches!(
        client.system().status().await.unwrap_err(),
        Error::Api(api) if api.status() == 503
    ));
    assert!(matches!(
        client.arr().list().await.unwrap_err(),
        Error::Api(api) if api.status() == 503
    ));
}

#[tokio::test]
async fn error_body_redacts_every_occurrence_of_the_api_key() {
    let upstream = InMemory::new();
    reply_raw(
        &upstream,
        Method::GET,
        "/api/v1/status",
        500,
        "rejected test-key; retry with test-key",
    );

    let error = client(&upstream).system().status().await.unwrap_err();

    let (status, message) = api_error(&error);
    assert_eq!(status, 500);
    assert_eq!(message, "rejected ********; retry with ********");
}

#[tokio::test]
async fn error_bodies_mask_url_credentials_and_the_api_key() {
    let upstream = InMemory::new();
    let text = "clone of https://ghp_x@github.com/r failed for key test-key";
    reply_raw(&upstream, Method::GET, "/api/v1/status", 500, text);
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        403,
        &json!({ "error": text }),
    );
    let client = client(&upstream);

    let (_status, api_message) = api_error(&client.system().status().await.unwrap_err());
    let forbidden = client.arr().list().await.unwrap_err();

    let Error::Forbidden {
        message: forbidden_message,
    } = forbidden
    else {
        panic!("expected Error::Forbidden, got {forbidden:?}");
    };
    for message in [api_message, forbidden_message] {
        assert_eq!(
            message,
            "clone of https://********@github.com/r failed for key ********"
        );
    }
}

#[tokio::test]
async fn oversized_error_body_is_replaced_not_truncated() {
    let upstream = InMemory::new();
    reply_raw(
        &upstream,
        Method::GET,
        "/api/v1/status",
        500,
        "z".repeat(8_193),
    );
    reply_raw(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        500,
        "y".repeat(8_192),
    );
    let client = client(&upstream);

    assert_eq!(
        api_error(&client.system().status().await.unwrap_err()),
        (
            500,
            "upstream error response exceeded the 8192-byte limit".to_string()
        )
    );
    assert_eq!(
        api_error(&client.arr().list().await.unwrap_err()),
        (500, "y".repeat(8_192))
    );
}

#[tokio::test]
async fn keyless_health_check_decodes_unhealthy_503_report() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/health",
        503,
        &fixture("get_health.unhealthy"),
    );

    let health = keyless(&upstream).system().health().await.unwrap();

    assert_eq!(health.status, HealthStatus::Unhealthy);
    assert_eq!(
        upstream.requests(),
        [sent_empty(
            Method::GET,
            "/api/v1/health",
            &["api", "v1", "health"]
        )]
    );
}

#[tokio::test]
async fn arr_inventory_matches_wire_contract() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances")),
    );

    let instances = client(&upstream).arr().list().await.unwrap();

    assert_eq!(instances[0].name, "Series");
    assert_eq!(instances[0].arr_type.to_string(), "sonarr");
    assert_eq!(
        upstream.requests(),
        [sent_empty(
            Method::GET,
            "/api/v1/arr",
            &["api", "v1", "arr"]
        )]
    );
}

#[tokio::test]
async fn arr_inventory_decodes_detected_fields_when_present_null_or_absent() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances")),
    );

    let instances = client(&upstream).arr().list().await.unwrap();
    let [detected, null_detected, absent_detected] = instances.as_slice() else {
        panic!("expected three Arr instances, got {instances:?}");
    };
    assert_eq!(detected.detected_version.as_deref(), Some("5.0.0.2569"));
    assert_eq!(detected.detected_api.as_deref(), Some("v5"));
    assert_eq!(detected.detected_at, Some(at("2026-10-01T12:00:00Z")));
    for instance in [null_detected, absent_detected] {
        assert_eq!(instance.detected_version, None, "{}", instance.name);
        assert_eq!(instance.detected_api, None, "{}", instance.name);
        assert_eq!(instance.detected_at, None, "{}", instance.name);
    }

    let detected_json = serde_json::to_string(detected).unwrap();
    assert!(
        detected_json.contains(r#""detected_api":"v5""#),
        "{detected_json}"
    );
    // Serializing keeps every present wire field, omits null ones, and
    // renders the 0/1 flag as a bool.
    let mut expected = without_nulls(fixture("list_arr_instances")[0].clone());
    expected["enabled"] = json!(true);
    assert_eq!(serde_json::to_value(detected).unwrap(), expected);

    for instance in [null_detected, absent_detected] {
        let serialized = serde_json::to_value(instance).unwrap();
        for field in ["detected_version", "detected_api", "detected_at"] {
            assert!(serialized.get(field).is_none(), "{field}: {serialized}");
        }
    }
}

#[tokio::test]
async fn arr_inventory_decodes_unknown_types_beside_known_ones() {
    let upstream = InMemory::new();
    let mut body = fixture("list_arr_instances");
    body[1]["type"] = json!("lidarr");
    upstream.respond(Method::GET, "/api/v1/arr", Canned::json(&body));

    let instances = client(&upstream).arr().list().await.unwrap();
    let [series, other, movies] = instances.as_slice() else {
        panic!("expected three Arr instances, got {instances:?}");
    };
    assert_eq!(series.arr_type, ArrType::Sonarr);
    assert_eq!(other.arr_type, ArrType::Other("lidarr".into()));
    assert_eq!(movies.arr_type, ArrType::Radarr);
}

#[tokio::test]
async fn database_operations_match_wire_contract() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        Canned::json(&fixture("list_databases")),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/databases/{id}",
        Canned::json(&fixture("get_database")),
    );
    reply(
        &upstream,
        Method::POST,
        "/api/v1/databases",
        201,
        &fixture("create_database"),
    );
    upstream.respond(
        Method::PATCH,
        "/api/v1/databases/{id}",
        Canned::json(&fixture("update_database")),
    );
    upstream.respond(
        Method::DELETE,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NO_CONTENT),
    );
    reply(
        &upstream,
        Method::POST,
        "/api/v1/databases/{id}/sync",
        202,
        &fixture("sync_database"),
    );

    let client = client(&upstream);
    assert_eq!(client.databases().list().await.unwrap().len(), 1);
    assert_eq!(
        client.databases().get(database_id(7)).await.unwrap().id,
        Some(database_id(7))
    );
    let input =
        CreateDatabaseInput::new("Dictionarry", "https://github.com/Dictionarry-Hub/database");
    assert_eq!(
        client.databases().create(&input).await.unwrap().id,
        Some(database_id(7))
    );
    let update = UpdateDatabaseInput {
        name: Some("Updated".to_string()),
        ..UpdateDatabaseInput::default()
    };
    assert_eq!(
        client
            .databases()
            .update(database_id(7), &update)
            .await
            .unwrap()
            .id,
        Some(database_id(7))
    );
    client.databases().delete(database_id(7)).await.unwrap();
    assert_eq!(
        client
            .databases()
            .sync(database_id(7))
            .await
            .unwrap()
            .job_id,
        Some(job_id(44))
    );

    assert_eq!(upstream.requests(), database_contract_requests());
}

/// The requests `database_operations_match_wire_contract` sends, in order.
fn database_contract_requests() -> [RecordedRequest; 6] {
    let databases = ["api", "v1", "databases"];
    let database = ["api", "v1", "databases", "7"];
    [
        sent_empty(Method::GET, "/api/v1/databases", &databases),
        sent_empty(Method::GET, "/api/v1/databases/{id}", &database),
        sent(
            Method::POST,
            "/api/v1/databases",
            &databases,
            RecordedBody::Json(json!({
                "name": "Dictionarry",
                "repository_url": "https://github.com/Dictionarry-Hub/database",
                "sync_strategy": 0,
                "auto_pull": false,
                "local_ops_enabled": false
            })),
        ),
        sent(
            Method::PATCH,
            "/api/v1/databases/{id}",
            &database,
            RecordedBody::Json(json!({"name": "Updated"})),
        ),
        sent_empty(Method::DELETE, "/api/v1/databases/{id}", &database),
        sent_empty(
            Method::POST,
            "/api/v1/databases/{id}/sync",
            &["api", "v1", "databases", "7", "sync"],
        ),
    ]
}

/// Creates a database from `input` and returns the requests it sent.
async fn created(input: &CreateDatabaseInput) -> Vec<RecordedRequest> {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::POST,
        "/api/v1/databases",
        201,
        &fixture("create_database"),
    );
    assert_eq!(
        client(&upstream)
            .databases()
            .create(input)
            .await
            .unwrap()
            .id,
        Some(database_id(7))
    );
    upstream.requests()
}

#[tokio::test]
async fn database_create_omits_unspecified_conflict_strategy() {
    for (pat, local_ops_enabled) in [
        (None, false),
        (Some("test-pat"), false),
        (Some("test-pat"), true),
    ] {
        let mut expected = json!({
            "name": "Private DB",
            "repository_url": "https://example.test/private.git",
            "sync_strategy": 0,
            "auto_pull": false,
            "local_ops_enabled": local_ops_enabled
        });
        let mut input = CreateDatabaseInput::new("Private DB", "https://example.test/private.git");
        input.local_ops_enabled = local_ops_enabled;
        if let Some(pat) = pat {
            input.personal_access_token = Some(SecretString::from(pat));
            input.git_user_name = Some("Operator".to_string());
            input.git_user_email = Some("operator@example.test".to_string());
            expected["personal_access_token"] = json!(pat);
            expected["git_user_name"] = json!("Operator");
            expected["git_user_email"] = json!("operator@example.test");
        }

        assert_eq!(
            created(&input).await,
            [sent(
                Method::POST,
                "/api/v1/databases",
                &["api", "v1", "databases"],
                RecordedBody::Json(expected)
            )]
        );
    }
}

#[tokio::test]
async fn database_create_preserves_allowed_explicit_conflict_strategies() {
    for strategy in [
        ConflictStrategy::Override,
        ConflictStrategy::Align,
        ConflictStrategy::Ask,
    ] {
        for with_pat in [false, true] {
            let mut input = CreateDatabaseInput::new("DB", "https://example.test/database.git");
            input.conflict_strategy = Some(strategy);
            input.local_ops_enabled = with_pat;
            if with_pat {
                input.personal_access_token = Some(SecretString::from("test-pat"));
                input.git_user_name = Some("Operator".to_string());
                input.git_user_email = Some("operator@example.test".to_string());
            }

            let requests = created(&input).await;

            let [request] = requests.as_slice() else {
                panic!("expected one request, got {requests:?}");
            };
            let RecordedBody::Json(body) = &request.body else {
                panic!("expected a JSON body, got {:?}", request.body);
            };
            assert_eq!(body["conflict_strategy"], strategy.to_string());
        }
    }
}

#[tokio::test]
async fn database_create_rejects_pat_with_explicit_strategy_before_network_io() {
    let upstream = InMemory::new();
    let client = client(&upstream);
    for strategy in [
        ConflictStrategy::Override,
        ConflictStrategy::Align,
        ConflictStrategy::Ask,
    ] {
        // An empty token counts as supplied, so it is rejected the same way.
        for pat in ["test-pat", ""] {
            let mut input = CreateDatabaseInput::new("DB", "https://example.test/database.git");
            input.personal_access_token = Some(SecretString::from(pat));
            input.git_user_name = Some("Operator".to_string());
            input.git_user_email = Some("operator@example.test".to_string());
            input.conflict_strategy = Some(strategy);
            let error = client.databases().create(&input).await.unwrap_err();
            assert!(matches!(
                error,
                Error::InvalidInput {
                    field: "conflict_strategy",
                    ..
                }
            ));
            assert!(error.to_string().contains("requires local_ops_enabled"));
            assert!(!error.to_string().contains("test-pat"));
        }
    }
    assert_eq!(upstream.requests(), []);
}

/// Asserts that a rendered error chain keeps the failure but not the token.
fn assert_token_masked(error: &Error) {
    let rendered = format!("{error:#}");
    assert!(!rendered.contains("ghp_sentinel"), "{rendered}");
    assert!(rendered.contains("********"), "{rendered}");
    let debug = format!("{error:?}");
    assert!(!debug.contains("ghp_sentinel"), "{debug}");
    let public = error.public_message();
    assert!(!public.contains("ghp_sentinel"), "{public}");
}

#[tokio::test]
async fn database_create_error_masks_the_submitted_token() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::POST,
        "/api/v1/databases",
        400,
        &json!({
            "message": "clone of https://ghp_sentinel@github.com/o/r.git failed: token ghp_sentinel rejected"
        }),
    );
    let mut input = CreateDatabaseInput::new("DB", "https://github.com/o/r.git");
    input.personal_access_token = Some(SecretString::from("ghp_sentinel"));
    input.git_user_name = Some("Operator".to_string());
    input.git_user_email = Some("operator@example.test".to_string());

    let error = client(&upstream)
        .databases()
        .create(&input)
        .await
        .unwrap_err();

    assert!(
        matches!(&error, Error::Api(api) if api.status() == 400),
        "{error:?}"
    );
    assert_token_masked(&error);
}

#[tokio::test]
async fn api_error_masks_credentials_the_client_never_sent() {
    let upstream = InMemory::new();
    for (route, body) in [
        (
            "/api/v1/databases",
            json!({"message": "clone failed for https://ghp_sentinel@github.com/o/r"}),
        ),
        (
            "/api/v1/arr",
            json!({"error": "echoed Authorization: Bearer ghp_sentinel and Cookie: sid=ghp_sentinel"}),
        ),
        (
            "/api/v1/status",
            json!({"detail": "refused token=ghp_sentinel"}),
        ),
    ] {
        reply(&upstream, Method::GET, route, 400, &body);
    }

    let client = client(&upstream);
    for error in [
        client.databases().list().await.map(drop).unwrap_err(),
        client.arr().list().await.map(drop).unwrap_err(),
        client.system().status().await.map(drop).unwrap_err(),
    ] {
        assert!(
            matches!(&error, Error::Api(api) if api.status() == 400),
            "{error:?}"
        );
        assert_token_masked(&error);
    }
}

#[tokio::test]
async fn database_update_error_masks_the_submitted_token() {
    let upstream = InMemory::new();
    reply_raw(
        &upstream,
        Method::PATCH,
        "/api/v1/databases/{id}",
        500,
        "pull failed with token \"ghp_sentinel\"",
    );
    let input = UpdateDatabaseInput {
        personal_access_token: Some(SecretString::from("ghp_sentinel")),
        ..UpdateDatabaseInput::default()
    };

    let error = client(&upstream)
        .databases()
        .update(database_id(3), &input)
        .await
        .unwrap_err();

    assert!(
        matches!(&error, Error::Api(api) if api.status() == 500),
        "{error:?}"
    );
    assert_token_masked(&error);
    assert_eq!(
        upstream.requests(),
        [sent(
            Method::PATCH,
            "/api/v1/databases/{id}",
            &["api", "v1", "databases", "3"],
            RecordedBody::Json(json!({"personal_access_token": "ghp_sentinel"}))
        )]
    );
}

#[tokio::test(start_paused = true)]
async fn job_failure_masks_a_credentialed_repository_url() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture_with("get_job.failed", |job| {
            job["result"]["error"] = json!(
                "fatal: could not read from https://x-access-token:ghp_sentinel@github.com/o/r.git"
            );
        })),
    );

    let error = client(&upstream)
        .jobs()
        .wait(job_id(48), JobWaitOptions::default())
        .await
        .unwrap_err();

    assert!(matches!(error, Error::JobFailed { .. }), "{error:?}");
    assert_token_masked(&error);
}

#[tokio::test(start_paused = true)]
async fn job_operation_matches_wire_contract() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job")),
    );
    let client = client(&upstream);

    let job = client.jobs().get(job_id(44)).await.unwrap();
    assert_eq!(job.id, Some(job_id(44)));
    assert_eq!(job.queue_status.to_string(), "success");
    let latest_run = job.latest_run.as_ref().unwrap();
    assert_eq!(latest_run.status, JobRunStatus::Success);
    assert_eq!(latest_run.output.as_deref(), Some("done"));
    assert_eq!(latest_run.error, None);
    assert_eq!(latest_run.duration_ms, 1000);
    let completed = client
        .jobs()
        .wait(job_id(44), JobWaitOptions::default())
        .await
        .unwrap();
    assert_eq!(completed.id, Some(job_id(44)));
    assert_eq!(completed.queue_status, job.queue_status);
    assert_eq!(completed.latest_run, job.latest_run);
    let job_request = sent_empty(
        Method::GET,
        "/api/v1/jobs/{id}",
        &["api", "v1", "jobs", "44"],
    );
    assert_eq!(upstream.requests(), [job_request.clone(), job_request]);
}

#[tokio::test(start_paused = true)]
async fn job_wait_maps_failure_cancellation_and_timeout() {
    let failed = InMemory::new();
    failed.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job.failed")),
    );
    let cancelled = InMemory::new();
    cancelled.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job.cancelled")),
    );
    let running = InMemory::new();
    running.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job.running")).with_delay(Duration::from_millis(50)),
    );

    assert!(matches!(
        client(&failed)
            .jobs()
            .wait(job_id(45), JobWaitOptions::default())
            .await
            .unwrap_err(),
        Error::JobFailed { job_id: id, message } if id == job_id(45) && message == "disk full"
    ));
    assert!(matches!(
        client(&cancelled)
            .jobs()
            .wait(job_id(46), JobWaitOptions::default())
            .await
            .unwrap_err(),
        Error::JobCancelled { job_id: id } if id == job_id(46)
    ));
    let short = JobWaitOptions::new(Duration::from_millis(1), Duration::from_millis(5)).unwrap();
    assert!(matches!(
        client(&running).jobs().wait(job_id(47), short).await.unwrap_err(),
        Error::JobTimedOut { job_id: id, .. } if id == job_id(47)
    ));
}

/// Answers every backup route the way Profilarr does on success.
fn respond_to_backups(upstream: &InMemory) {
    upstream.respond(
        Method::GET,
        "/api/v1/backups",
        Canned::json(&fixture("list_backups")),
    );
    reply(
        upstream,
        Method::POST,
        "/api/v1/backups",
        202,
        &fixture("create_backup"),
    );
    reply_raw(
        upstream,
        Method::GET,
        "/api/v1/backups/{filename}",
        200,
        vec![1, 2, 3],
    );
    upstream.respond(
        Method::DELETE,
        "/api/v1/backups/{filename}",
        Canned::json(&fixture("delete_backup")),
    );
    reply(
        upstream,
        Method::POST,
        "/api/v1/backups/upload",
        201,
        &fixture("upload_backup"),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/backups/settings",
        Canned::json(&fixture("get_backup_settings")),
    );
    upstream.respond(
        Method::PATCH,
        "/api/v1/backups/settings",
        Canned::json(&fixture_with("update_backup_settings", |settings| {
            settings["schedule"] = json!("weekly");
        })),
    );
}

#[tokio::test]
async fn backup_operations_match_wire_contract() {
    let upstream = InMemory::new();
    respond_to_backups(&upstream);
    let client = client(&upstream);
    let backup = backup_name("backup-2026-07-21.tar.gz");

    assert_eq!(client.backups().list().await.unwrap().len(), 1);
    assert_eq!(
        client.backups().create().await.unwrap().job_id,
        Some(job_id(44))
    );
    let mut downloaded = Vec::new();
    assert_eq!(
        client
            .backups()
            .download(&backup, &mut downloaded)
            .await
            .unwrap(),
        3
    );
    assert_eq!(downloaded, vec![1, 2, 3]);
    assert!(client.backups().delete(&backup).await.unwrap().success);
    assert_eq!(
        client
            .backups()
            .upload(
                &upload_name("Source-Backup.tar.gz"),
                Cursor::new(vec![1, 2, 3]),
                3
            )
            .await
            .unwrap()
            .size,
        7
    );
    assert_eq!(client.backups().settings().await.unwrap().retention_days, 7);
    let update = BackupSettingsUpdate {
        schedule: Some(BackupSchedule::Weekly),
        ..BackupSettingsUpdate::default()
    };
    assert_eq!(
        client
            .backups()
            .update_settings(&update)
            .await
            .unwrap()
            .schedule,
        BackupSchedule::Weekly
    );

    let backups = ["api", "v1", "backups"];
    let file = ["api", "v1", "backups", "backup-2026-07-21.tar.gz"];
    let settings = ["api", "v1", "backups", "settings"];
    assert_eq!(
        upstream.requests(),
        [
            sent_empty(Method::GET, "/api/v1/backups", &backups),
            sent_empty(Method::POST, "/api/v1/backups", &backups),
            sent_empty(Method::GET, "/api/v1/backups/{filename}", &file),
            sent_empty(Method::DELETE, "/api/v1/backups/{filename}", &file),
            sent(
                Method::POST,
                "/api/v1/backups/upload",
                &["api", "v1", "backups", "upload"],
                RecordedBody::Multipart {
                    field: "file",
                    file_name: "Source-Backup.tar.gz".to_string(),
                    content_type: "application/gzip",
                    bytes: vec![1, 2, 3],
                }
            ),
            sent_empty(Method::GET, "/api/v1/backups/settings", &settings),
            sent(
                Method::PATCH,
                "/api/v1/backups/settings",
                &settings,
                RecordedBody::Json(json!({"schedule": "weekly"}))
            ),
        ]
    );
}

#[tokio::test]
async fn missing_database_and_backup_are_not_found() {
    let upstream = InMemory::new();
    let not_found = json!({"error": "not found"});
    reply(
        &upstream,
        Method::GET,
        "/api/v1/databases/{id}",
        404,
        &not_found,
    );
    reply(
        &upstream,
        Method::DELETE,
        "/api/v1/backups/{filename}",
        404,
        &not_found,
    );
    let client = client(&upstream);

    let error = client.databases().get(database_id(7)).await.unwrap_err();
    assert!(
        matches!(&error, Error::NotFound { kind: "database", id } if id == "7"),
        "{error:?}"
    );
    assert!(error.is_not_found());
    let backup_error = client
        .backups()
        .delete(&backup_name("backup-2026-07-21.tar.gz"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            &backup_error,
            Error::NotFound { kind: "backup", id } if id == "backup-2026-07-21.tar.gz"
        ),
        "{backup_error:?}"
    );
}

#[tokio::test]
async fn every_by_id_call_maps_404_to_not_found() {
    // With no canned responses, every request is answered with HTTP 404.
    let upstream = InMemory::new();
    let client = client(&upstream);
    let update = UpdateDatabaseInput {
        name: Some("Updated".to_string()),
        ..UpdateDatabaseInput::default()
    };
    let backup = &backup_name("backup-2026-07-21.tar.gz");

    let results = [
        (
            "database",
            "7",
            client.databases().get(database_id(7)).await.map(drop),
        ),
        (
            "database",
            "7",
            client
                .databases()
                .update(database_id(7), &update)
                .await
                .map(drop),
        ),
        (
            "database",
            "7",
            client.databases().delete(database_id(7)).await,
        ),
        (
            "database",
            "7",
            client.databases().sync(database_id(7)).await.map(drop),
        ),
        ("job", "42", client.jobs().get(job_id(42)).await.map(drop)),
        (
            "backup",
            backup.as_str(),
            client
                .backups()
                .download(backup, &mut Vec::new())
                .await
                .map(drop),
        ),
        (
            "backup",
            backup.as_str(),
            client.backups().delete(backup).await.map(drop),
        ),
        (
            "announcement",
            "welcome",
            client
                .announcements()
                .get(&announcement_id("welcome"))
                .await
                .map(drop),
        ),
    ];

    for (expected_kind, expected_id, result) in &results {
        assert!(
            matches!(
                result,
                Err(Error::NotFound { kind, id }) if kind == expected_kind && id == expected_id
            ),
            "{expected_kind} {expected_id}: {result:?}"
        );
    }
    assert_eq!(upstream.requests().len(), results.len());
}

#[tokio::test]
async fn announcement_operations_match_wire_contract() {
    let upstream = InMemory::new();
    let summaries = fixture("list_announcements");
    let detail = fixture("get_announcement");
    upstream.respond(
        Method::GET,
        "/api/v1/announcements",
        Canned::json(&summaries),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/announcements/{id}",
        Canned::json(&detail),
    );

    let client = client(&upstream);
    let listed = client.announcements().list().await.unwrap();
    assert_eq!(listed.len(), 1);
    let fetched = client
        .announcements()
        .get(&announcement_id("01K8000000000000000000000B"))
        .await
        .unwrap();
    assert_eq!(fetched.body.as_deref(), Some("Use `/api/v1`."));
    assert_eq!(
        serde_json::to_value(&listed[0]).unwrap(),
        without_nulls(summaries[0].clone())
    );
    assert_eq!(
        serde_json::to_value(&fetched).unwrap(),
        without_nulls(detail)
    );
    assert_eq!(
        upstream.requests(),
        [
            sent_empty(
                Method::GET,
                "/api/v1/announcements",
                &["api", "v1", "announcements"]
            ),
            sent_empty(
                Method::GET,
                "/api/v1/announcements/{id}",
                &["api", "v1", "announcements", "01K8000000000000000000000B"]
            ),
        ]
    );
}

#[tokio::test]
async fn transport_maps_auth_rate_limit_and_invalid_input() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::status(StatusCode::UNAUTHORIZED),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::status(StatusCode::TOO_MANY_REQUESTS).with_header("Retry-After", "17"),
    );

    let client = client(&upstream);
    assert!(matches!(
        client.system().status().await.unwrap_err(),
        Error::Authentication
    ));
    assert!(matches!(
        client.system().status().await.unwrap_err(),
        Error::RateLimited { retry_after } if retry_after == Duration::from_secs(17)
    ));
    assert!(matches!(
        DatabaseId::try_from(0).unwrap_err(),
        Error::InvalidInput { .. }
    ));
    assert!(matches!(
        "../../etc/passwd".parse::<BackupName>().unwrap_err(),
        Error::InvalidInput { .. }
    ));
    assert!(matches!(
        client
            .backups()
            .upload(
                &upload_name("source.tar.gz"),
                Cursor::new(Vec::<u8>::new()),
                MAX_BACKUP_UPLOAD_BYTES + 1,
            )
            .await
            .unwrap_err(),
        Error::InvalidInput { field: "size", .. }
    ));
    assert!(matches!(
        client
            .backups()
            .update_settings(&BackupSettingsUpdate::default())
            .await
            .unwrap_err(),
        Error::InvalidInput { .. }
    ));
    assert_eq!(upstream.requests().len(), 2);
}

/// Answers with a 429 carrying `retry_after` and returns the error the client
/// reports.
async fn rate_limited(retry_after: &str) -> Error {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::status(StatusCode::TOO_MANY_REQUESTS).with_header("retry-after", retry_after),
    );
    client(&upstream).system().status().await.unwrap_err()
}

#[tokio::test]
async fn retry_after_http_date_is_the_time_left_until_it() {
    let before = SystemTime::now();
    let date = httpdate::fmt_http_date(before + Duration::from_secs(30));
    let deadline = httpdate::parse_http_date(&date).unwrap();

    let error = rate_limited(&date).await;
    let after = SystemTime::now();

    let Error::RateLimited { retry_after } = error else {
        panic!("expected Error::RateLimited, got {error:?}");
    };
    // The date has whole seconds, so the wait is measured from the truncated
    // deadline, at some instant between sending and receiving.
    let longest = deadline.duration_since(before).unwrap();
    let shortest = deadline.duration_since(after).unwrap();
    assert!(
        (shortest..=longest).contains(&retry_after),
        "{retry_after:?} outside {shortest:?}..={longest:?}"
    );
    assert!(longest <= Duration::from_secs(30), "{longest:?}");
}

#[tokio::test]
async fn retry_after_in_the_past_is_zero() {
    let date = httpdate::fmt_http_date(SystemTime::now() - Duration::from_secs(30));

    assert!(matches!(
        rate_limited(&date).await,
        Error::RateLimited { retry_after } if retry_after == Duration::ZERO
    ));
}

#[tokio::test]
async fn missing_retry_after_falls_back_to_a_minute() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::status(StatusCode::TOO_MANY_REQUESTS),
    );

    assert!(matches!(
        client(&upstream).system().status().await.unwrap_err(),
        Error::RateLimited { retry_after } if retry_after == Duration::from_mins(1)
    ));
}

#[tokio::test]
async fn unparsable_retry_after_falls_back_to_a_minute() {
    for value in ["soon", "-5", "1.5", "Mon, 32 Foo 2026 00:00:00 GMT"] {
        let error = rate_limited(value).await;
        assert!(
            matches!(
                &error,
                Error::RateLimited { retry_after } if *retry_after == Duration::from_mins(1)
            ),
            "{value}: {error:?}"
        );
    }
}

#[tokio::test]
async fn backup_upload_size_limit_is_inclusive() {
    let upstream = InMemory::new();

    let result = client(&upstream)
        .backups()
        .upload(
            &upload_name("source.tar.gz"),
            Cursor::new(Vec::<u8>::new()),
            MAX_BACKUP_UPLOAD_BYTES,
        )
        .await;

    assert!(
        !matches!(result, Err(Error::InvalidInput { field: "size", .. })),
        "{result:?}"
    );
    assert_eq!(upstream.requests().len(), 1);
}

#[tokio::test]
async fn forbidden_carries_the_scoped_key_message_on_reads() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        403,
        &json!({"error": "API key does not have read access to Arr"}),
    );

    let error = client(&upstream).arr().list().await.unwrap_err();

    assert_forbidden(&error, "API key does not have read access to Arr");
    assert_eq!(
        error.to_string(),
        "permission denied (403): API key does not have read access to Arr"
    );
}

#[tokio::test]
async fn forbidden_carries_the_scoped_key_message_on_writes() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::DELETE,
        "/api/v1/backups/{filename}",
        403,
        &json!({"error": "API key does not have write access to Backups"}),
    );

    let error = client(&upstream)
        .backups()
        .delete(&backup_name("backup-2026-07-21.tar.gz"))
        .await
        .unwrap_err();

    assert_forbidden(&error, "API key does not have write access to Backups");
}

#[tokio::test]
async fn forbidden_falls_back_when_the_body_has_no_error_text() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::status(StatusCode::FORBIDDEN),
    );
    reply_raw(&upstream, Method::GET, "/api/v1/arr", 403, "Forbidden");

    let client = client(&upstream);
    assert_forbidden(&client.arr().list().await.unwrap_err(), FORBIDDEN_FALLBACK);
    assert_forbidden(&client.arr().list().await.unwrap_err(), FORBIDDEN_FALLBACK);
}

#[tokio::test]
async fn forbidden_falls_back_when_the_error_text_is_blank() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        403,
        &json!({"error": ""}),
    );
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        403,
        &json!({"error": "   "}),
    );

    let client = client(&upstream);
    assert_forbidden(&client.arr().list().await.unwrap_err(), FORBIDDEN_FALLBACK);
    assert_forbidden(&client.arr().list().await.unwrap_err(), FORBIDDEN_FALLBACK);
}

#[tokio::test]
async fn forbidden_falls_back_when_the_body_is_oversized() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        403,
        &json!({"error": "API key does not have read access to Arr", "padding": "x".repeat(8_192)}),
    );

    let error = client(&upstream).arr().list().await.unwrap_err();

    assert_forbidden(&error, FORBIDDEN_FALLBACK);
}

#[tokio::test]
async fn forbidden_message_redacts_the_api_key() {
    let upstream = InMemory::new();
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        403,
        &json!({"error": "API key test-key does not have read access to Arr"}),
    );

    let error = client(&upstream).arr().list().await.unwrap_err();

    assert_forbidden(&error, "API key ******** does not have read access to Arr");
    assert!(!error.to_string().contains("test-key"));
}

#[tokio::test]
async fn expired_key_401_is_distinguished_from_other_401s() {
    let upstream = InMemory::new();
    for body in [
        Some(json!({"error": "API key has expired"})),
        Some(json!({"error": "Unauthorized"})),
        Some(json!({"error": "something else"})),
        Some(json!({"error": "API key has expired soon"})),
        None,
    ] {
        let response = Canned::status(StatusCode::UNAUTHORIZED);
        let response = match body {
            Some(body) => response.with_json(&body),
            None => response,
        };
        upstream.respond(Method::GET, "/api/v1/status", response);
    }

    let client = client(&upstream);
    assert!(matches!(
        client.system().status().await.unwrap_err(),
        Error::ApiKeyExpired
    ));
    for _ in 0..4 {
        assert!(matches!(
            client.system().status().await.unwrap_err(),
            Error::Authentication
        ));
    }
}

#[test]
fn request_inputs_keep_secrets_out_of_debug() {
    let mut input = CreateDatabaseInput::new("private", "https://example.test/private.git");
    input.personal_access_token = Some(SecretString::from("test-key"));
    input.conflict_strategy = Some(ConflictStrategy::Align);
    assert!(!format!("{input:?}").contains("test-key"));
}

#[test]
fn dot_and_empty_announcement_ids_are_rejected_before_any_request() {
    for value in [".", "..", ""] {
        let error = value.parse::<AnnouncementId>().unwrap_err();
        assert!(
            matches!(
                &error,
                Error::InvalidInput {
                    field: "announcement id",
                    ..
                }
            ),
            "{value:?} gave {error:?}"
        );
    }
}

#[tokio::test]
async fn api_error_message_is_the_extracted_redacted_field() {
    let upstream = InMemory::new();
    for (route, body) in [
        (
            "/api/v1/status",
            json!({"message": "key test-key was refused", "detail": "d", "error": "e"}),
        ),
        (
            "/api/v1/arr",
            json!({"detail": "detail names test-key", "error": "e"}),
        ),
        (
            "/api/v1/databases",
            json!({"error": "error names test-key"}),
        ),
    ] {
        reply(&upstream, Method::GET, route, 400, &body);
    }

    let client = client(&upstream);
    let errors = [
        client.system().status().await.map(drop).unwrap_err(),
        client.arr().list().await.map(drop).unwrap_err(),
        client.databases().list().await.map(drop).unwrap_err(),
    ];
    let expected_messages = [
        "key ******** was refused",
        "detail names ********",
        "error names ********",
    ];
    for (error, expected) in errors.iter().zip(expected_messages) {
        assert!(
            matches!(error, Error::Api(api) if api.status() == 400 && api.message() == expected),
            "{error:?}"
        );
        assert_eq!(error.to_string(), format!("API error (400): {expected}"));
    }
}

/// Returns how the client renders an HTTP 500 whose body is `body`, sent
/// verbatim as JSON.
async fn rendered_api_error(body: &'static [u8]) -> String {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::status(StatusCode::INTERNAL_SERVER_ERROR)
            .with_header("content-type", "application/json")
            .with_body(body),
    );
    let error = client(&upstream).system().status().await.unwrap_err();
    assert!(
        matches!(&error, Error::Api(api) if api.status() == 500),
        "{error:?}"
    );
    error.to_string()
}

#[tokio::test]
async fn api_error_falls_back_to_the_body_when_the_first_present_field_is_not_a_string() {
    for body in [
        r#"{"message":null,"error":"x"}"#,
        r#"{"message":42,"error":"e"}"#,
        r#"{"message":["name must be a string"],"error":"Bad Request"}"#,
        r#"{"message":null,"detail":"d"}"#,
    ] {
        assert_eq!(
            rendered_api_error(body.as_bytes()).await,
            format!("API error (500): {body}")
        );
    }
}

#[tokio::test]
async fn api_error_extracts_a_field_from_a_body_with_invalid_utf8() {
    assert_eq!(
        rendered_api_error(b"{\"message\":\"bad\xff\"}").await,
        "API error (500): bad\u{fffd}"
    );
}

#[tokio::test]
async fn api_error_with_blank_extracted_text_renders_like_an_empty_body() {
    for body in [r#"{"message":""}"#, r#"{"message":"   "}"#] {
        assert_eq!(rendered_api_error(body.as_bytes()).await, "API error (500)");
    }
}

#[tokio::test]
async fn api_error_message_keeps_a_non_json_body_as_redacted_text() {
    let upstream = InMemory::new();
    reply_raw(
        &upstream,
        Method::GET,
        "/api/v1/status",
        502,
        "<html><body>Bad gateway for test-key</body></html>",
    );
    reply(
        &upstream,
        Method::GET,
        "/api/v1/arr",
        500,
        &json!({"code": 7}),
    );

    let client = client(&upstream);
    let error = client.system().status().await.unwrap_err();
    assert!(matches!(
        &error,
        Error::Api(api)
            if api.status() == 502 && api.message() == "<html><body>Bad gateway for ********</body></html>"
    ));
    assert_eq!(
        error.to_string(),
        "API error (502): <html><body>Bad gateway for ********</body></html>"
    );
    let arr_error = client.arr().list().await.unwrap_err();
    assert_eq!(arr_error.to_string(), r#"API error (500): {"code":7}"#);
}

/// Responses that each echo the API key `test-key` in a different place.
fn key_echoing_responses() -> [(&'static str, Canned); 8] {
    [
        (
            "/api/v1/status",
            Canned::status(StatusCode::INTERNAL_SERVER_ERROR)
                .with_json(&json!({"message": "test-key"})),
        ),
        (
            "/api/v1/arr",
            Canned::status(StatusCode::INTERNAL_SERVER_ERROR).with_body("plain test-key text"),
        ),
        (
            "/api/v1/databases",
            Canned::status(StatusCode::FORBIDDEN)
                .with_json(&json!({"error": "no access for test-key"})),
        ),
        (
            "/api/v1/backups",
            Canned::status(StatusCode::INTERNAL_SERVER_ERROR)
                .with_body(format!("test-key{}", "x".repeat(8_192))),
        ),
        (
            "/api/v1/backups/settings",
            Canned::status(StatusCode::FOUND)
                .with_header("location", "https://sso.example/?k=test-key"),
        ),
        (
            "/api/v1/announcements",
            Canned::json(&json!({"unexpected": "test-key"})),
        ),
        (
            "/api/v1/databases/{id}",
            Canned::json(&json!({"id": "test-key"})),
        ),
        (
            "/api/v1/jobs/{id}",
            Canned::json(&fixture_with("get_job.failed", |job| {
                *job.pointer_mut("/result/error").unwrap() = json!("bad test-key");
            })),
        ),
    ]
}

#[tokio::test(start_paused = true)]
async fn api_key_never_appears_in_error_display_or_debug() {
    let upstream = InMemory::new();
    for (route, response) in key_echoing_responses() {
        upstream.respond(Method::GET, route, response);
    }

    let client = client(&upstream);
    let errors = [
        client.system().status().await.map(drop).unwrap_err(),
        client.arr().list().await.map(drop).unwrap_err(),
        client.databases().list().await.map(drop).unwrap_err(),
        client.backups().list().await.map(drop).unwrap_err(),
        client.backups().settings().await.map(drop).unwrap_err(),
        client.announcements().list().await.map(drop).unwrap_err(),
        client
            .databases()
            .get(database_id(7))
            .await
            .map(drop)
            .unwrap_err(),
        client
            .jobs()
            .wait(job_id(45), JobWaitOptions::default())
            .await
            .map(drop)
            .unwrap_err(),
    ];

    assert!(matches!(errors.get(4), Some(Error::Redirected { .. })));
    assert!(matches!(errors.get(5), Some(Error::Deserialization { .. })));
    assert!(matches!(errors.get(6), Some(Error::Deserialization { .. })));
    assert!(matches!(errors.get(7), Some(Error::JobFailed { .. })));
    for error in &errors {
        let display = error.to_string();
        let debug = format!("{error:?}");
        assert!(!display.contains("test-key"), "{display}");
        assert!(!debug.contains("test-key"), "{debug}");
    }
}

const ESCAPABLE_KEY: &str = r#"abc"def\ghi-0123456789abcdef0123456789"#;
const ESCAPED_KEY: &str = r#"abc\"def\\ghi-0123456789abcdef0123456789"#;

/// Answers `route` with `response` for a client whose API key JSON escapes.
fn escapable_key_client(route: &'static str, response: Canned) -> ProfilarrClient {
    let upstream = InMemory::new();
    upstream.respond(Method::GET, route, response);
    client_with_key(&upstream, ESCAPABLE_KEY)
}

fn assert_neither_key_form_appears(error: &Error) {
    let mut display = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        display.push_str(": ");
        display.push_str(&cause.to_string());
        source = cause.source();
    }
    let debug = format!("{error:?}");
    assert!(display.contains("********"), "{display}");
    for form in [ESCAPABLE_KEY, ESCAPED_KEY] {
        assert!(!display.contains(form), "{display}");
        assert!(!debug.contains(form), "{debug}");
    }
}

#[tokio::test]
async fn escaped_api_key_never_appears_in_a_decode_error() {
    let client = escapable_key_client(
        "/api/v1/databases/{id}",
        Canned::json(&json!({"id": ESCAPABLE_KEY})),
    );

    let error = client.databases().get(database_id(7)).await.unwrap_err();

    assert!(matches!(error, Error::Deserialization { .. }), "{error:?}");
    assert_neither_key_form_appears(&error);
}

#[tokio::test]
async fn escaped_api_key_never_appears_in_a_raw_api_error_body() {
    let client = escapable_key_client(
        "/api/v1/status",
        Canned::status(StatusCode::INTERNAL_SERVER_ERROR)
            .with_json(&json!({"message": {"echo": ESCAPABLE_KEY}})),
    );

    let error = client.system().status().await.unwrap_err();

    assert_eq!(
        error.to_string(),
        r#"API error (500): {"message":{"echo":"********"}}"#
    );
    assert_neither_key_form_appears(&error);
}

#[tokio::test]
async fn decode_failure_names_the_route_template() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases/{id}",
        Canned::json(&json!({"id": "seven"})),
    );

    let error = client(&upstream)
        .databases()
        .get(database_id(7))
        .await
        .unwrap_err();

    assert!(
        matches!(
            &error,
            Error::Deserialization {
                endpoint: "/api/v1/databases/{id}",
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "failed to decode response from /api/v1/databases/{id}"
    );
    assert!(std::error::Error::source(&error).is_some());
}

#[tokio::test]
async fn a_negative_sync_interval_is_rejected_before_network_io() {
    let upstream = InMemory::new();
    let client = client(&upstream);
    let mut create = CreateDatabaseInput::new("DB", "https://example.test/database.git");
    create.sync_strategy = -1;
    let update = UpdateDatabaseInput {
        sync_strategy: Some(-1),
        ..UpdateDatabaseInput::default()
    };

    for error in [
        client.databases().create(&create).await.unwrap_err(),
        client
            .databases()
            .update(database_id(7), &update)
            .await
            .unwrap_err(),
    ] {
        assert!(
            matches!(
                error,
                Error::InvalidInput {
                    field: "sync_strategy",
                    ..
                }
            ),
            "{error:?}"
        );
    }
    assert_eq!(upstream.requests(), []);
}

#[tokio::test]
async fn database_update_rejects_empty_input_before_network_io() {
    let upstream = InMemory::new();
    let error = client(&upstream)
        .databases()
        .update(database_id(7), &UpdateDatabaseInput::default())
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::InvalidInput {
            field: "database update",
            ..
        }
    ));
    assert_eq!(upstream.requests(), []);
}

#[tokio::test(start_paused = true)]
async fn an_in_memory_answer_slower_than_its_limit_times_out_with_that_limit() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        Canned::json(&fixture("get_status")).with_delay(Duration::from_secs(2)),
    );
    upstream.respond(
        Method::POST,
        "/api/v1/databases",
        Canned::json(&fixture("create_database")).with_delay(Duration::from_secs(2)),
    );
    let client = |transfer_secs| {
        ProfilarrClient::builder()
            .api_key(SecretString::from("test-key"))
            .timeout(Duration::from_secs(1))
            .transfer_timeout(Duration::from_secs(transfer_secs))
            .transport(upstream.clone())
            .build()
            .unwrap()
    };
    let input =
        CreateDatabaseInput::new("Dictionarry", "https://github.com/Dictionarry-Hub/database");

    let error = client(3).system().status().await.unwrap_err();
    assert!(
        matches!(
            error,
            Error::Timeout {
                kind: TimeoutKind::Request
            }
        ),
        "{error:?}"
    );
    client(3).databases().create(&input).await.unwrap();
    let transfer = client(1).databases().create(&input).await.unwrap_err();
    assert!(
        matches!(
            transfer,
            Error::Timeout {
                kind: TimeoutKind::Transfer
            }
        ),
        "{transfer:?}"
    );
}

#[tokio::test]
async fn sqlite_timestamps_decode_as_utc() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases/{id}",
        Canned::json(&fixture("get_database.sqlite_timestamps")),
    );

    let database = client(&upstream)
        .databases()
        .get(database_id(7))
        .await
        .unwrap();

    assert_eq!(database.last_synced_at, Some(at("2026-07-21T11:00:00Z")));
    assert_eq!(database.created_at, at("2026-07-21T12:00:00Z"));
    assert_eq!(database.updated_at, at("2026-07-21T12:30:00Z"));
}
