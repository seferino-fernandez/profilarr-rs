//! Validates the Profilarr base URL once, before any client uses it.

use std::fmt;
use std::str::FromStr;

use url::Url;

use crate::{ConfigError, Error, Result};

/// Holds a validated Profilarr base URL.
///
/// Every constructor accepts only an absolute `http` or `https` URL that can
/// host API routes and carries no user information. The query and fragment
/// are dropped and the path ends in exactly one `/`, so API routes are
/// appended below any path prefix.
///
/// # Examples
///
/// ```
/// use profilarr_core::BaseUrl;
///
/// let url = BaseUrl::parse("http://h:6868/profilarr/")?;
/// assert_eq!(url.as_str(), "http://h:6868/profilarr/");
///
/// let url = BaseUrl::parse("http://h:6868/profilarr?token=x#top")?;
/// assert_eq!(url.to_string(), "http://h:6868/profilarr/");
///
/// assert!(BaseUrl::parse("ftp://x").is_err());
/// assert!(BaseUrl::parse("http://u:p@x").is_err());
/// assert!(BaseUrl::parse("mailto:x").is_err());
/// # Ok::<(), profilarr_core::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BaseUrl(Url);

impl BaseUrl {
    /// Parses and validates a base URL.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidBaseUrl`] when `input` is not a URL, and
    /// [`ConfigError::BaseUrlNotHttp`] when it is not an `http` or `https` URL
    /// that can host API routes, and [`ConfigError::BaseUrlHasUserInfo`] when
    /// it carries a username or password.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::assert_matches;
    ///
    /// use profilarr_core::{BaseUrl, ConfigError, Error};
    ///
    /// assert_matches!(
    ///     BaseUrl::parse("ftp://x"),
    ///     Err(Error::Config(ConfigError::BaseUrlNotHttp))
    /// );
    /// assert_matches!(
    ///     BaseUrl::parse("http://u:p@x"),
    ///     Err(Error::Config(ConfigError::BaseUrlHasUserInfo))
    /// );
    /// assert_matches!(
    ///     BaseUrl::parse("mailto:x"),
    ///     Err(Error::Config(ConfigError::BaseUrlNotHttp))
    /// );
    /// assert_matches!(
    ///     BaseUrl::parse(":bad"),
    ///     Err(Error::Config(ConfigError::InvalidBaseUrl { .. }))
    /// );
    /// ```
    pub fn parse(input: &str) -> Result<Self> {
        let mut url = Url::parse(input)
            .map_err(|source| Error::Config(ConfigError::InvalidBaseUrl { source }))?;
        if url.cannot_be_a_base() || !matches!(url.scheme(), "http" | "https") {
            return Err(Error::Config(ConfigError::BaseUrlNotHttp));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(Error::Config(ConfigError::BaseUrlHasUserInfo));
        }
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&format!("{path}/"));
        url.set_query(None);
        url.set_fragment(None);
        Ok(Self(url))
    }

    /// Returns the normalized URL text, which always ends with `/`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Returns the normalized URL.
    #[must_use]
    pub const fn as_url(&self) -> &Url {
        &self.0
    }
}

impl FromStr for BaseUrl {
    type Err = Error;

    fn from_str(input: &str) -> Result<Self> {
        Self::parse(input)
    }
}

impl fmt::Display for BaseUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl AsRef<str> for BaseUrl {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<'de> serde::Deserialize<'de> for BaseUrl {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        // The error text never quotes the input, which may carry userinfo.
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::BaseUrl;
    use crate::{ConfigError, Error};

    #[test]
    fn userinfo_in_any_form_is_rejected() {
        for input in ["http://u:p@x", "http://u@x", "http://:p@x"] {
            let error = BaseUrl::parse(input).unwrap_err();
            assert_eq!(
                error.to_string(),
                "base URL must not contain username or password userinfo",
                "{input}"
            );
        }
    }

    #[test]
    fn non_http_urls_are_rejected_as_unhostable() {
        for input in ["ftp://x", "mailto:x", "data:text/plain,x"] {
            let error = BaseUrl::parse(input).unwrap_err();
            assert_eq!(
                error.to_string(),
                "base URL must be an HTTP(S) URL that can host API routes",
                "{input}"
            );
        }
    }

    #[test]
    fn path_prefix_is_kept_with_one_trailing_slash() {
        for (input, expected) in [
            ("http://h:6868", "http://h:6868/"),
            ("http://h:6868/", "http://h:6868/"),
            ("http://h:6868/profilarr", "http://h:6868/profilarr/"),
            ("https://h/a/b/?q=1#f", "https://h/a/b/"),
        ] {
            assert_eq!(BaseUrl::parse(input).unwrap().as_str(), expected);
        }
    }

    #[test]
    fn display_and_as_ref_give_the_normalized_text() {
        let url = BaseUrl::parse("http://h:6868/profilarr?x=1").unwrap();
        assert_eq!(url.to_string(), "http://h:6868/profilarr/");
        assert_eq!(AsRef::<str>::as_ref(&url), "http://h:6868/profilarr/");
    }

    #[test]
    fn from_str_and_deserialize_normalize() {
        let parsed: BaseUrl = "http://h/p".parse().unwrap();
        assert_eq!(parsed.as_url().path(), "/p/");
        let decoded: BaseUrl = serde_json::from_str(r#""http://h/p""#).unwrap();
        assert_eq!(decoded, parsed);
    }

    #[test]
    fn deserialize_names_rejected_userinfo_without_quoting_it() {
        let error = serde_json::from_str::<BaseUrl>(r#""http://u:secret@h""#).unwrap_err();
        assert!(!error.to_string().contains("secret"), "{error}");
        assert!(error.to_string().contains("userinfo"), "{error}");
    }

    #[test]
    fn text_that_is_not_a_url_is_rejected() {
        assert_matches!(
            "nope".parse::<BaseUrl>(),
            Err(Error::Config(ConfigError::InvalidBaseUrl { .. }))
        );
    }
}
