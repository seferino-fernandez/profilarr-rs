//! Confirmation for destructive tools across both MCP confirmation protocols:
//!
//! - `2026-07-28` and newer: stateless sealed MRTR round-trip bound to the
//!   tool name and a hash of its arguments.
//! - `2025-06-18` through `2025-11-25`: server-initiated form elicitation over
//!   the session peer.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, ElicitRequest, ElicitRequestParams, ElicitResult, ElicitationAction,
    ElicitationSchema, InputRequest, InputRequiredResult, ProtocolVersion, RequestStateCodec,
    SealOptions,
};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServiceError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

const CONFIRM_KEY: &str = "confirm";
const SEAL_TTL: Duration = Duration::from_secs(300);
const UNAVAILABLE: &str = "confirmation_unavailable: cannot ask for a confirmation";

/// How many accepted confirmations are remembered; the oldest is forgotten
/// first. A forgotten one can be replayed only until its seal expires.
const CONSUMED_CAPACITY: usize = 4096;

/// The identifier of one confirmation request.
type RequestId = [u8; 16];

/// What a confirmation request seals: its identifier and the arguments it
/// confirms. The tool name is bound as associated data.
#[derive(Serialize, Deserialize)]
struct SealedState {
    id: RequestId,
    args: String,
}

/// Seals confirmation requests and opens their answers.
pub(super) struct Confirmations {
    codec: RequestStateCodec,
    /// How long a confirmation request can be answered.
    ttl: Duration,
    consumed: ConsumedConfirmations,
}

impl Confirmations {
    /// Confirmations sealed with a fresh random key, so a state sealed by
    /// another server never opens here.
    pub(super) fn new() -> Self {
        let mut key = [0_u8; 32];
        let (first, second) = key.split_at_mut(16);
        first.copy_from_slice(Uuid::new_v4().as_bytes());
        second.copy_from_slice(Uuid::new_v4().as_bytes());
        // The key has exactly `RequestStateCodec::MIN_KEY_LENGTH` bytes.
        Self {
            codec: RequestStateCodec::new_unchecked(key.to_vec()),
            ttl: SEAL_TTL,
            consumed: ConsumedConfirmations::default(),
        }
    }

    /// Asks the client with `prompt` to confirm running `tool_name` with
    /// `arguments`.
    ///
    /// # Errors
    ///
    /// Returns a tool-error message when the request cannot be sealed.
    pub(super) fn request(
        &self,
        tool_name: &str,
        prompt: ElicitRequestParams,
        arguments: &Value,
    ) -> Result<InputRequiredResult, String> {
        let elicitation = InputRequest::Elicitation(ElicitRequest::new(prompt));
        let state = SealedState {
            id: Uuid::new_v4().into_bytes(),
            args: args_fingerprint(arguments),
        };
        let sealed = self
            .codec
            .seal_json_with(
                &state,
                &SealOptions::new()
                    .ttl(self.ttl)
                    .associated_data(tool_name.as_bytes()),
            )
            .map_err(|error| {
                tracing::warn!(%error, "a confirmation request cannot be sealed");
                UNAVAILABLE.to_string()
            })?;
        let input_requests = BTreeMap::from([(CONFIRM_KEY.to_string(), elicitation)]);
        Ok(InputRequiredResult::new(Some(input_requests), Some(sealed)))
    }

    /// Checks that `sealed` confirms `request`'s tool with `arguments` and
    /// that the client accepted. An accepted confirmation is spent; a
    /// declined one can be answered again.
    ///
    /// # Errors
    ///
    /// Returns the tool-error message of an invalid, declined or replayed
    /// confirmation.
    pub(super) fn verify(
        &self,
        sealed: &str,
        request: &CallToolRequestParams,
        arguments: &Value,
    ) -> Result<(), String> {
        let state = self
            .codec
            .open_json_with::<SealedState>(sealed, request.name.as_bytes())
            .map_err(|error| {
                tracing::warn!(%error, "a confirmation state does not open");
                "confirmation_invalid: stale or invalid confirmation state; call the tool again"
                    .to_string()
            })?;
        if state.args != args_fingerprint(arguments) {
            return Err(
                "confirmation_invalid: arguments changed between confirmation rounds".to_string(),
            );
        }
        verdict(request).map_err(|reason| format!("confirmation_declined: {reason}"))?;
        if self.consumed.consume(state.id) {
            Ok(())
        } else {
            Err("confirmation_replayed: request a new confirmation".to_string())
        }
    }
}

/// Builds the form asking the user to confirm `tool_name`: its `effect`, then
/// the `arguments` it would run with.
///
/// # Errors
///
/// Returns a tool-error message when the form cannot be built.
pub(super) fn form_params(
    tool_name: &str,
    effect: &str,
    arguments: &Value,
) -> Result<ElicitRequestParams, String> {
    let requested_schema = ElicitationSchema::builder()
        .required_bool_with(CONFIRM_KEY, |builder| {
            builder
                .title("Confirm destructive operation")
                .description(format!(
                    "Confirm execution of the destructive tool '{tool_name}'."
                ))
        })
        .build()
        .map_err(|error| {
            tracing::warn!(%error, "a confirmation form cannot be built");
            UNAVAILABLE.to_string()
        })?;
    // JSON text keeps a string's line breaks and quotes from passing for part
    // of the question.
    let arguments: Vec<String> = arguments
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_name, value)| !value.is_null())
        .map(|(name, value)| format!("{name}: {value}"))
        .collect();
    Ok(ElicitRequestParams::FormElicitationParams {
        meta: None,
        message: format!("{effect} {}. Proceed?", arguments.join(", ")),
        requested_schema,
    })
}

/// Asks a legacy (`2025-06-18` through `2025-11-25`) client `prompt` via
/// server-initiated form elicitation.
///
/// Stops waiting when the client cancels the tool call.
///
/// # Errors
///
/// Returns `confirmation_declined: ...` when the client declines, cancels,
/// times out, or fails to answer. An answer to a cancelled call is declined
/// too, even one that accepts.
pub(super) async fn elicit_legacy(
    context: &RequestContext<RoleServer>,
    prompt: ElicitRequestParams,
) -> Result<(), String> {
    let asked = context
        .peer
        .create_elicitation_with_timeout(prompt, Some(SEAL_TTL));
    let answer = context.ct.run_until_cancelled(asked).await;
    // An answer that arrives together with the cancellation wins the race
    // above, so the token has the last word.
    let answer = answer
        .filter(|_answer| !context.ct.is_cancelled())
        .ok_or("confirmation_declined: the tool call was cancelled")?;
    let result = answer.map_err(|error| {
        // Only the kind is logged: the error can quote the client.
        let (kind, reason) = if matches!(error, ServiceError::Timeout { .. }) {
            ("timeout", "confirmation timed out")
        } else {
            let kind = if matches!(error, ServiceError::McpError(_)) {
                "error answer"
            } else if matches!(
                error,
                ServiceError::TransportSend(_) | ServiceError::TransportClosed
            ) {
                "connection lost"
            } else {
                "unusable answer"
            };
            (kind, "client failed to answer confirmation request")
        };
        tracing::warn!(kind, "a confirmation was not answered");
        format!("confirmation_declined: {reason}")
    })?;
    check_elicitation(&result).map_err(|reason| format!("confirmation_declined: {reason}"))
}

/// Whether the client's answer confirms the operation, or why not.
fn verdict(request: &CallToolRequestParams) -> Result<(), &str> {
    let response = request
        .input_responses
        .as_ref()
        .and_then(|responses| responses.get(CONFIRM_KEY))
        .cloned()
        .ok_or("missing confirmation response")?;
    let elicitation = serde_json::from_value::<ElicitResult>(response).map_err(|_error| {
        // Only the kind is logged: the error can quote the client.
        tracing::warn!(kind = "unusable answer", "a confirmation was not answered");
        "invalid confirmation response"
    })?;
    check_elicitation(&elicitation)
}

/// Whether `elicitation` explicitly accepted and confirmed the operation.
fn check_elicitation(elicitation: &ElicitResult) -> Result<(), &'static str> {
    let confirmed = elicitation
        .content
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|content| content.get(CONFIRM_KEY))
        .and_then(Value::as_bool)
        == Some(true);
    match elicitation.action {
        ElicitationAction::Accept if confirmed => Ok(()),
        ElicitationAction::Accept => Err("accept response did not confirm the operation"),
        ElicitationAction::Decline => Err("client returned the decline action"),
        ElicitationAction::Cancel => Err("client returned the cancel action"),
        _ => Err("client returned an unsupported elicitation action"),
    }
}

/// The confirmation requests already accepted once.
#[derive(Default)]
pub(super) struct ConsumedConfirmations(Mutex<Consumed>);

#[derive(Default)]
struct Consumed {
    ids: HashSet<RequestId>,
    order: VecDeque<RequestId>,
}

impl ConsumedConfirmations {
    /// Spends `id`; false when it was already spent.
    pub(super) fn consume(&self, id: RequestId) -> bool {
        // A panic while holding the lock leaves the set consistent, so a
        // poisoned lock is still usable.
        let mut consumed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !consumed.ids.insert(id) {
            return false;
        }
        consumed.order.push_back(id);
        if consumed.order.len() > CONSUMED_CAPACITY
            && let Some(oldest) = consumed.order.pop_front()
        {
            consumed.ids.remove(&oldest);
        }
        true
    }
}

/// How the connected client can confirm a destructive tool, if at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfirmationChannel {
    /// Client lacks form elicitation or speaks a protocol older than `2025-06-18`.
    None,
    /// Protocol `2026-07-28` or newer with form elicitation: stateless MRTR.
    Mrtr,
    /// Protocol `2025-06-18` through `2025-11-25` with form elicitation.
    LegacyElicitation,
}

pub(super) fn confirmation_channel(context: &RequestContext<RoleServer>) -> ConfirmationChannel {
    let supports_form_elicitation = context
        .client_capabilities()
        .and_then(|capabilities| capabilities.elicitation)
        .is_some_and(|elicitation| elicitation.supports_form());
    if !supports_form_elicitation {
        return ConfirmationChannel::None;
    }
    match context.protocol_version() {
        Some(version) if version >= ProtocolVersion::V_2026_07_28 => ConfirmationChannel::Mrtr,
        Some(version) if version >= ProtocolVersion::V_2025_06_18 => {
            ConfirmationChannel::LegacyElicitation
        }
        Some(_) | None => ConfirmationChannel::None,
    }
}

/// The hex SHA-256 of the arguments' canonical JSON, every object's keys
/// sorted, so the same arguments sent in another key order hash equally.
fn args_fingerprint(arguments: &Value) -> String {
    let mut canonical = arguments.clone();
    canonical.sort_all_objects();
    let encoded = serde_json::to_vec(&canonical).unwrap_or_default();
    Sha256::digest(encoded)
        .iter()
        .flat_map(|byte| [byte / 16, byte % 16])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(name: &str, response: Value) -> CallToolRequestParams {
        CallToolRequestParams::new(name.to_string())
            .with_input_responses(BTreeMap::from([(CONFIRM_KEY.to_string(), response)]))
    }

    fn accept() -> Value {
        json!({"action": "accept", "content": {"confirm": true}})
    }

    fn sealed_for(
        confirmations: &Confirmations,
        request: &CallToolRequestParams,
        arguments: &Value,
    ) -> String {
        let prompt = form_params(&request.name, "Delete it.", arguments).expect("the form builds");
        confirmations
            .request(&request.name, prompt, arguments)
            .expect("confirmation request builds")
            .request_state
            .expect("confirmation state is present")
    }

    #[test]
    fn an_accepted_confirmation_verifies_once() {
        let confirmations = Confirmations::new();
        let request = request("profilarr_delete_database", accept());
        let arguments = json!({"id": 7});
        let sealed = sealed_for(&confirmations, &request, &arguments);

        assert_eq!(confirmations.verify(&sealed, &request, &arguments), Ok(()));
        assert_eq!(
            confirmations.verify(&sealed, &request, &arguments),
            Err("confirmation_replayed: request a new confirmation".to_string())
        );
    }

    #[test]
    fn a_declined_or_unconfirmed_answer_is_declined() {
        let confirmations = Confirmations::new();
        let arguments = json!({"id": 7});
        for (response, reason) in [
            (json!({"action": "decline"}), "decline"),
            (json!({"action": "cancel"}), "cancel"),
            (
                json!({"action": "accept", "content": {"confirm": false}}),
                "accept",
            ),
        ] {
            let request = request("profilarr_delete_database", response);
            let sealed = sealed_for(&confirmations, &request, &arguments);
            let error = confirmations
                .verify(&sealed, &request, &arguments)
                .expect_err("declined");
            assert!(
                error.starts_with("confirmation_declined:") && error.contains(reason),
                "{error}"
            );
        }
    }

    #[test]
    fn each_refusal_names_what_the_client_answered() {
        for (response, reason) in [
            (
                json!({"action": "decline"}),
                "client returned the decline action",
            ),
            (
                json!({"action": "cancel"}),
                "client returned the cancel action",
            ),
            (
                json!({"action": "accept", "content": {"confirm": false}}),
                "accept response did not confirm the operation",
            ),
        ] {
            let request = request("profilarr_delete_database", response);
            assert_eq!(verdict(&request), Err(reason));
        }
    }

    #[test]
    fn the_fingerprint_is_the_hex_sha256_of_the_sorted_arguments() {
        let arguments: Value = serde_json::from_str(r#"{"b":{"d":3,"c":2},"a":1}"#).unwrap();
        assert_eq!(
            args_fingerprint(&arguments),
            "932875ab5b23eb47bb2711f951d85ba23eef4b50c3e2eb6b5f3f9b9ac1217c6b"
        );
    }

    #[test]
    fn tampered_sealed_state_is_rejected() {
        let confirmations = Confirmations::new();
        let request = request("profilarr_delete_database", accept());
        let arguments = json!({"id": 7});
        let mut sealed = sealed_for(&confirmations, &request, &arguments);
        sealed.push('x');

        let error = confirmations
            .verify(&sealed, &request, &arguments)
            .expect_err("tampered state must be rejected");
        assert!(error.starts_with("confirmation_invalid:"), "{error}");
    }

    #[test]
    fn an_expired_confirmation_is_rejected() {
        let confirmations = Confirmations {
            ttl: Duration::from_millis(1),
            ..Confirmations::new()
        };
        let request = request("profilarr_delete_database", accept());
        let arguments = json!({"id": 7});
        let sealed = sealed_for(&confirmations, &request, &arguments);
        std::thread::sleep(Duration::from_millis(20));

        assert_eq!(
            confirmations.verify(&sealed, &request, &arguments),
            Err(
                "confirmation_invalid: stale or invalid confirmation state; call the tool again"
                    .to_string()
            )
        );
    }

    #[test]
    fn state_sealed_for_a_different_tool_is_rejected() {
        let confirmations = Confirmations::new();
        let arguments = json!({"id": 7});
        let sealed = sealed_for(
            &confirmations,
            &request("profilarr_delete_database", accept()),
            &arguments,
        );

        let error = confirmations
            .verify(
                &sealed,
                &request("profilarr_delete_backup", accept()),
                &arguments,
            )
            .expect_err("state must be bound to its tool name");
        assert!(error.starts_with("confirmation_invalid:"), "{error}");
    }

    #[test]
    fn reordered_arguments_still_verify() {
        let confirmations = Confirmations::new();
        let request = request("profilarr_update_backup_settings", accept());
        let first: Value = serde_json::from_str(r#"{"enabled":true,"retention_days":7}"#).unwrap();
        let second: Value = serde_json::from_str(r#"{"retention_days":7,"enabled":true}"#).unwrap();
        let sealed = sealed_for(&confirmations, &request, &first);

        assert_eq!(confirmations.verify(&sealed, &request, &second), Ok(()));
    }

    #[test]
    fn changed_arguments_are_rejected() {
        let confirmations = Confirmations::new();
        let request = request("profilarr_delete_database", accept());
        let sealed = sealed_for(&confirmations, &request, &json!({"id": 7}));

        assert_eq!(
            confirmations.verify(&sealed, &request, &json!({"id": 8})),
            Err("confirmation_invalid: arguments changed between confirmation rounds".to_string())
        );
    }

    fn id(index: usize) -> RequestId {
        let mut id = [0_u8; 16];
        id[..8].copy_from_slice(&index.to_le_bytes());
        id
    }

    #[test]
    fn the_first_spend_of_an_id_succeeds_and_later_ones_fail() {
        let consumed = ConsumedConfirmations::default();
        assert!(consumed.consume(id(1)));
        assert!(!consumed.consume(id(1)));
        assert!(consumed.consume(id(2)));
    }

    #[test]
    fn the_4097th_distinct_id_evicts_the_oldest() {
        let consumed = ConsumedConfirmations::default();
        for index in 0..=4096 {
            assert!(consumed.consume(id(index)), "{index}");
        }

        assert!(!consumed.consume(id(1)), "the second-oldest is still spent");
        assert!(!consumed.consume(id(4096)), "the newest is still spent");
        assert!(consumed.consume(id(0)), "the oldest was forgotten");
    }
}
