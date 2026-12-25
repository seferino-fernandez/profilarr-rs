//! Confirmation of destructive tools: when it is asked for, and that an
//! accepted confirmation runs the call exactly once.

use std::assert_matches;
use std::collections::BTreeMap;
use std::time::Duration;

use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_mcp::{AppTools, ConfirmDestructive, McpConfig};
use rmcp::model::{CallToolRequestParams, CallToolResponse, InputRequiredResult};
use serde_json::{Value, json};
use tokio::time::{Instant, timeout};

use crate::common::{
    Client, HANDSHAKE, HANDSHAKE_2025_03_26, HANDSHAKE_2025_06_18, McpConnection, STATELESS,
    call_as, complete, error_text, fixture, request, response_of, sent, structured, tools_for,
    tools_with,
};

const DELETE: &str = "profilarr_delete_database";

/// What the confirmation of [`delete`] asks.
const PROMPT: &str = "Permanently unlink one configuration database. id: 7. Proceed?";

fn upstream() -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::DELETE,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NO_CONTENT),
    );
    upstream
}

fn tools_in(upstream: &InMemory, mode: ConfirmDestructive) -> AppTools {
    tools_with(
        upstream,
        &McpConfig {
            confirm_destructive: mode,
            ..McpConfig::default()
        },
    )
}

fn delete() -> CallToolRequestParams {
    request(DELETE, json!({"id": 7}))
}

/// Asks `tools` to delete as an eliciting client and returns the
/// confirmation request.
async fn ask(tools: &AppTools) -> InputRequiredResult {
    ask_for(tools, delete()).await
}

/// Calls `tools` with `request` as an eliciting client and returns the
/// confirmation request.
async fn ask_for(tools: &AppTools, request: CallToolRequestParams) -> InputRequiredResult {
    let response = call_as(tools, Client::Eliciting, request).await.unwrap();
    let CallToolResponse::InputRequired(input_required) = response else {
        panic!("expected a confirmation request, got {response:?}");
    };
    input_required
}

/// The delete request answering the confirmation sealed in `asked` with
/// `answer`.
fn answer(asked: &InputRequiredResult, answer: Value) -> CallToolRequestParams {
    delete()
        .with_request_state(asked.request_state.clone().unwrap())
        .with_input_responses(BTreeMap::from([("confirm".to_string(), answer)]))
}

fn accept() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

const DELETED: &str = "DELETE /api/v1/databases/{id}";

#[tokio::test]
async fn an_eliciting_client_is_asked_and_an_accepted_answer_runs_once() {
    let upstream = upstream();
    let tools = tools_for(&upstream);

    let asked = ask(&tools).await;
    assert_eq!(sent(&upstream), Vec::<String>::new());
    let confirm = asked
        .input_requests
        .as_ref()
        .unwrap()
        .get("confirm")
        .unwrap();
    assert_eq!(
        serde_json::to_value(confirm).unwrap()["method"],
        "elicitation/create"
    );
    assert_eq!(
        serde_json::to_value(confirm).unwrap()["params"]["message"],
        PROMPT
    );

    let result = complete(call_as(&tools, Client::Eliciting, answer(&asked, accept())).await);

    assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
    assert_eq!(sent(&upstream), [DELETED]);
}

#[tokio::test]
async fn a_confirmation_says_what_is_lost_and_shows_the_arguments_given() {
    let upstream = InMemory::new();
    let tools = tools_for(&upstream);
    for (name, arguments, message) in [
        (
            "profilarr_delete_backup",
            json!({"filename": "backup-1.tar.gz"}),
            "Permanently delete a server-side backup archive. \
             filename: \"backup-1.tar.gz\". Proceed?",
        ),
        (
            "profilarr_update_backup_settings",
            json!({"schedule": null, "retention_days": 7, "enabled": true}),
            "Partially update automatic-backup settings. Lowering retention deletes older backup \
             archives, including manual and uploaded ones, at the next daily cleanup. \
             retention_days: 7, enabled: true. Proceed?",
        ),
    ] {
        let asked = ask_for(&tools, request(name, arguments)).await;

        let asked = serde_json::to_value(asked).unwrap();
        assert_eq!(
            asked["inputRequests"]["confirm"]["params"]["message"], message,
            "{asked}"
        );
    }
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn settings_that_cannot_be_saved_are_refused_without_a_confirmation() {
    let upstream = InMemory::new();
    let tools = tools_for(&upstream);
    for (arguments, expected) in [
        (
            json!({}),
            "invalid backup settings: at least one setting must be provided",
        ),
        (
            json!({"retention_days": 0}),
            "invalid retention_days: must be between 1 and 365",
        ),
    ] {
        let refused = call_as(
            &tools,
            Client::Eliciting,
            request("profilarr_update_backup_settings", arguments),
        )
        .await;

        assert_eq!(error_text(&complete(refused)), expected);
    }
}

#[tokio::test]
async fn a_replayed_confirmation_is_refused_even_by_another_handle() {
    let upstream = upstream();
    let tools = tools_for(&upstream);
    let asked = ask(&tools).await;
    complete(call_as(&tools, Client::Eliciting, answer(&asked, accept())).await);

    let replayed =
        complete(call_as(&tools.clone(), Client::Eliciting, answer(&asked, accept())).await);

    assert_eq!(
        error_text(&replayed),
        "confirmation_replayed: request a new confirmation"
    );
    assert_eq!(sent(&upstream), [DELETED]);
}

#[tokio::test]
async fn a_declined_confirmation_runs_nothing_and_can_be_answered_again() {
    let upstream = upstream();
    let tools = tools_for(&upstream);
    let asked = ask(&tools).await;

    for (refusal, reason) in [
        (
            json!({"action": "cancel"}),
            "client returned the cancel action",
        ),
        (json!("yes"), "invalid confirmation response"),
    ] {
        let declined = complete(call_as(&tools, Client::Eliciting, answer(&asked, refusal)).await);
        assert_eq!(
            error_text(&declined),
            format!("confirmation_declined: {reason}")
        );
        assert_eq!(sent(&upstream), Vec::<String>::new());
    }

    let retried = complete(call_as(&tools, Client::Eliciting, answer(&asked, accept())).await);
    assert_eq!(structured(retried), json!({"id": 7, "deleted": true}));
    assert_eq!(sent(&upstream), [DELETED]);
}

#[tokio::test]
async fn a_tampered_confirmation_is_refused_even_when_accepted() {
    let upstream = upstream();
    let tools = tools_for(&upstream);
    let mut asked = ask(&tools).await;
    asked.request_state.as_mut().unwrap().push('x');

    let refused = complete(call_as(&tools, Client::Eliciting, answer(&asked, accept())).await);

    assert_eq!(
        error_text(&refused),
        "confirmation_invalid: stale or invalid confirmation state; call the tool again"
    );
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn auto_runs_directly_for_a_client_that_cannot_elicit() {
    let upstream = upstream();
    let tools = tools_in(&upstream, ConfirmDestructive::Auto);

    let result = complete(call_as(&tools, Client::Legacy, delete()).await);

    assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
    assert_eq!(sent(&upstream), [DELETED]);
}

#[tokio::test]
async fn require_refuses_a_client_that_cannot_elicit() {
    let upstream = upstream();
    let tools = tools_in(&upstream, ConfirmDestructive::Require);

    let result = complete(call_as(&tools, Client::Legacy, delete()).await);

    assert_eq!(
        error_text(&result),
        "confirmation_required: profilarr_delete_database is destructive and this client \
         cannot confirm it"
    );
    assert_eq!(sent(&upstream), Vec::<String>::new());
    ask(&tools).await;
}

#[tokio::test]
async fn off_never_prompts_even_a_client_that_can_elicit() {
    let upstream = upstream();
    let tools = tools_in(&upstream, ConfirmDestructive::Off);

    let result = complete(call_as(&tools, Client::Eliciting, delete()).await);

    assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
    assert_eq!(sent(&upstream), [DELETED]);
}

#[tokio::test]
async fn a_non_destructive_write_is_never_confirmed() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::POST,
        "/api/v1/databases/{id}/sync",
        Canned::json(&fixture("sync_database")),
    );
    let tools = tools_in(&upstream, ConfirmDestructive::Require);

    let result = complete(
        call_as(
            &tools,
            Client::Legacy,
            request("profilarr_sync_database", json!({"id": 7})),
        )
        .await,
    );

    assert_ne!(result.is_error, Some(true), "{result:?}");
}

#[tokio::test]
async fn clients_without_supported_form_elicitation_run_directly_in_auto_mode() {
    let cases = [
        (HANDSHAKE_2025_03_26, json!({"elicitation": {"form": {}}})),
        (HANDSHAKE_2025_06_18, json!({})),
        (HANDSHAKE_2025_06_18, json!({"elicitation": {"url": {}}})),
        (HANDSHAKE, json!({})),
        (HANDSHAKE, json!({"elicitation": {"url": {}}})),
        (STATELESS, json!({})),
        (STATELESS, json!({"elicitation": {"url": {}}})),
    ];
    for (version, capabilities) in cases {
        let upstream = upstream();
        let tools = tools_for(&upstream);
        let mut connection = McpConnection::open(tools.clone());
        let params = serde_json::to_value(delete()).unwrap();
        let response = if version == STATELESS {
            connection
                .stateless("tools/call", params, capabilities)
                .await
        } else {
            connection.initialize(version, capabilities).await;
            connection.request("tools/call", params).await
        };

        let result = complete(response_of(&response));

        assert_eq!(
            structured(result),
            json!({"id": 7, "deleted": true}),
            "{version}"
        );
        assert_eq!(sent(&upstream), [DELETED]);
    }
}

/// Runs `delete()` over a legacy handshake connection with `capabilities` and
/// replies to any `elicitation/create` request with `reply`.
async fn run_legacy_elicitation(
    tools: &AppTools,
    version: &str,
    capabilities: Value,
    reply: Value,
) -> (rmcp::model::CallToolResult, Vec<Value>) {
    let mut connection = McpConnection::open(tools.clone());
    let init = connection.initialize(version, capabilities).await;
    assert_eq!(init["result"]["protocolVersion"], version, "{init}");
    let params = serde_json::to_value(delete()).unwrap();
    let (response, elicitations) = connection
        .request_with_elicitation("tools/call", params, move |_| reply.clone())
        .await;
    (complete(response_of(&response)), elicitations)
}

#[tokio::test]
async fn legacy_eliciting_client_accepts_and_runs_destructive_tool() {
    let cases = [
        (HANDSHAKE_2025_06_18, json!({"elicitation": {}})),
        (HANDSHAKE_2025_06_18, json!({"elicitation": {"form": {}}})),
        (HANDSHAKE, json!({"elicitation": {"form": {}}})),
    ];
    for (version, capabilities) in cases {
        let upstream = upstream();
        let tools = tools_in(&upstream, ConfirmDestructive::Auto);
        let (result, elicitations) =
            run_legacy_elicitation(&tools, version, capabilities, json!({"result": accept()}))
                .await;

        assert_eq!(elicitations.len(), 1, "{version}");
        assert_eq!(elicitations[0]["message"], PROMPT);
        assert_eq!(
            elicitations[0]["requestedSchema"]["properties"]["confirm"]["type"],
            "boolean"
        );
        assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
        assert_eq!(sent(&upstream), [DELETED]);
    }
}

#[tokio::test]
async fn legacy_elicitation_decline_cancel_unconfirmed_and_error_block_execution() {
    let cases = [
        (
            json!({"result": {"action": "decline"}}),
            "confirmation_declined: client returned the decline action",
        ),
        (
            json!({"result": {"action": "cancel"}}),
            "confirmation_declined: client returned the cancel action",
        ),
        (
            json!({"result": {"action": "accept", "content": {"confirm": false}}}),
            "confirmation_declined: accept response did not confirm the operation",
        ),
        (
            json!({"result": {"action": "accept"}}),
            "confirmation_declined: accept response did not confirm the operation",
        ),
        (
            json!({"error": {"code": -32000, "message": "user unavailable"}}),
            "confirmation_declined: client failed to answer confirmation request",
        ),
    ];
    for (reply, expected) in cases {
        let upstream = upstream();
        let tools = tools_in(&upstream, ConfirmDestructive::Auto);
        let (result, elicitations) = run_legacy_elicitation(
            &tools,
            HANDSHAKE_2025_06_18,
            json!({"elicitation": {"form": {}}}),
            reply.clone(),
        )
        .await;

        assert_eq!(elicitations.len(), 1, "{reply}");
        assert_eq!(error_text(&result), expected, "{reply}");
        assert_eq!(sent(&upstream), Vec::<String>::new(), "{reply}");
    }
}

#[tokio::test]
async fn require_accepts_legacy_eliciting_client_and_refuses_pre_elicitation_client() {
    let upstream_ok = upstream();
    let tools_ok = tools_in(&upstream_ok, ConfirmDestructive::Require);
    let (result, elicitations) = run_legacy_elicitation(
        &tools_ok,
        HANDSHAKE_2025_06_18,
        json!({"elicitation": {"form": {}}}),
        json!({"result": accept()}),
    )
    .await;
    assert_eq!(elicitations.len(), 1);
    assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
    assert_eq!(sent(&upstream_ok), [DELETED]);

    let upstream_refused = upstream();
    let tools_refused = tools_in(&upstream_refused, ConfirmDestructive::Require);
    let (refused, refused_elicitations) = run_legacy_elicitation(
        &tools_refused,
        HANDSHAKE_2025_03_26,
        json!({"elicitation": {"form": {}}}),
        json!({"result": accept()}),
    )
    .await;
    assert_eq!(refused_elicitations, Vec::<Value>::new());
    assert!(error_text(&refused).starts_with("confirmation_required:"));
    assert_eq!(sent(&upstream_refused), Vec::<String>::new());
}

#[tokio::test]
async fn off_skips_legacy_elicitation() {
    let upstream = upstream();
    let tools = tools_in(&upstream, ConfirmDestructive::Off);
    let (result, elicitations) = run_legacy_elicitation(
        &tools,
        HANDSHAKE_2025_06_18,
        json!({"elicitation": {"form": {}}}),
        json!({"result": {"action": "decline"}}),
    )
    .await;

    assert_eq!(elicitations, Vec::<Value>::new());
    assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
    assert_eq!(sent(&upstream), [DELETED]);
}

/// Starts [`delete`] over a legacy connection that can elicit a form, and
/// returns the connection, the id of the call and the prompt it got.
async fn prompted(upstream: &InMemory) -> (McpConnection, u64, Value) {
    let mut connection = McpConnection::open(tools_in(upstream, ConfirmDestructive::Auto));
    connection
        .initialize(HANDSHAKE_2025_06_18, json!({"elicitation": {"form": {}}}))
        .await;
    let call = connection
        .start("tools/call", serde_json::to_value(delete()).unwrap())
        .await;
    let prompt = connection.next().await;
    assert_eq!(prompt["method"], "elicitation/create", "{prompt}");
    (connection, call, prompt)
}

/// Cancels the request `call`.
async fn cancel(connection: &mut McpConnection, call: u64) {
    connection
        .notify(json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": call, "reason": "changed my mind"}
        }))
        .await;
}

/// The clock is paused, so waiting jumps to the next timer. A prompt still
/// waited for would be withdrawn with a message once its 300 s are over.
#[tokio::test(start_paused = true)]
async fn a_call_cancelled_during_its_prompt_stops_waiting_for_the_answer() {
    let upstream = upstream();
    let (mut connection, call, _prompt) = prompted(&upstream).await;

    cancel(&mut connection, call).await;

    let sent_later = timeout(Duration::from_secs(600), connection.next()).await;
    assert_matches!(sent_later, Err(_elapsed));
}

#[tokio::test]
async fn a_call_cancelled_during_its_prompt_never_runs_even_if_then_accepted() {
    let upstream = upstream();
    let (mut connection, call, prompt) = prompted(&upstream).await;

    cancel(&mut connection, call).await;
    connection
        .notify(json!({"jsonrpc": "2.0", "id": prompt["id"], "result": accept()}))
        .await;
    // The server has read the cancellation and the answer once it lists tools.
    connection.request("tools/list", json!({})).await;

    assert_eq!(sent(&upstream), Vec::<String>::new());
}

/// The clock is paused, so waiting jumps to the next timer.
#[tokio::test(start_paused = true)]
async fn a_legacy_prompt_left_unanswered_for_five_minutes_is_declined() {
    let upstream = upstream();
    let (mut connection, call, _prompt) = prompted(&upstream).await;
    let asked = Instant::now();

    let response = timeout(Duration::from_secs(600), connection.response_to(call))
        .await
        .unwrap();

    assert_eq!(asked.elapsed().as_secs(), 300);
    assert_eq!(
        error_text(&complete(response_of(&response))),
        "confirmation_declined: confirmation timed out"
    );
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn malformed_arguments_are_rejected_before_legacy_elicitation() {
    let upstream = upstream();
    let tools = tools_in(&upstream, ConfirmDestructive::Require);
    let mut connection = McpConnection::open(tools.clone());
    connection
        .initialize(HANDSHAKE_2025_06_18, json!({"elicitation": {"form": {}}}))
        .await;
    let params = serde_json::to_value(request(DELETE, json!({"id": 0}))).unwrap();
    let (response, elicitations) = connection
        .request_with_elicitation("tools/call", params, |_| json!({"result": accept()}))
        .await;

    let result = complete(response_of(&response));
    assert_eq!(elicitations, Vec::<Value>::new());
    assert!(error_text(&result).starts_with("invalid_arguments:"));
    assert_eq!(sent(&upstream), Vec::<String>::new());
}
