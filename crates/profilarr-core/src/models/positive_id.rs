//! Defines the positive integer identifier newtypes.

macro_rules! positive_id {
    ($(#[$meta:meta])* $name:ident, $field:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        pub struct $name(std::num::NonZeroU64);

        impl $name {
            /// Returns the identifier as an unsigned integer.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0.get()
            }
        }

        impl TryFrom<i64> for $name {
            type Error = $crate::Error;

            /// Accepts any value greater than zero.
            ///
            /// # Errors
            ///
            #[doc = concat!("Returns [`Error::InvalidInput`](crate::Error::InvalidInput) with the field `", $field, "`")]
            /// when `value` is zero or negative.
            fn try_from(value: i64) -> $crate::Result<Self> {
                $crate::models::id::non_zero_id($field, value).map(Self)
            }
        }

        impl std::str::FromStr for $name {
            type Err = $crate::Error;

            /// Parses a decimal integer greater than zero.
            ///
            /// # Errors
            ///
            #[doc = concat!("Returns [`Error::InvalidInput`](crate::Error::InvalidInput) with the field `", $field, "`")]
            /// when `value` is not a positive integer.
            fn from_str(value: &str) -> $crate::Result<Self> {
                $crate::models::id::parse_non_zero_id($field, value).map(Self)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(formatter)
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({ "type": "integer", "minimum": 1 })
            }
        }
    };
}

pub(crate) use positive_id;
