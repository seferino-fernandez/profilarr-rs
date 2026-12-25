//! Linked configuration databases, conflict policies, and mutation inputs.
//!
//! [`DatabaseInstance`] represents a configured repository with credentials
//! removed. Use [`CreateDatabaseInput`] to link one and [`UpdateDatabaseInput`]
//! to change selected settings. [`ConflictStrategy`] chooses how local
//! customizations and upstream changes are reconciled, and
//! [`CurrentConflictStrategy`] reports the choice in effect.

use jiff::Timestamp;
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};

use super::wire_enum::wire_enum;
use crate::SecretString;
use crate::models::{DatabaseId, JobId};

wire_enum! {
    request "conflict_strategy"
    /// Selects how Profilarr reconciles local customizations with upstream changes.
    ///
    /// Parsing accepts only the exact lowercase wire spelling.
    ///
    /// ```
    /// use std::assert_matches;
    ///
    /// use profilarr_core::{Error, models::ConflictStrategy};
    ///
    /// let value = ConflictStrategy::Override;
    /// assert_eq!(value.to_string().parse::<ConflictStrategy>()?, value);
    /// assert_matches!("Override".parse::<ConflictStrategy>(), Err(Error::InvalidInput { .. }));
    /// # Ok::<(), Error>(())
    /// ```
    #[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
    pub enum ConflictStrategy {
        /// Applies upstream values over conflicting local customizations.
        #[default]
        Override => "override",
        /// Aligns local customizations with the incoming upstream values.
        Align => "align",
        /// Leaves each conflict for an explicit operator decision.
        Ask => "ask",
    }
}

wire_enum! {
    open
    /// Reports how a linked database reconciles local customizations with
    /// upstream changes.
    ///
    /// A request takes the strict [`ConflictStrategy`] instead; parse one from
    /// [`Self::as_str`] to send a reported strategy back.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum CurrentConflictStrategy {
        /// Applies upstream values over conflicting local customizations.
        #[default]
        Override => "override",
        /// Aligns local customizations with the incoming upstream values.
        Align => "align",
        /// Leaves each conflict for an explicit operator decision.
        Ask => "ask",
    }
}

/// Describes a linked configuration repository without exposing its credentials.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool mirrors one independent Profilarr wire flag (auto_pull, enabled, is_private, local_ops_enabled, hasPat); the fields are not states of one machine"
)]
pub struct DatabaseInstance {
    /// Identifies the linked database in Profilarr's local store.
    pub id: Option<DatabaseId>,
    /// Provides the stable UUID that identifies the linked database.
    pub uuid: String,
    /// Provides the unique operator-facing database name.
    pub name: String,
    /// Provides the Git repository cloned by Profilarr.
    pub repository_url: String,
    /// Sets the automatic synchronization interval in minutes, with `0` meaning manual only.
    pub sync_strategy: i64,
    /// Indicates automatic pulling; Profilarr sends `0` or `1`, which decode to a `bool`.
    #[serde(deserialize_with = "crate::models::wire::flag::deserialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(schema_with = "crate::models::wire::flag::schema")
    )]
    pub auto_pull: bool,
    /// Indicates activation; Profilarr sends `0` or `1`, which decode to a `bool`.
    #[serde(deserialize_with = "crate::models::wire::flag::deserialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(schema_with = "crate::models::wire::flag::schema")
    )]
    pub enabled: bool,
    /// Indicates a private repository; Profilarr sends `0` or `1`, which decode to a `bool`.
    #[serde(deserialize_with = "crate::models::wire::flag::deserialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(schema_with = "crate::models::wire::flag::schema")
    )]
    pub is_private: bool,
    /// Indicates forced local user operations; Profilarr sends `0` or `1`, which decode to a `bool`.
    #[serde(deserialize_with = "crate::models::wire::flag::deserialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(schema_with = "crate::models::wire::flag::schema")
    )]
    pub local_ops_enabled: bool,
    /// Provides the Git author name for commits when configured.
    pub git_user_name: Option<String>,
    /// Provides the Git author email for commits when configured.
    pub git_user_email: Option<String>,
    /// Reports how synchronization handles local and upstream conflicts.
    pub conflict_strategy: CurrentConflictStrategy,
    /// Records the last successful synchronization time, or remains absent before success.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub last_synced_at: Option<Timestamp>,
    /// Records when Profilarr linked the database.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub created_at: Timestamp,
    /// Records when Profilarr last updated the database configuration.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub updated_at: Timestamp,
    /// Indicates whether Profilarr has a personal access token without exposing it.
    #[serde(rename = "hasPat")]
    pub has_pat: bool,
}

/// Configures a repository to link as a Profilarr database.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Serialize)]
pub struct CreateDatabaseInput {
    /// Sets the unique operator-facing database name, without control
    /// characters.
    pub name: String,
    /// Selects the Git repository to clone.
    pub repository_url: String,
    /// Selects a branch. When absent, Profilarr uses `v2` for
    /// `Dictionarry-Hub/database` and the remote's default branch for any
    /// other repository.
    pub branch: Option<String>,
    /// Supplies a personal access token for private access or pushes. Profilarr
    /// then also requires [`Self::git_user_name`] and [`Self::git_user_email`].
    #[serde(serialize_with = "crate::models::wire::exposed_secret::serialize")]
    pub personal_access_token: Option<SecretString>,
    /// Supplies the Git author name required when a token is present.
    pub git_user_name: Option<String>,
    /// Supplies the Git author email required when a token is present.
    pub git_user_email: Option<String>,
    /// Sets the automatic synchronization interval in minutes, with `0` meaning manual only.
    pub sync_strategy: i64,
    /// Controls whether Profilarr automatically pulls repository updates.
    pub auto_pull: bool,
    /// Forces writes into local user operations. Profilarr requires
    /// [`Self::personal_access_token`] with it.
    pub local_ops_enabled: bool,
    /// Controls reconciliation when local customizations conflict with upstream changes.
    /// Omit to use Profilarr's `override` default. With a personal access token,
    /// an explicit strategy requires [`Self::local_ops_enabled`] to be true.
    pub conflict_strategy: Option<ConflictStrategy>,
}

impl CreateDatabaseInput {
    /// Creates an input that uses manual synchronization and the server's conflict default.
    ///
    /// Automatic pulls and local user operations start disabled. Profilarr picks
    /// the branch until [`Self::branch`] is set. The conflict strategy is
    /// omitted so Profilarr applies its `override` default.
    ///
    /// # Examples
    ///
    /// ```
    /// use profilarr_core::models::CreateDatabaseInput;
    ///
    /// let input = CreateDatabaseInput::new(
    ///     "Dictionarry",
    ///     "https://github.com/Dictionarry-Hub/database",
    /// );
    ///
    /// assert_eq!(input.name, "Dictionarry");
    /// assert_eq!(input.sync_strategy, 0);
    /// assert!(!input.auto_pull);
    /// assert_eq!(input.conflict_strategy, None);
    /// ```
    #[must_use]
    pub fn new(name: impl Into<String>, repository_url: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            repository_url: repository_url.into(),
            branch: None,
            personal_access_token: None,
            git_user_name: None,
            git_user_email: None,
            sync_strategy: 0,
            auto_pull: false,
            local_ops_enabled: false,
            conflict_strategy: None,
        }
    }
}

/// Rejects a database name holding a control character. Profilarr would store
/// it, and the name would look like another one without matching it.
pub(crate) fn check_name(name: &str) -> crate::Result<()> {
    if name.contains(char::is_control) {
        return Err(crate::Error::InvalidInput {
            field: "name",
            message: "must not contain control characters".to_string(),
        });
    }
    Ok(())
}

/// Rejects a negative synchronization interval; `0` means manual only.
pub(crate) fn check_sync_strategy(minutes: i64) -> crate::Result<()> {
    if minutes < 0 {
        return Err(crate::Error::InvalidInput {
            field: "sync_strategy",
            message: format!("{minutes} is negative; use 0 for manual synchronization"),
        });
    }
    Ok(())
}

/// Rejects a blank personal access token, which Profilarr would treat as none
/// at all without saying so.
pub(crate) fn check_personal_access_token(token: Option<&SecretString>) -> crate::Result<()> {
    if token.is_some_and(|token| token.expose_secret().trim().is_empty()) {
        return Err(crate::Error::InvalidInput {
            field: "personal_access_token",
            message: "must not be blank".to_string(),
        });
    }
    Ok(())
}

/// Changes only the linked-database settings whose fields are present.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Serialize)]
pub struct UpdateDatabaseInput {
    /// Replaces the unique operator-facing database name when present; it must
    /// not contain control characters.
    pub name: Option<String>,
    /// Replaces the personal access token when present. Profilarr then also
    /// requires [`Self::git_user_name`] or [`Self::git_user_email`].
    #[serde(serialize_with = "crate::models::wire::exposed_secret::serialize")]
    pub personal_access_token: Option<SecretString>,
    /// Replaces the Git author name when present.
    pub git_user_name: Option<String>,
    /// Replaces the Git author email when present.
    pub git_user_email: Option<String>,
    /// Replaces the synchronization interval, with `0` meaning manual only.
    pub sync_strategy: Option<i64>,
    /// Enables or disables automatic pulls when present.
    pub auto_pull: Option<bool>,
    /// Enables or disables forced local user operations when present. To
    /// enable them, Profilarr requires [`Self::personal_access_token`] in the
    /// same update, even when the database already has one.
    pub local_ops_enabled: Option<bool>,
    /// Replaces the conflict policy when present. Together with
    /// [`Self::personal_access_token`], Profilarr also requires
    /// [`Self::local_ops_enabled`] to be true.
    pub conflict_strategy: Option<ConflictStrategy>,
}

impl UpdateDatabaseInput {
    /// Checks that at least one database field is present and that each one
    /// can be sent.
    ///
    /// ```
    /// use std::assert_matches;
    ///
    /// use profilarr_core::{Error, models::UpdateDatabaseInput};
    ///
    /// let input = UpdateDatabaseInput { auto_pull: Some(false), ..Default::default() };
    /// input.validate()?;
    /// assert_matches!(UpdateDatabaseInput::default().validate(), Err(Error::InvalidInput { field: "database update", .. }));
    /// # Ok::<(), Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::InvalidInput`] with field database update when
    /// no field is present, with field `name` when the name contains a control
    /// character, with field `personal_access_token` when the token is blank,
    /// or with field `sync_strategy` when the interval is negative.
    pub fn validate(&self) -> crate::Result<()> {
        if self.name.is_none()
            && self.personal_access_token.is_none()
            && self.git_user_name.is_none()
            && self.git_user_email.is_none()
            && self.sync_strategy.is_none()
            && self.auto_pull.is_none()
            && self.local_ops_enabled.is_none()
            && self.conflict_strategy.is_none()
        {
            return Err(crate::Error::InvalidInput {
                field: "database update",
                message: "at least one field must be provided".to_string(),
            });
        }
        self.name.as_deref().map_or(Ok(()), check_name)?;
        check_personal_access_token(self.personal_access_token.as_ref())?;
        self.sync_strategy.map_or(Ok(()), check_sync_strategy)
    }
}

/// Identifies the asynchronous job queued to synchronize a linked database.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SyncTriggerResponse {
    /// Identifies the job to poll through the jobs API.
    pub job_id: Option<JobId>,
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;

    /// A `DatabaseInstance` as `GET /api/v1/databases/{id}` returns it.
    fn database_wire() -> serde_json::Value {
        serde_json::json!({
            "id": 7,
            "uuid": "936DA01F-9ABD-4D9D-80C7-02AF85C822A8",
            "name": "Dictionarry",
            "repository_url": "https://github.com/Dictionarry-Hub/database",
            "sync_strategy": 60,
            "auto_pull": 1,
            "enabled": 1,
            "is_private": 0,
            "local_ops_enabled": 0,
            "git_user_name": "Profilarr",
            "git_user_email": "profilarr@example.test",
            "conflict_strategy": "override",
            "last_synced_at": "2026-07-21T12:30:00Z",
            "created_at": "2026-07-21T12:00:00Z",
            "updated_at": "2026-07-21T12:00:00Z",
            "hasPat": false
        })
    }

    #[test]
    fn database_reads_sqlite_timestamps_and_omits_absent_fields() {
        let mut body = database_wire();
        body["created_at"] = serde_json::json!("2026-07-21 12:00:00");
        body["updated_at"] = serde_json::json!("2026-07-22 08:15:30");
        body["last_synced_at"] = serde_json::json!("2026-07-22 08:15:30");
        body["git_user_name"] = serde_json::Value::Null;
        body.as_object_mut().unwrap().remove("git_user_email");
        let database: DatabaseInstance = serde_json::from_value(body).unwrap();
        let wire = serde_json::to_value(&database).unwrap();
        assert_eq!(wire["created_at"], "2026-07-21T12:00:00Z");
        assert_eq!(wire["updated_at"], "2026-07-22T08:15:30Z");
        assert_eq!(wire["last_synced_at"], "2026-07-22T08:15:30Z");
        assert!(wire.get("git_user_name").is_none(), "{wire}");
        assert!(wire.get("git_user_email").is_none(), "{wire}");
    }

    #[test]
    fn database_keeps_a_conflict_strategy_this_client_does_not_know() {
        let mut body = database_wire();
        body["conflict_strategy"] = serde_json::json!("merge");
        let database: DatabaseInstance = serde_json::from_value(body).unwrap();
        assert_eq!(database.conflict_strategy.to_string(), "merge");
        assert_eq!(
            serde_json::to_value(&database).unwrap()["conflict_strategy"],
            "merge"
        );
    }

    #[test]
    fn personal_access_token_is_sent_on_the_wire_but_hidden_from_debug() {
        let mut create = CreateDatabaseInput::new("db", "https://example.test/repo");
        create.personal_access_token = Some(SecretString::from("ghp_sentinel"));
        let update = UpdateDatabaseInput {
            personal_access_token: Some(SecretString::from("ghp_sentinel")),
            ..UpdateDatabaseInput::default()
        };
        for (body, debug) in [
            (
                serde_json::to_value(&create).unwrap(),
                format!("{create:?}"),
            ),
            (
                serde_json::to_value(&update).unwrap(),
                format!("{update:?}"),
            ),
        ] {
            assert_eq!(body["personal_access_token"], "ghp_sentinel");
            assert!(!debug.contains("ghp_sentinel"), "{debug}");
        }
        let without = serde_json::to_value(UpdateDatabaseInput {
            name: Some("db".into()),
            ..UpdateDatabaseInput::default()
        })
        .unwrap();
        assert!(without.get("personal_access_token").is_none(), "{without}");
    }

    const FLAGS: [&str; 4] = ["auto_pull", "enabled", "is_private", "local_ops_enabled"];

    #[test]
    fn database_flags_decode_zero_and_one_and_serialize_booleans() {
        for flag in FLAGS {
            for (wire, value) in [(0, false), (1, true)] {
                let mut body = database_wire();
                body[flag] = serde_json::json!(wire);
                let database: DatabaseInstance = serde_json::from_value(body.clone()).unwrap();
                let flags = [
                    database.auto_pull,
                    database.enabled,
                    database.is_private,
                    database.local_ops_enabled,
                ];
                let decoded = FLAGS
                    .iter()
                    .zip(flags)
                    .find_map(|(name, decoded)| (*name == flag).then_some(decoded));
                assert_eq!(decoded, Some(value), "{flag}={wire}");
                let mut expected = body;
                for name in FLAGS {
                    expected[name] = serde_json::json!(expected[name] == 1);
                }
                assert_eq!(serde_json::to_value(&database).unwrap(), expected);
            }
        }
    }

    #[test]
    fn database_flags_reject_other_integers() {
        for flag in FLAGS {
            for wire in [
                serde_json::json!(2),
                serde_json::json!(-1),
                serde_json::json!(true),
            ] {
                let mut body = database_wire();
                body[flag] = wire;
                serde_json::from_value::<DatabaseInstance>(body).unwrap_err();
            }
        }
    }

    #[test]
    fn database_id_rejects_zero_and_negative_values() {
        for value in [0, -1, i64::MIN] {
            assert_matches!(
                DatabaseId::try_from(value),
                Err(crate::Error::InvalidInput {
                    field: "database id",
                    ..
                })
            );
            assert_matches!(
                value.to_string().parse::<DatabaseId>(),
                Err(crate::Error::InvalidInput {
                    field: "database id",
                    ..
                })
            );
            serde_json::from_value::<DatabaseId>(serde_json::json!(value)).unwrap_err();
        }
        for value in ["", "abc", "1.5", "+-1"] {
            let error = value.parse::<DatabaseId>().unwrap_err();
            assert!(error.to_string().contains(&format!("{value:?}")));
        }
    }

    #[test]
    fn database_id_round_trips_as_a_plain_integer() {
        for value in [1, 7, i64::MAX] {
            let id = DatabaseId::try_from(value).unwrap();
            assert_eq!(id.get(), value.unsigned_abs());
            assert_eq!(id.to_string(), value.to_string());
            assert_eq!(id.to_string().parse::<DatabaseId>().unwrap(), id);
            let wire = serde_json::to_value(id).unwrap();
            assert_eq!(wire, serde_json::json!(value));
            assert_eq!(serde_json::from_value::<DatabaseId>(wire).unwrap(), id);
        }
    }

    #[cfg(feature = "schema")]
    #[test]
    fn database_id_schema_is_a_positive_integer() {
        use schemars::JsonSchema;

        let schema = serde_json::to_value(schemars::schema_for!(DatabaseId)).unwrap();
        assert_eq!(schema["type"], "integer");
        assert_eq!(schema["minimum"], 1);
        assert_eq!(DatabaseId::schema_name(), "DatabaseId");
        // Inlined into each containing model instead of referenced from `$defs`.
        let database = serde_json::to_value(schemars::schema_for!(DatabaseInstance)).unwrap();
        assert_eq!(
            database["properties"]["id"]["type"],
            serde_json::json!(["integer", "null"])
        );
        assert_eq!(database["properties"]["id"]["minimum"], 1);
    }

    #[test]
    fn conflict_strategy_round_trips_every_wire_spelling() {
        for value in [
            ConflictStrategy::Override,
            ConflictStrategy::Align,
            ConflictStrategy::Ask,
        ] {
            assert_eq!(
                value.to_string().parse::<ConflictStrategy>().unwrap(),
                value
            );
            assert_eq!(
                serde_json::to_value(value).unwrap(),
                serde_json::json!(value.as_str())
            );
        }
    }

    #[test]
    fn conflict_strategy_rejects_non_wire_spellings() {
        for value in ["Override", "", "never"] {
            let error = value.parse::<ConflictStrategy>().unwrap_err();
            assert_matches!(
                &error,
                crate::Error::InvalidInput {
                    field: "conflict_strategy",
                    ..
                }
            );
            let message = error.to_string();
            assert!(message.contains(&format!("{value:?}")));
            for variant in [
                ConflictStrategy::Override,
                ConflictStrategy::Align,
                ConflictStrategy::Ask,
            ] {
                assert!(message.contains(variant.as_str()));
            }
        }
    }

    #[test]
    fn database_update_requires_a_field() {
        assert_matches!(
            UpdateDatabaseInput::default().validate(),
            Err(crate::Error::InvalidInput {
                field: "database update",
                ..
            })
        );
    }

    #[test]
    fn database_update_accepts_each_field_alone() {
        for input in [
            UpdateDatabaseInput {
                name: Some(String::new()),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                personal_access_token: Some(SecretString::from("test-token")),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                git_user_name: Some(String::new()),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                git_user_email: Some(String::new()),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                sync_strategy: Some(0),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                auto_pull: Some(false),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                local_ops_enabled: Some(false),
                ..UpdateDatabaseInput::default()
            },
            UpdateDatabaseInput {
                conflict_strategy: Some(ConflictStrategy::Ask),
                ..UpdateDatabaseInput::default()
            },
        ] {
            input.validate().unwrap();
        }
    }
}
