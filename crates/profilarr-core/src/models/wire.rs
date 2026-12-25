//! Serde adapters for wire encodings that differ from their Rust types.

/// Maps a flag Profilarr sends as the integer `0` or `1` to a Rust `bool`.
///
/// Decoding accepts only `0` and `1`; any other value is a decode error,
/// with no fallback. The field serializes as a plain `bool`, so front ends
/// see `true` or `false`. Use with
/// `#[serde(deserialize_with = "crate::models::wire::flag::deserialize")]`
/// and, under the `schema` feature,
/// `#[schemars(schema_with = "crate::models::wire::flag::schema")]`.
pub(crate) mod flag {
    use serde::de::{Error, Unexpected};
    use serde::{Deserialize, Deserializer};

    /// Decodes the wire integer `0` as `false` and `1` as `true`.
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<bool, D::Error> {
        match i64::deserialize(deserializer)? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(D::Error::invalid_value(
                Unexpected::Signed(other),
                &"the wire flag 0 or 1",
            )),
        }
    }

    /// Describes the decoded wire integer, or the serialized boolean when the
    /// generator describes serialization.
    #[cfg(feature = "schema")]
    pub(crate) fn schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        if generator.contract().is_serialize() {
            schemars::json_schema!({ "type": "boolean" })
        } else {
            schemars::json_schema!({ "type": "integer", "enum": [0, 1] })
        }
    }
}

/// Sends an optional secret's plain text in a request body.
///
/// [`SecretString`](crate::SecretString) deliberately has no `Serialize`, so
/// a secret reaches the wire only through a field that opts in with
/// `#[serde(serialize_with = "crate::models::wire::exposed_secret::serialize")]`.
pub(crate) mod exposed_secret {
    use secrecy::{ExposeSecret, SecretString};
    use serde::Serializer;

    /// Serializes the secret's text, or `None` as `null`.
    #[expect(
        clippy::ref_option,
        reason = "serde's serialize_with passes the field by reference"
    )]
    pub(crate) fn serialize<S: Serializer>(
        secret: &Option<SecretString>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match secret {
            Some(secret) => serializer.serialize_some(secret.expose_secret()),
            None => serializer.serialize_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};
    use serde_json::json;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
    struct Flagged {
        #[serde(deserialize_with = "super::flag::deserialize")]
        #[cfg_attr(feature = "schema", schemars(schema_with = "super::flag::schema"))]
        flag: bool,
    }

    #[test]
    fn flag_decodes_zero_and_one_and_serializes_a_bool() {
        for (wire, value) in [(0, false), (1, true)] {
            let decoded: Flagged = serde_json::from_value(json!({ "flag": wire })).unwrap();
            assert_eq!(decoded, Flagged { flag: value });
            assert_eq!(
                serde_json::to_value(&decoded).unwrap(),
                json!({ "flag": value })
            );
        }
    }

    #[test]
    fn flag_rejects_other_integers_naming_the_accepted_ones() {
        for wire in [2, -1] {
            let error = serde_json::from_value::<Flagged>(json!({ "flag": wire })).unwrap_err();
            assert!(error.to_string().contains("0 or 1"), "{error}");
        }
    }

    #[test]
    fn flag_rejects_values_that_are_not_integers() {
        for wire in [json!(true), json!("1")] {
            serde_json::from_value::<Flagged>(json!({ "flag": wire })).unwrap_err();
        }
    }

    #[cfg(feature = "schema")]
    #[test]
    fn flag_schema_follows_the_generator_contract() {
        use schemars::generate::SchemaSettings;

        let decode = serde_json::to_value(schemars::schema_for!(Flagged)).unwrap();
        assert_eq!(
            decode["properties"]["flag"],
            json!({ "type": "integer", "enum": [0, 1] })
        );
        let encode = SchemaSettings::default()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<Flagged>();
        assert_eq!(
            serde_json::to_value(encode).unwrap()["properties"]["flag"],
            json!({ "type": "boolean" })
        );
    }
}
