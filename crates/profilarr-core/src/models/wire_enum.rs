//! Shared wire spelling, parsing, serialization, and optional CLI and schema
//! support for string enums.
//!
//! `open` enums keep an unrecognized value in `Other` so a response never
//! fails to decode because Profilarr added a state. They are
//! `#[non_exhaustive]`, so naming that state later breaks no caller. `closed` enums reject
//! unknown values. `request` enums are closed and inline their closed value
//! list into a containing schema, so a schema consumer can reject an unknown
//! value before any request is sent.
//!
//! Each variant names its wire spelling and, after `|`, any aliases that
//! decode to it; the variant always serializes as its first spelling.

macro_rules! wire_enum {
    (open $(#[$meta:meta])* $vis:vis enum $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal $(| $alias:literal)*),+ $(,)?
    }) => {
        $crate::models::wire_enum::wire_enum!(@define [$(#[$meta])* #[non_exhaustive]] $vis $name {
            $($(#[$variant_meta])* $variant => $wire $(| $alias)*),+
        } {
            /// Keeps a value this client does not recognize exactly as received.
            #[serde(untagged)]
            Other(String),
        } [Self::Other(value) => value.as_str(),] [Self::Other(_) => None,]);

        impl std::str::FromStr for $name {
            type Err = std::convert::Infallible;

            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                Ok(match value {
                    $($wire $(| $alias)* => Self::$variant,)+
                    other => Self::Other(other.to_owned()),
                })
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                std::borrow::Cow::Borrowed(stringify!($name))
            }

            fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "examples": [$($wire),+],
                })
            }
        }
    };
    (closed $field:literal $(#[$meta:meta])* $vis:vis enum $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal $(| $alias:literal)*),+ $(,)?
    }) => {
        $crate::models::wire_enum::wire_enum!(@closed $field false [$(#[$meta])*] $vis $name {
            $($(#[$variant_meta])* $variant => $wire $(| $alias)*),+
        });
    };
    (request $field:literal $(#[$meta:meta])* $vis:vis enum $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal $(| $alias:literal)*),+ $(,)?
    }) => {
        $crate::models::wire_enum::wire_enum!(@closed $field true [$(#[$meta])*] $vis $name {
            $($(#[$variant_meta])* $variant => $wire $(| $alias)*),+
        });
    };
    (@closed $field:literal $inline:literal [$($meta:tt)*] $vis:vis $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal $(| $alias:literal)*),+
    }) => {
        $crate::models::wire_enum::wire_enum!(@define [$($meta)*] $vis $name {
            $($(#[$variant_meta])* $variant => $wire $(| $alias)*),+
        } {} [] []);

        impl std::str::FromStr for $name {
            type Err = $crate::Error;

            /// Parses an exact wire spelling or alias.
            ///
            /// # Errors
            ///
            /// Returns [`Error::InvalidInput`](crate::Error::InvalidInput)
            /// naming every accepted spelling for any other value.
            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                match value {
                    $($wire $(| $alias)* => Ok(Self::$variant),)+
                    _ => Err($crate::Error::InvalidInput {
                        field: $field,
                        message: format!(
                            "{value:?} is not one of {}",
                            [$($wire),+].join(", "),
                        ),
                    }),
                }
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                $inline
            }

            fn schema_name() -> std::borrow::Cow<'static, str> {
                std::borrow::Cow::Borrowed(stringify!($name))
            }

            fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "enum": [$($wire),+],
                })
            }
        }
    };
    (@define [$($meta:tt)*] $vis:vis $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal $(| $alias:literal)*),+
    } {$($other:tt)*} [$($as_str:tt)*] [$($possible:tt)*]) => {
        $($meta)*
        #[derive(serde::Serialize, serde::Deserialize)]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                #[serde(rename = $wire $(, alias = $alias)*)]
                $variant,
            )+
            $($other)*
        }

        impl $name {
            /// Returns the exact Profilarr wire spelling.
            #[must_use]
            $vis fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    $($as_str)*
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        #[cfg(feature = "clap")]
        impl clap::ValueEnum for $name {
            fn value_variants<'a>() -> &'a [Self] {
                &[$(Self::$variant,)+]
            }

            fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
                match self {
                    $(Self::$variant => Some(
                        clap::builder::PossibleValue::new($wire)$(.alias($alias))*
                    ),)+
                    $($possible)*
                }
            }
        }
    };
}

pub(crate) use wire_enum;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Error;

    super::wire_enum! {
        open
        #[derive(Clone, Debug, Default, Eq, PartialEq)]
        enum Phase {
            #[default]
            Idle => "idle",
            InProgress => "in_progress" | "inProgress" | "running",
        }
    }

    super::wire_enum! {
        closed "phase"
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        enum StrictPhase {
            Idle => "idle",
            InProgress => "in_progress" | "inProgress",
        }
    }

    super::wire_enum! {
        request "mode"
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        enum Mode {
            Fast => "fast",
            Slow => "slow",
        }
    }

    #[test]
    fn open_form_keeps_an_unknown_value_and_sends_it_back_unchanged() {
        let phase: Phase = serde_json::from_value(json!("paused")).unwrap();
        assert_eq!(phase, Phase::Other("paused".into()));
        assert_eq!(phase.as_str(), "paused");
        assert_eq!(phase.to_string(), "paused");
        assert_eq!(serde_json::to_value(&phase).unwrap(), json!("paused"));
        assert_eq!("paused".parse::<Phase>(), Ok(phase));
    }

    #[test]
    fn open_form_decodes_aliases_and_sends_the_primary_spelling() {
        for wire in ["in_progress", "inProgress", "running"] {
            let phase: Phase = serde_json::from_value(json!(wire)).unwrap();
            assert_eq!(phase, Phase::InProgress, "{wire}");
            assert_eq!(wire.parse::<Phase>(), Ok(Phase::InProgress), "{wire}");
            assert_eq!(serde_json::to_value(&phase).unwrap(), json!("in_progress"));
        }
        assert_eq!(Phase::Idle.to_string(), "idle");
        assert_eq!(Phase::default(), Phase::Idle);
    }

    #[test]
    fn closed_forms_reject_unknown_values_with_invalid_input() {
        let error = "paused".parse::<StrictPhase>().unwrap_err();
        assert!(
            matches!(&error, Error::InvalidInput { field: "phase", message }
                if message == "\"paused\" is not one of idle, in_progress"),
            "{error}"
        );
        let request_error = "Fast".parse::<Mode>().unwrap_err();
        assert!(
            matches!(&request_error, Error::InvalidInput { field: "mode", message }
                if message == "\"Fast\" is not one of fast, slow"),
            "{request_error}"
        );
        serde_json::from_value::<StrictPhase>(json!("paused")).unwrap_err();
        serde_json::from_value::<Mode>(json!("Fast")).unwrap_err();
    }

    #[test]
    fn closed_forms_round_trip_known_values_and_aliases() {
        assert_eq!(
            "inProgress".parse::<StrictPhase>().unwrap(),
            StrictPhase::InProgress
        );
        assert_eq!(
            serde_json::from_value::<StrictPhase>(json!("inProgress")).unwrap(),
            StrictPhase::InProgress
        );
        assert_eq!(
            serde_json::to_value(StrictPhase::InProgress).unwrap(),
            json!("in_progress")
        );
        assert_eq!(StrictPhase::Idle.to_string(), "idle");
        assert_eq!("slow".parse::<Mode>().unwrap(), Mode::Slow);
        assert_eq!(Mode::Slow.as_str(), "slow");
    }

    #[cfg(feature = "clap")]
    #[test]
    fn value_enum_offers_known_spellings_with_aliases() {
        use clap::ValueEnum;

        assert_eq!(Phase::value_variants(), &[Phase::Idle, Phase::InProgress]);
        assert_eq!(Phase::Other("paused".into()).to_possible_value(), None);
        assert_eq!(Phase::from_str("running", false), Ok(Phase::InProgress));
        let names: Vec<_> = Mode::value_variants()
            .iter()
            .filter_map(ValueEnum::to_possible_value)
            .map(|value| value.get_name().to_owned())
            .collect();
        assert_eq!(names, ["fast", "slow"]);
        assert_eq!(
            StrictPhase::from_str("inProgress", false),
            Ok(StrictPhase::InProgress)
        );
    }

    #[cfg(feature = "schema")]
    #[test]
    fn schemas_list_known_spellings_as_examples_or_a_closed_enum() {
        use schemars::JsonSchema;

        assert_eq!(
            serde_json::to_value(schemars::schema_for!(Phase)).unwrap()["examples"],
            json!(["idle", "in_progress"])
        );
        assert_eq!(
            serde_json::to_value(schemars::schema_for!(StrictPhase)).unwrap()["enum"],
            json!(["idle", "in_progress"])
        );
        assert!(!StrictPhase::inline_schema());
        assert!(Mode::inline_schema());
        assert_eq!(Mode::schema_name(), "Mode");
        assert_eq!(Phase::schema_name(), "Phase");
    }
}
