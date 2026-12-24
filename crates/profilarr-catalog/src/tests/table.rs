//! The request table: one row per operation with the exact request it
//! sends and the response it gets.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use profilarr_core::models::{
    AnnouncementId, BackupName, BackupSchedule, ConflictStrategy, DatabaseId, JobId,
};
use profilarr_core::testing::{Canned, InMemory, RecordedBody, RecordedRequest, StatusCode};
use profilarr_core::{Method, ProfilarrClient, SecretString};
use serde_json::{Value, json};

use crate::ops::backups::UpdateSettingsParams;
#[cfg(feature = "cli")]
use crate::ops::backups::{DownloadParams, UploadParams};
use crate::ops::databases::{CreateDatabaseParams, DatabaseParams, UpdateDatabaseParams};
use crate::ops::jobs::{JobParams, WaitParams};
use crate::ops::{NoParams, announcements, arr, backups, databases, jobs, system};
use crate::{Operation, Spec};

/// Runs one operation against a client and returns its output.
type Run = Box<dyn FnOnce(ProfilarrClient) -> Pin<Box<dyn Future<Output = Outcome>>>>;
pub(super) type Outcome = profilarr_core::Result<Value>;

/// One operation's exact request, the response it gets, and how to call it.
pub(super) struct Row {
    pub(super) operation: &'static str,
    pub(super) method: Method,
    pub(super) route: &'static str,
    path: &'static [&'static str],
    query: &'static [(&'static str, &'static str)],
    body: RecordedBody,
    pub(super) response: Canned,
    run: Run,
}

/// The row of operation `O`, called with `params`. The request has no query
/// and no body until [`Row::json`] or [`Row::body`] says otherwise.
fn row<O: Operation>(
    params: O::Params,
    method: Method,
    route: &'static str,
    path: &'static [&'static str],
    response: Canned,
) -> Row {
    Row {
        operation: O::SPEC.name,
        method,
        route,
        path,
        query: &[],
        body: RecordedBody::None,
        response,
        run: Box::new(move |client| {
            Box::pin(async move {
                let output = O::call(&client, params).await?;
                Ok(serde_json::to_value(output).unwrap())
            })
        }),
    }
}

impl Row {
    fn json(self, body: Value) -> Self {
        self.body(RecordedBody::Json(body))
    }

    fn body(mut self, body: RecordedBody) -> Self {
        self.body = body;
        self
    }

    /// The same row, answered with `response` instead.
    pub(super) fn answered_with(self, response: Canned) -> Self {
        Self { response, ..self }
    }

    pub(super) fn expected(&self) -> RecordedRequest {
        RecordedRequest {
            method: self.method.clone(),
            route: self.route,
            path: self.path.iter().map(ToString::to_string).collect(),
            query: self
                .query
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            body: self.body.clone(),
        }
    }
}

const BACKUP: &str = "backup-2026-07-21.tar.gz";
pub(super) const UPLOAD: &str = "backup-upload.tar.gz";
pub(super) const ARCHIVE: &[u8] = b"\x1f\x8b\x08\x00archive";

fn database_id() -> DatabaseId {
    DatabaseId::try_from(7).unwrap()
}

fn job_id() -> JobId {
    JobId::try_from(44).unwrap()
}

fn database() -> Value {
    json!({
        "id": 7,
        "uuid": "936DA01F-9ABD-4D9D-80C7-02AF85C822A8",
        "name": "Dictionarry",
        "repository_url": "https://github.com/Dictionarry-Hub/database",
        "sync_strategy": 60,
        "auto_pull": 1,
        "enabled": 1,
        "is_private": 0,
        "local_ops_enabled": 0,
        "conflict_strategy": "override",
        "created_at": "2026-07-21T12:00:00Z",
        "updated_at": "2026-07-21T12:00:00Z",
        "hasPat": true
    })
}

fn job() -> Value {
    json!({
        "id": 44,
        "jobType": "backup.create",
        "status": "success",
        "source": "manual",
        "createdAt": "2026-07-21T12:00:00Z",
        "startedAt": "2026-07-21T12:00:01Z",
        "finishedAt": "2026-07-21T12:00:02Z",
        "result": {"status": "success", "output": "done", "error": null, "durationMs": 1000}
    })
}

fn settings() -> Value {
    json!({
        "schedule": "weekly",
        "retentionDays": 30,
        "enabled": true,
        "includeDatabase": true,
        "compressionEnabled": true
    })
}

fn announcement() -> Value {
    json!({
        "id": "01K8000000000000000000000B",
        "title": "API migration",
        "severity": "warning",
        "publishedAt": "2026-07-21T12:00:00Z",
        "readAt": "2026-07-21T13:00:00Z"
    })
}

fn system_rows() -> Vec<Row> {
    vec![
        row::<system::Health>(
            NoParams {},
            Method::GET,
            "/api/v1/health",
            &["api", "v1", "health"],
            Canned::json(&json!({"status": "healthy", "timestamp": "2026-07-21T12:00:00Z"})),
        ),
        row::<system::Status>(
            NoParams {},
            Method::GET,
            "/api/v1/status",
            &["api", "v1", "status"],
            Canned::json(&json!({
                "version": "2.3.1",
                "uptime": 42,
                "timezone": "America/Phoenix",
                "databases": [],
                "arrs": [],
                "jobs": {"active": 0, "queued": 1, "nextRunAt": null},
                "backups": {"enabled": true, "lastBackupAt": null},
                "announcements": {"unread": 2}
            })),
        ),
        row::<system::Openapi>(
            NoParams {},
            Method::GET,
            "/api/v1/openapi.json",
            &["api", "v1", "openapi.json"],
            Canned::json(&json!({"openapi": "3.1.0", "paths": {}})),
        ),
        row::<arr::List>(
            NoParams {},
            Method::GET,
            "/api/v1/arr",
            &["api", "v1", "arr"],
            Canned::json(&json!([{
                "id": 3,
                "name": "Movies",
                "type": "radarr",
                "url": "http://radarr:7878",
                "enabled": 1,
                "library_refresh_interval": 60,
                "detected_api": "v3",
                "created_at": "2026-07-21T12:00:00Z",
                "updated_at": "2026-07-21T12:00:00Z"
            }])),
        ),
    ]
}

fn database_rows() -> Vec<Row> {
    let id = DatabaseParams { id: database_id() };
    vec![
        row::<databases::List>(
            NoParams {},
            Method::GET,
            "/api/v1/databases",
            &["api", "v1", "databases"],
            Canned::json(&json!([database()])),
        ),
        row::<databases::Get>(
            id,
            Method::GET,
            "/api/v1/databases/{id}",
            &["api", "v1", "databases", "7"],
            Canned::json(&database()),
        ),
        create_database_row(),
        update_database_row(),
        row::<databases::Delete>(
            id,
            Method::DELETE,
            "/api/v1/databases/{id}",
            &["api", "v1", "databases", "7"],
            Canned::status(StatusCode::NO_CONTENT),
        ),
        row::<databases::Sync>(
            id,
            Method::POST,
            "/api/v1/databases/{id}/sync",
            &["api", "v1", "databases", "7", "sync"],
            Canned::json(&json!({"jobId": 44})),
        ),
    ]
}

fn create_database_row() -> Row {
    row::<databases::Create>(
        CreateDatabaseParams {
            name: "Dictionarry".to_string(),
            repository_url: "https://github.com/Dictionarry-Hub/database".to_string(),
            branch: Some("stable".to_string()),
            personal_access_token: Some(SecretString::from("ghp_sentinel")),
            git_user_name: Some("Ada".to_string()),
            git_user_email: Some("ada@example.com".to_string()),
            sync_strategy: Some(60),
            auto_pull: true,
            local_ops_enabled: true,
            conflict_strategy: Some(ConflictStrategy::Align),
        },
        Method::POST,
        "/api/v1/databases",
        &["api", "v1", "databases"],
        Canned::json(&database()),
    )
    .json(json!({
        "name": "Dictionarry",
        "repository_url": "https://github.com/Dictionarry-Hub/database",
        "branch": "stable",
        "personal_access_token": "ghp_sentinel",
        "git_user_name": "Ada",
        "git_user_email": "ada@example.com",
        "sync_strategy": 60,
        "auto_pull": true,
        "local_ops_enabled": true,
        "conflict_strategy": "align"
    }))
}

fn update_database_row() -> Row {
    row::<databases::Update>(
        UpdateDatabaseParams {
            id: database_id(),
            name: Some("Renamed".to_string()),
            personal_access_token: Some(SecretString::from("ghp_rotated")),
            git_user_name: Some("Ada".to_string()),
            git_user_email: Some("ada@example.com".to_string()),
            sync_strategy: Some(0),
            auto_pull: Some(false),
            local_ops_enabled: Some(true),
            conflict_strategy: Some(ConflictStrategy::Ask),
        },
        Method::PATCH,
        "/api/v1/databases/{id}",
        &["api", "v1", "databases", "7"],
        Canned::json(&database()),
    )
    .json(json!({
        "name": "Renamed",
        "personal_access_token": "ghp_rotated",
        "git_user_name": "Ada",
        "git_user_email": "ada@example.com",
        "sync_strategy": 0,
        "auto_pull": false,
        "local_ops_enabled": true,
        "conflict_strategy": "ask"
    }))
}

fn job_rows() -> Vec<Row> {
    vec![
        row::<jobs::Get>(
            JobParams { id: job_id() },
            Method::GET,
            "/api/v1/jobs/{id}",
            &["api", "v1", "jobs", "44"],
            Canned::json(&job()),
        ),
        row::<jobs::Wait>(
            WaitParams {
                id: job_id(),
                poll_interval: Some(1),
                timeout: Some(5),
            },
            Method::GET,
            "/api/v1/jobs/{id}",
            &["api", "v1", "jobs", "44"],
            Canned::json(&job()),
        ),
    ]
}

fn backup_rows() -> Vec<Row> {
    let backup = BACKUP.parse::<BackupName>().unwrap();
    vec![
        row::<backups::List>(
            NoParams {},
            Method::GET,
            "/api/v1/backups",
            &["api", "v1", "backups"],
            Canned::json(&json!([{
                "filename": BACKUP,
                "created": "2026-07-21T12:00:00Z",
                "size": 3,
                "sizeFormatted": "3 B"
            }])),
        ),
        row::<backups::Create>(
            NoParams {},
            Method::POST,
            "/api/v1/backups",
            &["api", "v1", "backups"],
            Canned::json(&json!({"jobId": 45})).with_header("content-type", "application/json"),
        ),
        row::<backups::Delete>(
            backups::BackupParams { filename: backup },
            Method::DELETE,
            "/api/v1/backups/{filename}",
            &["api", "v1", "backups", BACKUP],
            Canned::json(&json!({"success": true})),
        ),
        row::<backups::Settings>(
            NoParams {},
            Method::GET,
            "/api/v1/backups/settings",
            &["api", "v1", "backups", "settings"],
            Canned::json(&settings()),
        ),
        row::<backups::UpdateSettings>(
            UpdateSettingsParams {
                schedule: Some(BackupSchedule::Weekly),
                retention_days: Some(30),
                enabled: Some(true),
            },
            Method::PATCH,
            "/api/v1/backups/settings",
            &["api", "v1", "backups", "settings"],
            Canned::json(&settings()),
        )
        .json(json!({"schedule": "weekly", "retentionDays": 30, "enabled": true})),
    ]
}

fn announcement_rows() -> Vec<Row> {
    let mut detail = announcement();
    detail["body"] = json!("Use `/api/v1`.");
    vec![
        row::<announcements::List>(
            NoParams {},
            Method::GET,
            "/api/v1/announcements",
            &["api", "v1", "announcements"],
            Canned::json(&json!([announcement()])),
        ),
        row::<announcements::Get>(
            announcements::AnnouncementParams {
                id: "01K8000000000000000000000B"
                    .parse::<AnnouncementId>()
                    .unwrap(),
            },
            Method::GET,
            "/api/v1/announcements/{id}",
            &["api", "v1", "announcements", "01K8000000000000000000000B"],
            Canned::json(&detail),
        ),
    ]
}

/// The request table: one row per operation. `scratch` holds the files the
/// transfer operations read and write.
pub(super) fn request_table(scratch: &Path) -> Vec<Row> {
    let mut rows = system_rows();
    rows.extend(database_rows());
    rows.extend(job_rows());
    rows.extend(backup_rows());
    rows.extend(transfer_rows(scratch));
    rows.extend(announcement_rows());
    rows
}

/// The operations in `rows` that are not in `operations`, and the reverse.
pub(super) fn uncovered(
    rows: &[Row],
    operations: &[Spec],
) -> (Vec<&'static str>, Vec<&'static str>) {
    let covered = rows
        .iter()
        .map(|row| row.operation)
        .collect::<BTreeSet<_>>();
    let names = operations
        .iter()
        .map(|spec| spec.name)
        .collect::<BTreeSet<_>>();
    (
        names.difference(&covered).copied().collect(),
        covered.difference(&names).copied().collect(),
    )
}

/// Sends `row`'s operation to an upstream that answers with its response,
/// and returns the output and every request received.
pub(super) async fn send(row: Row) -> (Outcome, Vec<RecordedRequest>) {
    let upstream = InMemory::new();
    upstream.respond(row.method.clone(), row.route, row.response.clone());
    let client = ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(upstream.clone())
        .build()
        .unwrap();
    let output = (row.run)(client).await;
    (output, upstream.requests())
}

/// The row of each table column's value in `output`: the first item of an
/// array, or the output itself.
pub(super) fn first_row(output: &Value) -> &Value {
    output
        .as_array()
        .and_then(|items| items.first())
        .unwrap_or(output)
}

/// The rows of the operations that move archives between Profilarr and the
/// files in `scratch`.
#[cfg(feature = "cli")]
fn transfer_rows(scratch: &Path) -> Vec<Row> {
    let backup = BACKUP.parse::<BackupName>().unwrap();
    vec![
        row::<backups::Download>(
            DownloadParams {
                filename: backup,
                dest: Some(scratch.join("downloaded.tar.gz")),
                force: false,
            },
            Method::GET,
            "/api/v1/backups/{filename}",
            &["api", "v1", "backups", BACKUP],
            Canned::status(StatusCode::OK).with_body(ARCHIVE),
        ),
        row::<backups::Upload>(
            UploadParams {
                path: scratch.join(UPLOAD),
            },
            Method::POST,
            "/api/v1/backups/upload",
            &["api", "v1", "backups", "upload"],
            Canned::json(&json!({"filename": UPLOAD, "size": 12, "sizeFormatted": "12 B"})),
        )
        .body(RecordedBody::Multipart {
            field: "file",
            file_name: UPLOAD.to_string(),
            content_type: "application/gzip",
            bytes: ARCHIVE.to_vec(),
        }),
    ]
}

/// Without the `cli` feature there are no transfer operations.
#[cfg(not(feature = "cli"))]
fn transfer_rows(_scratch: &Path) -> Vec<Row> {
    Vec::new()
}
