//! Masks credentials that git hosting tools echo inside repository URLs.
//!
//! Unlike the free-text URL rule, this one also reads a URL inside raw JSON
//! that escapes `/` as `\/`.
//!
//! Every check reads a bounded number of bytes or skips past what it read,
//! so one scan is linear in the length of the text.

use std::borrow::Cow;
use std::ops::Range;

use super::url::{closing_delimiter_before, find_http_url_end};

/// Query parameters whose values git hosts accept as credentials.
const SECRET_QUERY_KEYS: [&str; 4] = ["access_token", "private_token", "token", "password"];

/// Scheme separators in plain text and in a JSON string that escapes `/`.
const SCHEME_SEPARATORS: [&str; 2] = ["://", r":\/\/"];

/// Replaces the user information of every `http` or `https` URL in `text`,
/// and the value of every credential query parameter, with `marker`.
///
/// Escaped text is covered as far as it keeps `@`, `?`, `&` and `=` literal,
/// which a JSON string does. Inside a URL, a credential ends where the URL
/// does, as [`find_http_url_end`] finds it, so a bracket or comma that
/// closes the URL stays visible.
pub(super) fn mask_url_credentials<'a>(text: &'a str, marker: &str) -> Cow<'a, str> {
    let bytes = text.as_bytes();
    let mut masked = Masked::new(text, marker);
    // The end of the URL the scan is inside, found once per URL so the scan
    // stays linear.
    let mut url_end = 0;
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let secret = match byte {
            b':' => http_url_at(text, index).and_then(|url| {
                if index >= url_end {
                    url_end = url.end;
                }
                user_info(text, url.authority_start..url_end)
            }),
            b'?' | b'&' => query_secret_at(bytes, index.saturating_add(1)).map(|secret| {
                if index < url_end {
                    secret.start..secret.end.min(url_end)
                } else {
                    secret
                }
            }),
            _ => None,
        };
        match secret {
            Some(range) if !range.is_empty() => {
                index = range.end;
                masked.mask(range);
            }
            _ => index = index.saturating_add(1),
        }
    }
    masked.finish()
}

/// Where an `http` or `https` URL whose scheme separator starts at a `:`
/// begins its authority, and where the URL ends.
struct HttpUrl {
    authority_start: usize,
    end: usize,
}

/// Finds the URL whose scheme separator starts at the `:` at `colon`.
fn http_url_at(text: &str, colon: usize) -> Option<HttpUrl> {
    let scheme = text.get(..colon)?.as_bytes();
    let scheme_len = [b"https".as_slice(), b"http"].iter().find_map(|name| {
        scheme
            .len()
            .checked_sub(name.len())
            .and_then(|start| scheme.get(start..))
            .is_some_and(|tail| tail.eq_ignore_ascii_case(name))
            .then_some(name.len())
    })?;
    let rest = text.get(colon..)?;
    let separator = SCHEME_SEPARATORS
        .iter()
        .find(|separator| rest.starts_with(**separator))?;
    let start = colon.checked_sub(scheme_len)?;
    let closing = closing_delimiter_before(text.get(..start)?);
    let end = start.saturating_add(find_http_url_end(text.get(start..)?, closing));
    Some(HttpUrl {
        authority_start: colon.saturating_add(separator.len()),
        end,
    })
}

/// Finds the user information in the URL text from its authority to its
/// `end`: everything up to the last `@` of the authority.
fn user_info(text: &str, url: Range<usize>) -> Option<Range<usize>> {
    let start = url.start;
    let authority = text.get(url)?.as_bytes();
    let authority_len = authority
        .iter()
        .position(|&byte| ends_authority(byte))
        .unwrap_or(authority.len());
    let at = authority
        .get(..authority_len)?
        .iter()
        .rposition(|&byte| byte == b'@')?;
    (at > 0).then(|| start..start.saturating_add(at))
}

/// Finds the value of a credential query parameter whose key starts at
/// `key_start`, when the value is not empty.
fn query_secret_at(bytes: &[u8], key_start: usize) -> Option<Range<usize>> {
    let rest = bytes.get(key_start..)?;
    let key_len = SECRET_QUERY_KEYS.iter().find_map(|key| {
        let candidate = rest.get(..key.len())?;
        (candidate.eq_ignore_ascii_case(key.as_bytes()) && rest.get(key.len()) == Some(&b'='))
            .then_some(key.len())
    })?;
    let start = key_start.saturating_add(key_len).saturating_add(1);
    let value = bytes.get(start..)?;
    let value_len = value
        .iter()
        .position(|&byte| ends_query_value(byte))
        .unwrap_or(value.len());
    (value_len > 0).then(|| start..start.saturating_add(value_len))
}

/// Whether `byte` cannot appear inside a URL as it is quoted in prose, JSON
/// or markup.
fn ends_quoted_url(byte: u8) -> bool {
    byte.is_ascii_whitespace() || matches!(byte, b'"' | b'\'' | b'<' | b'>' | b'`' | b'\\')
}

fn ends_authority(byte: u8) -> bool {
    ends_quoted_url(byte) || matches!(byte, b'/' | b'?' | b'#')
}

fn ends_query_value(byte: u8) -> bool {
    ends_quoted_url(byte) || matches!(byte, b'&' | b'#')
}

/// Copies `text` into a new string only once a range has to be masked.
struct Masked<'a, 'm> {
    text: &'a str,
    marker: &'m str,
    output: Option<String>,
    copied: usize,
}

impl<'a, 'm> Masked<'a, 'm> {
    const fn new(text: &'a str, marker: &'m str) -> Self {
        Self {
            text,
            marker,
            output: None,
            copied: 0,
        }
    }

    /// Replaces `range`, which starts at or after every earlier range and
    /// whose ends are ASCII byte positions, with the marker.
    fn mask(&mut self, range: Range<usize>) {
        let output = self
            .output
            .get_or_insert_with(|| String::with_capacity(self.text.len()));
        output.push_str(self.text.get(self.copied..range.start).unwrap_or_default());
        output.push_str(self.marker);
        self.copied = range.end;
    }

    fn finish(self) -> Cow<'a, str> {
        match self.output {
            Some(mut output) => {
                output.push_str(self.text.get(self.copied..).unwrap_or_default());
                Cow::Owned(output)
            }
            None => Cow::Borrowed(self.text),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::mask_url_credentials;

    const MARKER: &str = "********";

    #[test]
    fn credentialed_urls_lose_the_secret() {
        for text in [
            "clone https://ghp_sentinel@github.com/o/r.git failed",
            "clone https://user:ghp_sentinel@github.com/o/r failed",
            "clone https://github.com/o/r?access_token=ghp_sentinel failed",
            r#"{"message":"clone https:\/\/ghp_sentinel@github.com\/o\/r.git failed"}"#,
        ] {
            let masked = mask_url_credentials(text, MARKER);
            assert!(!masked.contains("ghp_sentinel"), "{masked}");
            assert!(masked.contains(MARKER), "{masked}");
        }
    }

    #[test]
    fn text_without_credentials_is_borrowed_unchanged() {
        for text in [
            "",
            "clone https://github.com/o/r.git failed",
            "mail admin@example.test about https://github.com/o/r",
            "https://@github.com/o/r and https://github.com/o/r?token=&x=1",
            "ftp://user:pw@host/o and git@github.com:o/r.git",
            "https://github.com/o/r?tokens=a&my_token=b&x=password",
            "no url, just a colon: here?",
            "trailing scheme https:",
            "nearly https:/ and https:\\/x@y",
            "(https://h/x?token=) and {https://h/x?token=}",
        ] {
            assert!(
                matches!(mask_url_credentials(text, MARKER), Cow::Borrowed(same) if same == text),
                "{text}"
            );
        }
    }

    #[test]
    fn masks_exactly_the_credential() {
        for (text, expected) in [
            (
                "https://ghp_sentinel@github.com/o/r.git",
                "https://********@github.com/o/r.git",
            ),
            (
                "HTTP://user:pw@host:8080?x=1",
                "HTTP://********@host:8080?x=1",
            ),
            ("http://a@b@host#f", "http://********@host#f"),
            (
                r#"url "https://u:p@h" and 'https://u:p@h' <https://u:p@h> `https://u:p@h`"#,
                r#"url "https://********@h" and 'https://********@h' <https://********@h> `https://********@h`"#,
            ),
            ("https://h/p?x=1 then a@b", "https://h/p?x=1 then a@b"),
            (r"https:\/\/t@h\/o@x", r"https:\/\/********@h\/o@x"),
            (
                "https://h/r?access_token=a&private_token=b&TOKEN=c&password=d#e",
                "https://h/r?access_token=********&private_token=********&TOKEN=********&password=********#e",
            ),
            ("?token=a b", "?token=******** b"),
            (r#"{"u":"h?token=a&x"}"#, r#"{"u":"h?token=********&x"}"#),
            ("?token=a\"", "?token=********\""),
            (
                "first https://a@h/x, then https://b:c@h/y?token=d.",
                "first https://********@h/x, then https://********@h/y?token=********",
            ),
            ("ünïcode https://ü@h ✓", "ünïcode https://********@h ✓"),
        ] {
            assert_eq!(mask_url_credentials(text, MARKER), expected, "{text}");
        }
    }
}
