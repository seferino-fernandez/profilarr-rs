//! The checks every tool call passes before it runs, in order: the
//! read-only gate, undeclared argument keys, decoding and checking the
//! arguments, then confirmation.
//! Each check runs before anything with an effect, so a malformed call never
//! prompts the user and a refused call never reaches Profilarr.

use rmcp::model::{CallToolRequestParams, ElicitRequestParams, InputRequiredResult};
use serde_json::Value;

use super::arguments::undeclared_key;
use super::catalogue::{ToolEntry, ToolFuture};
use super::confirm::{ConfirmationChannel, form_params};
use super::handler::AppTools;
use crate::config::ConfirmDestructive;

/// What an admitted tool call does next.
pub(super) enum Admitted<'a> {
    /// Run the decoded call.
    Run(ToolFuture<'a>),
    /// Ask a `2026-07-28+` client to confirm in a second round (MRTR).
    ConfirmMrtr(InputRequiredResult),
    /// Ask a `2025-06-18..2025-11-25` client to confirm via `elicitation/create`, then run.
    ConfirmLegacy {
        /// The question to ask.
        prompt: ElicitRequestParams,
        call: ToolFuture<'a>,
    },
}

/// Whether a call must be confirmed before it runs, and over which protocol.
enum Gate {
    Run,
    AskMrtr,
    AskLegacy,
    Refuse,
}

impl AppTools {
    /// Checks `request` for the tool `entry` and decodes its arguments;
    /// `channel` says how the client can answer a confirmation, if at all.
    ///
    /// # Errors
    ///
    /// Returns the tool-error message of the first check that fails.
    pub(super) fn admit(
        &self,
        entry: &ToolEntry,
        mut request: CallToolRequestParams,
        channel: ConfirmationChannel,
    ) -> Result<Admitted<'_>, String> {
        if self.0.read_only && !entry.read_only {
            return Err(format!(
                "read_only: the server runs in read-only mode, and {} modifies Profilarr",
                request.name
            ));
        }
        let arguments = Value::Object(request.arguments.take().unwrap_or_default());
        if let Some(refusal) = undeclared_key(&arguments, &entry.declared_keys) {
            return Err(refusal);
        }
        let call = (entry.prepare)(self, arguments.clone())?;
        match self.gate(entry, channel) {
            Gate::Run => Ok(Admitted::Run(call)),
            Gate::Refuse => Err(format!(
                "confirmation_required: {} is destructive and this client cannot confirm it",
                request.name
            )),
            Gate::AskMrtr => match request.request_state.as_deref() {
                None => Ok(Admitted::ConfirmMrtr(self.0.confirmations.request(
                    &request.name,
                    form_params(&request.name, entry.effect, &arguments)?,
                    &arguments,
                )?)),
                Some(sealed) => {
                    self.0.confirmations.verify(sealed, &request, &arguments)?;
                    Ok(Admitted::Run(call))
                }
            },
            Gate::AskLegacy => Ok(Admitted::ConfirmLegacy {
                prompt: form_params(&request.name, entry.effect, &arguments)?,
                call,
            }),
        }
    }

    fn gate(&self, entry: &ToolEntry, channel: ConfirmationChannel) -> Gate {
        if !entry.needs_confirm {
            return Gate::Run;
        }
        match (self.0.confirm_destructive, channel) {
            (ConfirmDestructive::Off, _)
            | (ConfirmDestructive::Auto, ConfirmationChannel::None) => Gate::Run,
            (ConfirmDestructive::Auto | ConfirmDestructive::Require, ConfirmationChannel::Mrtr) => {
                Gate::AskMrtr
            }
            (
                ConfirmDestructive::Auto | ConfirmDestructive::Require,
                ConfirmationChannel::LegacyElicitation,
            ) => Gate::AskLegacy,
            (ConfirmDestructive::Require, ConfirmationChannel::None) => Gate::Refuse,
        }
    }
}
