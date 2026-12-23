//! List and get tools: a compact view by default, the full model with
//! `verbose: true`.

use profilarr_core::Method;
use profilarr_core::testing::InMemory;
use serde_json::{Value, json};

use crate::common::{call_tool, canned, fixture, structured, tools_for};

/// One list or get tool and what its compact and full views hold.
struct Case {
    tool: &'static str,
    route: &'static str,
    body: Value,
    arguments: Value,
    /// Where in the result the compared object sits.
    pointer: &'static str,
    compact: &'static [&'static str],
    full: &'static [&'static str],
}

const DATABASE_FULL: &[&str] = &[
    "auto_pull",
    "conflict_strategy",
    "created_at",
    "enabled",
    "hasPat",
    "id",
    "is_private",
    "last_synced_at",
    "local_ops_enabled",
    "name",
    "repository_url",
    "sync_strategy",
    "updated_at",
    "uuid",
];
const DATABASE_COMPACT: &[&str] = &[
    "auto_pull",
    "enabled",
    "hasPat",
    "id",
    "last_synced_at",
    "name",
    "repository_url",
    "sync_strategy",
];

/// The first half of the list and get tools.
fn cases() -> Vec<Case> {
    let mut cases = vec![
        Case {
            tool: "profilarr_list_arr_instances",
            route: "/api/v1/arr",
            body: fixture("list_arr_instances"),
            arguments: json!({}),
            pointer: "/items/0",
            compact: &["detected_api", "enabled", "id", "name", "type", "url"],
            full: &[
                "created_at",
                "detected_api",
                "detected_at",
                "detected_version",
                "enabled",
                "id",
                "library_refresh_interval",
                "name",
                "type",
                "updated_at",
                "url",
            ],
        },
        Case {
            tool: "profilarr_list_databases",
            route: "/api/v1/databases",
            body: fixture("list_databases"),
            arguments: json!({}),
            pointer: "/items/0",
            compact: DATABASE_COMPACT,
            full: DATABASE_FULL,
        },
        Case {
            tool: "profilarr_get_database",
            route: "/api/v1/databases/{id}",
            body: fixture("get_database"),
            arguments: json!({"id": 7}),
            pointer: "",
            compact: DATABASE_COMPACT,
            full: DATABASE_FULL,
        },
        Case {
            tool: "profilarr_get_job",
            route: "/api/v1/jobs/{id}",
            body: fixture("get_job"),
            arguments: json!({"id": 44}),
            pointer: "",
            compact: &["finishedAt", "id", "jobType", "latestRun", "queueStatus"],
            full: &[
                "createdAt",
                "finishedAt",
                "id",
                "jobType",
                "latestRun",
                "queueStatus",
                "source",
                "startedAt",
            ],
        },
    ];
    cases.extend(more_cases());
    cases
}

/// The second half of the list and get tools.
fn more_cases() -> Vec<Case> {
    vec![
        Case {
            tool: "profilarr_list_backups",
            route: "/api/v1/backups",
            body: fixture("list_backups"),
            arguments: json!({}),
            pointer: "/items/0",
            compact: &["created", "filename", "size"],
            full: &["created", "filename", "size", "sizeFormatted"],
        },
        Case {
            tool: "profilarr_list_announcements",
            route: "/api/v1/announcements",
            // Every optional field is present, so the compact view differs
            // from the full model.
            body: fixture("list_announcements.complete"),
            arguments: json!({}),
            pointer: "/items/0",
            compact: &["id", "publishedAt", "readAt", "severity", "title"],
            full: &[
                "expiresAt",
                "id",
                "link",
                "maxVersion",
                "minVersion",
                "publishedAt",
                "readAt",
                "severity",
                "title",
            ],
        },
        Case {
            tool: "profilarr_get_announcement",
            route: "/api/v1/announcements/{id}",
            body: fixture("get_announcement.complete"),
            arguments: json!({"id": "01K8000000000000000000000B"}),
            pointer: "",
            compact: &["body", "id", "link", "publishedAt", "severity", "title"],
            full: &[
                "body",
                "expiresAt",
                "id",
                "link",
                "maxVersion",
                "minVersion",
                "publishedAt",
                "readAt",
                "severity",
                "title",
            ],
        },
        Case {
            tool: "profilarr_get_status",
            route: "/api/v1/status",
            body: fixture("get_status"),
            arguments: json!({}),
            pointer: "/arrs/0",
            compact: &["drifted", "enabled", "id", "name", "type"],
            full: &["drift", "enabled", "id", "name", "sync", "type"],
        },
    ]
}

/// The sorted keys of the object at `pointer` in a call's result.
async fn keys(case: &Case, arguments: Value) -> Vec<String> {
    let upstream = InMemory::new();
    upstream.respond(Method::GET, case.route, canned(200, &case.body));
    let content = structured(call_tool(&tools_for(&upstream), case.tool, arguments).await);
    let object = content
        .pointer(case.pointer)
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("{}: no object at {:?}: {content}", case.tool, case.pointer));
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn list_and_get_tools_return_the_compact_view_unless_verbose() {
    for case in cases() {
        let mut verbose = case.arguments.clone();
        verbose["verbose"] = json!(true);
        let mut terse = case.arguments.clone();
        terse["verbose"] = json!(false);

        assert_eq!(
            keys(&case, case.arguments.clone()).await,
            case.compact,
            "{} default",
            case.tool
        );
        assert_eq!(
            keys(&case, terse).await,
            case.compact,
            "{} terse",
            case.tool
        );
        assert_eq!(
            keys(&case, verbose).await,
            case.full,
            "{} verbose",
            case.tool
        );
    }
}

#[tokio::test]
async fn a_compact_job_keeps_only_its_latest_run_status() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        canned(200, &fixture("get_job")),
    );

    let content = structured(
        call_tool(
            &tools_for(&upstream),
            "profilarr_get_job",
            json!({"id": 44}),
        )
        .await,
    );

    assert_eq!(
        content,
        json!({
            "id": 44,
            "jobType": "pcd.sync",
            "queueStatus": "success",
            "latestRun": {"status": "success"},
            "finishedAt": "2026-07-21T12:00:02Z"
        })
    );
}

#[tokio::test]
async fn a_compact_status_counts_without_the_nested_detail() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        canned(200, &fixture("get_status")),
    );

    let content =
        structured(call_tool(&tools_for(&upstream), "profilarr_get_status", json!({})).await);

    assert_eq!(
        content,
        json!({
            "version": "2.0.9",
            "uptime": 42,
            "timezone": "America/Phoenix",
            "databases": [{
                "id": 7,
                "name": "Dictionarry",
                "enabled": true,
                "lastSyncedAt": "2026-07-21T11:00:00Z"
            }],
            "arrs": [{
                "id": 3,
                "name": "Series",
                "type": "sonarr",
                "enabled": false,
                "drifted": true
            }],
            "jobs": {"active": 1, "scheduled": 15, "nextRunAt": "2026-07-21T13:00:00Z"},
            "backups": {"enabled": true},
            "announcements": {"unread": 3}
        })
    );
}
