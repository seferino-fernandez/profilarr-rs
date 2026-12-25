//! Shared wire spelling, parsing, serialization, and optional CLI and schema
//! support for string enums.
//!
//! `open` enums keep an unrecognized value in `Other` so a response never
//! fails to decode because Profilarr added a state. They are
//! `#[non_exhaustive]`, so naming that state later breaks no caller. `request`
//! enums reject unknown values and inline their value list into a containing
//! schema, so a schema consumer can reject an unknown value before any request
//! is sent.

macro_rules! wire_enum {
    (open $(#[$meta:meta])* $vis:vis enum $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal),+ $(,)?
    }) => {
        $crate::models::wire_enum::wire_enum!(@define [$(#[$meta])* #[non_exhaustive]] $vis $name {
            $($(#[$variant_meta])* $variant => $wire),+
        } {
            /// Keeps a value this client does not recognize exactly as received.
            #[serde(untagged)]
            Other(String),
        } [Self::Other(value) => value.as_str(),] [Self::Other(_) => None,]);

        impl std::str::FromStr for $name {
            type Err = std::convert::Infallible;

            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                Ok(match value {
                    $($wire => Self::$variant,)+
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
    (request $field:literal $(#[$meta:meta])* $vis:vis enum $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal),+ $(,)?
    }) => {
        $crate::models::wire_enum::wire_enum!(@define [$(#[$meta])*] $vis $name {
            $($(#[$variant_meta])* $variant => $wire),+
        } {} [] []);

        impl std::str::FromStr for $name {
            type Err = $crate::Error;

            /// Parses an exact wire spelling.
            ///
            /// # Errors
            ///
            /// Returns [`Error::InvalidInput`](crate::Error::InvalidInput)
            /// naming every accepted spelling for any other value.
            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                match value {
                    $($wire => Ok(Self::$variant),)+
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
                true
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
        $($(#[$variant_meta:meta])* $variant:ident => $wire:literal),+
    } {$($other:tt)*} [$($as_str:tt)*] [$($possible:tt)*]) => {
        $($meta)*
        #[derive(serde::Serialize, serde::Deserialize)]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                #[serde(rename = $wire)]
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
                    $(Self::$variant => Some(clap::builder::PossibleValue::new($wire)),)+
                    $($possible)*
                }
            }
        }
    };
}

pub(crate) use wire_enum;

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use serde_json::json;

    use crate::Error;

    super::wire_enum! {
        open
        #[derive(Clone, Debug, Default, Eq, PartialEq)]
        enum Phase {
            #[default]
            Idle => "idle",
            InProgress => "in_progress",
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
    fn open_form_round_trips_known_values() {
        let phase: Phase = serde_json::from_value(json!("in_progress")).unwrap();
        assert_eq!(phase, Phase::InProgress);
        assert_eq!("in_progress".parse::<Phase>(), Ok(Phase::InProgress));
        assert_eq!(serde_json::to_value(&phase).unwrap(), json!("in_progress"));
        assert_eq!(Phase::default().to_string(), "idle");
    }

    #[test]
    fn request_form_rejects_unknown_values_with_invalid_input() {
        assert_matches!(
            "Fast".parse::<Mode>(),
            Err(Error::InvalidInput { field: "mode", message })
                if message == "\"Fast\" is not one of fast, slow"
        );
        serde_json::from_value::<Mode>(json!("Fast")).unwrap_err();
    }

    #[test]
    fn request_form_round_trips_known_values() {
        assert_eq!("slow".parse::<Mode>().unwrap(), Mode::Slow);
        assert_eq!(
            serde_json::from_value::<Mode>(json!("fast")).unwrap(),
            Mode::Fast
        );
        assert_eq!(serde_json::to_value(Mode::Slow).unwrap(), json!("slow"));
        assert_eq!(Mode::Slow.as_str(), "slow");
    }

    #[cfg(feature = "clap")]
    #[test]
    fn value_enum_offers_known_spellings() {
        use clap::ValueEnum;

        assert_eq!(Phase::value_variants(), &[Phase::Idle, Phase::InProgress]);
        assert_eq!(Phase::Other("paused".into()).to_possible_value(), None);
        let names: Vec<_> = Mode::value_variants()
            .iter()
            .filter_map(ValueEnum::to_possible_value)
            .map(|value| value.get_name().to_owned())
            .collect();
        assert_eq!(names, ["fast", "slow"]);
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
            serde_json::to_value(schemars::schema_for!(Mode)).unwrap()["enum"],
            json!(["fast", "slow"])
        );
        assert!(!Phase::inline_schema());
        assert!(Mode::inline_schema());
        assert_eq!(Mode::schema_name(), "Mode");
        assert_eq!(Phase::schema_name(), "Phase");
    }
}
