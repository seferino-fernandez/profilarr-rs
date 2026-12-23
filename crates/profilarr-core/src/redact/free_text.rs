//! Masks credentials in free text.
//!
//! Each rule reads every byte of the text a bounded number of times, so
//! redaction is linear in the length of the text, and text that no rule can
//! touch is returned without being copied.

use std::borrow::Cow;
use std::ops::Range;

use super::keys::{
    MASKED_VALUE, encoded_separator, is_authorization_name, is_part_separator, is_sensitive_key,
    starts_with_ignore_ascii_case,
};
use super::url::{
    closing_delimiter_before, contains_http_scheme_marker, find_http_url_end, find_http_url_start,
    is_trailing_comma, url_user_info_mask,
};

/// Masks credentials in free text, borrowing `text` when nothing is masked.
///
/// Text that holds no `@` and, ignoring `-`, `_` and ASCII case, none of
/// `key`, `pass`, `secret`, `token`, `pat`, `cookie` or `authorization` is
/// returned at once: every sensitive key, `Authorization` header name and
/// cookie header name holds one of those words, and URL user information
/// needs an `@`, so no rule can mask it.
/// Other text goes through [`mask_free_text`].
pub(super) fn redact_free_text(text: &str) -> Cow<'_, str> {
    if may_hold_credentials(text) {
        mask_free_text(text)
    } else {
        Cow::Borrowed(text)
    }
}

/// Whether some free-text rule may mask part of `text`.
fn may_hold_credentials(text: &str) -> bool {
    text.contains('@') || contains_key_word(text)
}

/// The words, in lower case, one of which every sensitive key and
/// `Authorization` header name holds once `-` and `_` are removed, each
/// packed by [`pack_key_word`].
const KEY_WORDS: [(u128, u128); 7] = [
    pack_key_word(b"key"),
    pack_key_word(b"pass"),
    pack_key_word(b"secret"),
    pack_key_word(b"token"),
    pack_key_word(b"pat"),
    pack_key_word(b"cookie"),
    pack_key_word(b"authorization"),
];

/// Packs up to 16 bytes into the low bytes of a `u128`, last byte lowest,
/// with the mask that covers them.
const fn pack_key_word(word: &[u8]) -> (u128, u128) {
    let mut packed = 0_u128;
    let mut mask = 0_u128;
    let mut rest = word;
    while let [byte, after @ ..] = rest {
        packed = packed.wrapping_shl(8).wrapping_add(*byte as u128);
        mask = mask.wrapping_shl(8).wrapping_add(0xff);
        rest = after;
    }
    (packed, mask)
}

/// Whether `text`, with `-` and `_` removed and in lower case, holds one of
/// the [`KEY_WORDS`].
///
/// The last 16 bytes read are kept in a `u128`, so each byte is compared
/// once against each word.
fn contains_key_word(text: &str) -> bool {
    let mut window = 0_u128;
    for &byte in text.as_bytes() {
        if is_part_separator(byte) {
            continue;
        }
        window = window
            .wrapping_shl(8)
            .wrapping_add(u128::from(byte.to_ascii_lowercase()));
        if KEY_WORDS.iter().any(|&(word, mask)| window & mask == word) {
            return true;
        }
    }
    false
}

/// Masks credentials in free text, without the shortcut of [`redact_free_text`].
///
/// Every rule marks byte ranges of the original text as values to mask.
/// The per-token rules look at one whitespace-separated token at a time,
/// with each http(s) URL as a token of its own, and again together with the
/// text glued before it, so `token=https://...` masks the URL as `token`'s value.
/// URLs glued to each other share that text, so only the longest such token
/// is read: every value the shorter ones would mask lies inside a value it
/// masks. The cross-token and embedded-JSON rules look at the whole text.
/// Ranges that overlap or touch become one masked value, and every other
/// byte, whitespace included, is kept as is.
pub(super) fn mask_free_text(text: &str) -> Cow<'_, str> {
    let masks = free_text_masks(text);
    if masks.is_empty() {
        return Cow::Borrowed(text);
    }
    let redacted = apply_masks(text, masks);
    if redacted == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(redacted)
    }
}

fn free_text_masks(text: &str) -> Vec<Range<usize>> {
    let mut masks = Vec::new();
    let mut tokens = Vec::new();
    let mut glued_token: Option<Range<usize>> = None;
    let mut token_start = 0;
    let mut remaining = text;

    while let Some(start) = find_http_url_start(remaining) {
        let offset = text.len().saturating_sub(remaining.len());
        let (prefix, url_and_suffix) = remaining.split_at(start);
        let closing_delimiter = closing_delimiter_before(prefix);
        push_whitespace_tokens(prefix, offset, &mut tokens, &mut token_start);
        let end = find_http_url_end(url_and_suffix, closing_delimiter);
        let (url, suffix) = url_and_suffix.split_at(end);
        let url_start = offset.saturating_add(start);
        let url_end = url_start.saturating_add(end);
        masks.extend(
            url_user_info_mask(url).map(|mask| {
                url_start.saturating_add(mask.start)..url_start.saturating_add(mask.end)
            }),
        );
        tokens.push(url_start..url_end);
        if token_start != url_start {
            match &mut glued_token {
                Some(glued) if glued.start == token_start => glued.end = url_end,
                _ => tokens.extend(glued_token.replace(token_start..url_end)),
            }
        }
        remaining = suffix;
    }
    push_whitespace_tokens(
        remaining,
        text.len().saturating_sub(remaining.len()),
        &mut tokens,
        &mut token_start,
    );
    tokens.extend(glued_token);

    for token in tokens {
        mask_token_values(text, token, &mut masks);
    }
    mask_values_after_key_tokens(text, &mut masks);
    mask_embedded_json_values(text, &mut masks);
    mask_cookie_headers(text, &mut masks);
    masks
}

/// Records the tokens of `value` at its byte offset in the original text.
///
/// `token_start` tracks the start of the last token across consecutive pieces.
fn push_whitespace_tokens(
    value: &str,
    offset: usize,
    tokens: &mut Vec<Range<usize>>,
    token_start: &mut usize,
) {
    let mut start = None;
    for (index, character) in value.char_indices() {
        if character.is_whitespace() {
            let after = offset
                .saturating_add(index)
                .saturating_add(character.len_utf8());
            *token_start = after;
            if let Some(start) = start.take() {
                tokens.push(start..offset.saturating_add(index));
            }
        } else if start.is_none() {
            start = Some(offset.saturating_add(index));
        }
    }
    if let Some(start) = start {
        tokens.push(start..offset.saturating_add(value.len()));
    }
}

/// Finds the byte ranges of the whitespace-separated tokens in `value`.
fn whitespace_tokens(value: &str) -> Vec<Range<usize>> {
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, character) in value.char_indices() {
        if character.is_whitespace() {
            if let Some(start) = start.take() {
                tokens.push(start..index);
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(start) = start {
        tokens.push(start..value.len());
    }
    tokens
}

/// Marks the values of the sensitive pairs and path segments in one token.
fn mask_token_values(text: &str, token: Range<usize>, masks: &mut Vec<Range<usize>>) {
    let Some(value) = text.get(token.clone()) else {
        return;
    };
    let pairs = sensitive_pair_values(value);
    let mut token_masks = sensitive_path_values(value, &pairs);
    token_masks.extend(pairs.into_iter().map(|pair| pair.value));
    masks.extend(
        token_masks.into_iter().map(|mask| {
            mask.start.saturating_add(token.start)..mask.end.saturating_add(token.start)
        }),
    );
}

/// The value of a sensitive pair in a token.
struct PairValue {
    value: Range<usize>,
    /// Whether a pair after a `?` or `&` has its value ended by the `&` of
    /// the next pair.
    ends_at_next_pair: bool,
}

/// Finds the values of the sensitive `key=value` pairs in a token.
///
/// A key is one of the token's [`free_text_keys`] that matches a sensitive
/// key, so it starts the token or follows a `?`, `&`, `;`, `(`, `,`, `#` or
/// any other character that cannot be part of a key. The separator is `=` or
/// `:=`, or `:` when a value follows it and no `?`, `&` or `;` introduced the
/// key, as in `apikey:value`; `%3D` and `%3A` act as `=` and `:`. The value,
/// which may be empty, runs to the next `&` or `#`, so a `?` inside it is
/// masked with it. Only a pair introduced by a `;` that is not part of
/// `&amp;` has its value end at the next `;` too. A value that runs to the
/// end of the token leaves a `)`, `]` or `}` ending the token visible when
/// the key follows the matching opener, as in `foo(apikey=********)`.
///
/// Keys come in order, so the value ends and the brackets before each key
/// are found by scans that only move forward.
fn sensitive_pair_values(token: &str) -> Vec<PairValue> {
    let mut values = Vec::new();
    let mut query_value_end = NextByte::new(token, b"&#");
    let mut semicolon_value_end = NextByte::new(token, b"&;#");
    let mut brackets = BracketCounts::default();
    for key in free_text_keys(token) {
        let (Some(before_key), Some(after_key)) = (token.get(..key.start), token.get(key.end..))
        else {
            continue;
        };
        let Some((separator, separator_len)) = leading_separator(after_key) else {
            continue;
        };
        let introducer = before_key.chars().next_back();
        let value_follows = after_key.len() > separator_len;
        let separated = match separator {
            Separator::Equals => true,
            Separator::ColonEquals => value_follows,
            Separator::Colon => value_follows && !matches!(introducer, Some('?' | '&' | ';')),
        };
        if !separated || !token.get(key.clone()).is_some_and(is_sensitive_key) {
            continue;
        }
        let value_start = key.end.saturating_add(separator_len);
        let introduced_by_semicolon = introducer == Some(';') && !before_key.ends_with("&amp;");
        let value_end = if introduced_by_semicolon {
            semicolon_value_end.at_or_after(value_start)
        } else {
            query_value_end.at_or_after(value_start)
        };
        let ends_at_next_pair = matches!(introducer, Some('?' | '&'))
            && token
                .get(value_end..)
                .is_some_and(|rest| rest.starts_with('&'));
        let value = if value_end == token.len() {
            without_closing_bracket(token, value_start..value_end, |opener, closer| {
                brackets.advance(token, key.start);
                brackets.is_open(opener, closer)
            })
        } else {
            value_start..value_end
        };
        values.push(PairValue {
            value,
            ends_at_next_pair,
        });
    }
    values
}

/// Finds the first of a set of ASCII bytes at or after a position, for
/// positions that do not decrease, reading each byte at most once.
struct NextByte<'text> {
    text: &'text [u8],
    bytes: &'static [u8],
    /// The position searched from last and the first match at or after it,
    /// or the text's length.
    last: Option<(usize, usize)>,
}

impl<'text> NextByte<'text> {
    const fn new(text: &'text str, bytes: &'static [u8]) -> Self {
        Self {
            text: text.as_bytes(),
            bytes,
            last: None,
        }
    }

    /// Finds the first of the bytes at or after `position`, or the text's length.
    fn at_or_after(&mut self, position: usize) -> usize {
        if let Some((from, found)) = self.last
            && (from..=found).contains(&position)
        {
            return found;
        }
        let found = self
            .text
            .get(position..)
            .and_then(|rest| rest.iter().position(|byte| self.bytes.contains(byte)))
            .map_or(self.text.len(), |offset| position.saturating_add(offset));
        self.last = Some((position, found));
        found
    }
}

/// Counts the brackets in a prefix of a token that only grows.
#[derive(Default)]
struct BracketCounts {
    /// The length of the prefix counted so far.
    counted: usize,
    /// The counts of `(`, `)`, `[`, `]`, `{` and `}`.
    counts: [usize; 6],
}

impl BracketCounts {
    const BRACKETS: [u8; 6] = *b"()[]{}";

    /// Counts the brackets of `token` up to `end`, which must not decrease;
    /// a smaller `end` than before is ignored.
    fn advance(&mut self, token: &str, end: usize) {
        let Some(uncounted) = token.as_bytes().get(self.counted..end) else {
            return;
        };
        for &byte in uncounted {
            if let Some(index) = Self::BRACKETS.iter().position(|&bracket| bracket == byte)
                && let Some(count) = self.counts.get_mut(index)
            {
                *count = count.saturating_add(1);
            }
        }
        self.counted = end;
    }

    /// Whether the counted prefix opens more `opener`s than it closes `closer`s.
    fn is_open(&self, opener: char, closer: char) -> bool {
        self.count(opener) > self.count(closer)
    }

    fn count(&self, bracket: char) -> usize {
        Self::BRACKETS
            .iter()
            .position(|&byte| char::from(byte) == bracket)
            .and_then(|index| self.counts.get(index))
            .copied()
            .unwrap_or_default()
    }
}

/// The length of the key character at byte `index` of `text`: an ASCII
/// letter or digit, `-` or `_` is one byte, and a percent-encoded `-` or `_`
/// is three.
fn key_character_len(text: &[u8], index: usize) -> Option<usize> {
    let byte = *text.get(index)?;
    if byte.is_ascii_alphanumeric() || is_part_separator(byte) {
        Some(1)
    } else {
        text.get(index..)
            .and_then(encoded_separator)
            .map(|_separator| 3)
    }
}

/// Finds the keys in a token: each run of key characters, which starts the
/// token or follows a character that cannot be part of a key, so a key is
/// never matched from the middle of a word.
fn free_text_keys(token: &str) -> impl Iterator<Item = Range<usize>> {
    let bytes = token.as_bytes();
    let mut index = 0;
    std::iter::from_fn(move || {
        let start = (index..bytes.len()).find(|&at| key_character_len(bytes, at).is_some())?;
        index = start;
        while let Some(len) = key_character_len(bytes, index) {
            index = index.saturating_add(len);
        }
        Some(start..index)
    })
}

/// Finds where the key that ends `text` starts, or `text.len()` when no key
/// character ends it.
///
/// Reading backwards, the `5F` or `2D` of a percent-encoded separator are
/// key characters already, so only its `%` needs looking ahead.
fn trailing_key_start(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut start = bytes.len();
    while let Some(before) = start.checked_sub(1)
        && key_character_len(bytes, before).is_some()
    {
        start = before;
    }
    start
}

/// A value separator after a free-text key.
#[derive(Clone, Copy)]
enum Separator {
    /// `=`, or its percent-encoded form `%3D`.
    Equals,
    /// `:`, or its percent-encoded form `%3A`.
    Colon,
    /// `:=`.
    ColonEquals,
}

/// Reads the value separator that starts `text`, and its length in bytes.
///
/// `%3D` and `%3A`, in any case, act as `=` and `:`.
fn leading_separator(text: &str) -> Option<(Separator, usize)> {
    if text.starts_with(":=") {
        Some((Separator::ColonEquals, 2))
    } else if text.starts_with('=') {
        Some((Separator::Equals, 1))
    } else if text.starts_with(':') {
        Some((Separator::Colon, 1))
    } else if starts_with_ignore_ascii_case(text, "%3D") {
        Some((Separator::Equals, 3))
    } else if starts_with_ignore_ascii_case(text, "%3A") {
        Some((Separator::Colon, 3))
    } else {
        None
    }
}

/// Finds where a `:`, `:=` or `%3A` separator that ends `token` starts.
fn trailing_separator_start(token: &str) -> Option<usize> {
    [":=", ":", "%3A"].into_iter().find_map(|separator| {
        let start = token.len().checked_sub(separator.len())?;
        token
            .get(start..)?
            .eq_ignore_ascii_case(separator)
            .then_some(start)
    })
}

/// Leaves a [trailing comma](is_trailing_comma) that ends `value`, then a
/// `)`, `]` or `}` that ends what remains, outside it; the bracket only when
/// `is_open` says that the text before the value's key, in the key's token,
/// holds an opener that it has not closed.
fn without_closing_bracket(
    text: &str,
    value: Range<usize>,
    is_open: impl FnOnce(char, char) -> bool,
) -> Range<usize> {
    let value = match value.end.checked_sub(1) {
        Some(comma) if comma >= value.start && is_trailing_comma(text, comma) => value.start..comma,
        _ => value,
    };
    let Some(closer) = text
        .get(value.clone())
        .and_then(|value| value.chars().next_back())
    else {
        return value;
    };
    let opener = match closer {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        _ => return value,
    };
    if is_open(opener, closer) {
        value.start..value.end.saturating_sub(closer.len_utf8())
    } else {
        value
    }
}

/// Whether `before_key` opens more `opener`s than it closes `closer`s.
fn opens(before_key: &str) -> impl FnOnce(char, char) -> bool {
    move |opener, closer| before_key.matches(opener).count() > before_key.matches(closer).count()
}

/// Finds the path segments that follow a sensitive path segment in a token.
///
/// Segments end at `/`, `?` and `#`, so the rule applies after a `?` or a
/// `#` too. The first non-empty segment after a sensitive segment and its
/// `/` is masked, so empty segments as in `token//value` are skipped, and a
/// masked segment that is itself a sensitive key name masks the segment
/// after it in turn. A segment is sensitive when it is a sensitive key or a
/// compound or header name ending in one, as in
/// [`is_sensitive_key`]. A masked segment holding an `http:` or
/// `https:` marker masks the rest of the token. When the sensitive
/// segment ends the value of a `?` or `&` pair and an `&key=` pair follows,
/// the mask runs from that pair's value to the end of the path segment, so
/// the pair's key stays visible: `a&apikey=k/token/&x=S&t=1` becomes
/// `a&apikey=********&x=********`.
fn sensitive_path_values(token: &str, pairs: &[PairValue]) -> Vec<Range<usize>> {
    let mut values = Vec::new();
    let mut next_pair_starts = pairs
        .iter()
        .filter(|pair| pair.ends_at_next_pair)
        .map(|pair| pair.value.end)
        .collect::<Vec<_>>();
    next_pair_starts.sort_unstable();
    let mut follows_sensitive_segment = false;
    let mut start = 0;
    let delimiters = token
        .match_indices(['/', '?', '#'])
        .chain(std::iter::once((token.len(), "")));
    for (end, delimiter) in delimiters {
        let segment = token.get(start..end).unwrap_or_default();
        if follows_sensitive_segment && !segment.is_empty() {
            if contains_http_scheme_marker(segment) {
                values.push(start..token.len());
                break;
            }
            let starts_next_pair = next_pair_starts.binary_search(&start).is_ok();
            let value_start = starts_next_pair
                .then(|| leading_pair_value_start(segment))
                .flatten()
                .map_or(start, |offset| start.saturating_add(offset));
            values.push(value_start..end);
        }
        follows_sensitive_segment = delimiter == "/"
            && (is_sensitive_key(segment) || (follows_sensitive_segment && segment.is_empty()));
        start = end.saturating_add(delimiter.len());
    }
    values
}

/// Finds where the value starts in a segment that begins with an `&key=` pair.
fn leading_pair_value_start(segment: &str) -> Option<usize> {
    let pair = segment.strip_prefix('&')?;
    let separator = pair.find(['=', '&', ';'])?;
    pair.get(separator..)?
        .starts_with('=')
        .then(|| separator.saturating_add(2))
}

/// Marks the values after sensitive keys and `Authorization` headers that
/// whitespace separates from their key.
///
/// See [`value_after_key_token`] and [`authorization_credentials`].
fn mask_values_after_key_tokens(text: &str, masks: &mut Vec<Range<usize>>) {
    let tokens = whitespace_tokens(text);
    for index in 0..tokens.len() {
        masks.extend(value_after_key_token(text, &tokens, index));
        masks.extend(authorization_credentials(text, &tokens, index));
    }
}

/// Finds the value in the token after a sensitive key token and its separator.
///
/// The key ends the token and starts it or follows a character that cannot
/// be part of a key, as in [`free_text_keys`]. The token after a `key:` or
/// `key:=` token, such as `apikey:`, `X-Api-Key:` or `(apikey:`, is masked.
/// When a key token is followed by a token starting with `=`, `:` or `:=`,
/// the value after that separator is masked, as in `apikey =value`, or the
/// token after a lone separator, as in `apikey := value`. `%3D` and `%3A`
/// act as `=` and `:`. A `)`, `]` or `}` ending the value stays visible when
/// the key follows the matching opener, as in `(apikey: ********)`.
fn value_after_key_token(
    text: &str,
    tokens: &[Range<usize>],
    index: usize,
) -> Option<Range<usize>> {
    let current = text.get(tokens.get(index)?.clone())?;
    let next = tokens.get(index.saturating_add(1))?;
    let (key, value) = if let Some(separator_start) = trailing_separator_start(current) {
        (current.get(..separator_start)?, next.clone())
    } else {
        let (_, separator_len) = leading_separator(text.get(next.clone())?)?;
        let value = if separator_len == next.len() {
            tokens.get(index.saturating_add(2))?.clone()
        } else {
            next.start.saturating_add(separator_len)..next.end
        };
        (current, value)
    };
    let key_start = trailing_key_start(key);
    if !key.get(key_start..).is_some_and(is_sensitive_key) {
        return None;
    }
    Some(without_closing_bracket(
        text,
        value,
        opens(key.get(..key_start)?),
    ))
}

/// Finds the credential after an `Authorization` or `Proxy-Authorization` header name.
///
/// The name matches in any case and starts a word, as a key does in
/// [`free_text_keys`]. Its `:` may have whitespace on either side or be
/// glued to the next word, as in `Authorization:Bearer`. The next word is a
/// scheme when it is made only of ASCII letters and another token follows
/// it on the same line: the scheme stays visible and that token is masked.
/// Otherwise the next word is masked, and so is the token after it when one
/// follows, on the same line or a later one. So `Authorization: Bearer: value`
/// masks both, and so does `Authorization: Bearer` with `value` on the next
/// line.
///
/// Ranges already covered by a collected range are discarded. Glued names
/// have nested words and share a following token, so only a bounded number
/// of ranges are retained per token and containment checks take constant time.
fn authorization_credentials(
    text: &str,
    tokens: &[Range<usize>],
    index: usize,
) -> Vec<Range<usize>> {
    let mut credentials: Vec<Range<usize>> = Vec::new();
    let mut line_cache = None;
    let mut brackets = BracketCounts::default();
    for (before_name, word, word_token) in authorization_word(text, tokens, index) {
        let follow = tokens.get(word_token.saturating_add(1)).cloned();
        // Glued names share a following whitespace gap. Read it only once,
        // and advance bracket counts instead of rereading each name's prefix.
        let follows_on_the_same_line = match line_cache {
            Some((cached_token, same_line)) if cached_token == word_token => same_line,
            _ => {
                let same_line = follow.as_ref().is_some_and(|follow| {
                    !text.get(word.end..follow.start).is_some_and(|gap| {
                        gap.contains([
                            '\n', '\r', '\u{0b}', '\u{0c}', '\u{85}', '\u{2028}', '\u{2029}',
                        ])
                    })
                });
                line_cache = Some((word_token, same_line));
                same_line
            }
        };
        // A later glued name has a colon before its word, which ends this
        // letters-only scan; suffixes are never scanned repeatedly in full.
        let scheme = follows_on_the_same_line
            && text.get(word.clone()).is_some_and(|word| {
                word.chars()
                    .all(|character| character.is_ascii_alphabetic())
            });
        let mut ranges = [(!scheme).then_some(word), follow];
        if let Some(last) = ranges.iter_mut().rev().flatten().next() {
            *last = without_closing_bracket(text, last.clone(), |opener, closer| {
                brackets.advance(before_name, before_name.len());
                brackets.is_open(opener, closer)
            });
        }
        for range in ranges.into_iter().flatten() {
            if !credentials
                .iter()
                .any(|collected| collected.start <= range.start && range.end <= collected.end)
            {
                credentials.push(range);
            }
        }
    }
    credentials
}

/// Finds the word after every `Authorization` header name in token `index`.
///
/// Yields the token's text before each name, the word's range and the
/// index of the token that the word ends. Colons and the trailing name are
/// checked in order, so the key scans cover disjoint runs of key characters.
fn authorization_word<'text>(
    text: &'text str,
    tokens: &'text [Range<usize>],
    index: usize,
) -> impl Iterator<Item = (&'text str, Range<usize>, usize)> {
    tokens.get(index).into_iter().flat_map(move |token| {
        let current = text.get(token.clone()).unwrap_or_default();
        current
            .match_indices(':')
            .map(|(colon, _)| colon)
            .chain(std::iter::once(current.len()))
            .filter_map(move |colon| {
                let name = current.get(..colon)?;
                let name_start = trailing_key_start(name);
                if !name.get(name_start..).is_some_and(is_authorization_name) {
                    return None;
                }
                let (colon, colon_token) = if colon < current.len() {
                    (token.start.saturating_add(colon), index)
                } else {
                    let next_index = index.saturating_add(1);
                    let next = tokens.get(next_index)?;
                    if !text.get(next.clone())?.starts_with(':') {
                        return None;
                    }
                    (next.start, next_index)
                };
                let colon_end = tokens.get(colon_token)?.end;
                let word_start = colon.saturating_add(1);
                let (word, word_token) = if word_start < colon_end {
                    (word_start..colon_end, colon_token)
                } else {
                    let word_token = colon_token.saturating_add(1);
                    (tokens.get(word_token)?.clone(), word_token)
                };
                Some((current.get(..name_start)?, word, word_token))
            })
    })
}

/// Marks the value of every `Cookie` or `Set-Cookie` header in the text.
///
/// The name matches in any case and starts a word, as a key does in
/// [`free_text_keys`], and is followed by optional spaces or tabs and a `:`.
/// A header can carry several `name=value` pairs, so everything up to the
/// end of the line, a `"` or a `\` is masked, without the whitespace that
/// ends it. The scan resumes after the masked value, so each byte is read
/// a bounded number of times.
fn mask_cookie_headers(text: &str, masks: &mut Vec<Range<usize>>) {
    const NAME: &str = "cookie";
    let bytes = text.as_bytes();
    let mut index = 0;
    while let Some(rest) = text.get(index..) {
        let Some(offset) = rest
            .char_indices()
            .find(|&(offset, _)| {
                starts_with_ignore_ascii_case(rest.get(offset..).unwrap_or_default(), NAME)
            })
            .map(|(offset, _)| offset)
        else {
            break;
        };
        let name_start = index.saturating_add(offset);
        let name_end = name_start.saturating_add(NAME.len());
        index = name_end;
        let starts_word = name_start
            .checked_sub(1)
            .and_then(|before| bytes.get(before))
            .is_none_or(|before| !before.is_ascii_alphanumeric());
        if !starts_word {
            continue;
        }
        let after_name = text.get(name_end..).unwrap_or_default();
        let Some(after_colon) = after_name.trim_start_matches([' ', '\t']).strip_prefix(':') else {
            continue;
        };
        let value = after_colon.trim_start_matches([' ', '\t']);
        let value_start = text.len().saturating_sub(value.len());
        let value_len = value
            .find([
                '\r', '\n', '"', '\\', '\u{0b}', '\u{0c}', '\u{85}', '\u{2028}', '\u{2029}',
            ])
            .unwrap_or(value.len());
        let value_end =
            value_start.saturating_add(value.get(..value_len).unwrap_or_default().trim_end().len());
        if value_end > value_start {
            masks.push(value_start..value_end);
        }
        index = index.max(value_start.saturating_add(value_len));
    }
}

/// Marks the content of a quoted string after a quoted sensitive key in embedded JSON.
///
/// The key is a sensitive key, a compound or header name ending in one, or
/// an `Authorization` or `Proxy-Authorization` header name, quoted with `"`
/// or, for JSON escaped inside a string, with `\"`. It is followed by
/// optional whitespace, `:` and optional whitespace, as in
/// `{"apiKey": "value"}` or `{\"apiKey\":\"value\"}`, and the string's whole
/// content is masked. A `"` string ends at the first `"` that is not
/// escaped and a `\"` string at the next `\"`. An unterminated string is
/// left as it is. The text is not parsed, so values that are not strings
/// are unchanged.
fn mask_embedded_json_values(text: &str, masks: &mut Vec<Range<usize>>) {
    mask_quoted_json_values(text, "\"", closing_quote, masks);
    mask_quoted_json_values(text, "\\\"", |content| content.find("\\\""), masks);
}

fn mask_quoted_json_values(
    text: &str,
    quote: &str,
    closing_quote: impl Fn(&str) -> Option<usize>,
    masks: &mut Vec<Range<usize>>,
) {
    for (start, _) in text.match_indices(quote) {
        let Some(after_quote) = text.get(start.saturating_add(quote.len())..) else {
            continue;
        };
        let Some((key, after_key)) = after_quote.split_once(quote) else {
            continue;
        };
        if !is_sensitive_key(key) && !is_authorization_name(key) {
            continue;
        }
        let Some(content) = after_key
            .trim_start()
            .strip_prefix(':')
            .and_then(|value| value.trim_start().strip_prefix(quote))
        else {
            continue;
        };
        let Some(content_end) = closing_quote(content) else {
            continue;
        };
        let content_start = text.len().saturating_sub(content.len());
        masks.push(content_start..content_start.saturating_add(content_end));
    }
}

/// Finds the first `"` in `content` that is not escaped.
///
/// As in JSON, a `"` is escaped only when an odd number of consecutive
/// backslashes comes right before it, so `\\"` closes the string.
fn closing_quote(content: &str) -> Option<usize> {
    content
        .match_indices('"')
        .map(|(index, _)| index)
        .find(|&index| {
            let backslashes = content.get(..index).map_or(0, |before| {
                before
                    .len()
                    .saturating_sub(before.trim_end_matches('\\').len())
            });
            backslashes.is_multiple_of(2)
        })
}

/// Replaces each run of overlapping or touching ranges with one masked value.
fn apply_masks(text: &str, mut masks: Vec<Range<usize>>) -> String {
    masks.sort_by_key(|mask| (mask.start, mask.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for mask in masks {
        match merged.last_mut() {
            Some(last) if mask.start <= last.end => last.end = last.end.max(mask.end),
            _ => merged.push(mask),
        }
    }
    let mut redacted = String::with_capacity(text.len());
    let mut kept = 0;
    for mask in merged {
        redacted.push_str(text.get(kept..mask.start).unwrap_or_default());
        redacted.push_str(MASKED_VALUE);
        kept = mask.end;
    }
    redacted.push_str(text.get(kept..).unwrap_or_default());
    redacted
}

#[cfg(test)]
mod tests {
    use super::{
        authorization_credentials, may_hold_credentials, redact_free_text, whitespace_tokens,
    };

    #[test]
    fn only_an_at_sign_or_a_key_word_may_hold_credentials() {
        for text in [
            "@",
            "KEY",
            "pa_ss",
            "Se-cret",
            "x_to-ken_y",
            "pat",
            "Set-Cookie",
            "AUTHORIZATION",
        ] {
            assert!(may_hold_credentials(text), "{text:?}");
        }
        for text in ["", "plain words", "k e y", "toke", "secre t", "co okie"] {
            assert!(!may_hold_credentials(text), "{text:?}");
        }
    }

    #[test]
    fn glued_authorization_ranges_stay_bounded() {
        for count in [2, 10, 1_000] {
            let input = format!("{}Authorization : SECRET9", "Authorization:".repeat(count));
            let tokens = whitespace_tokens(&input);
            let ranges = authorization_credentials(&input, &tokens, 0);

            assert_eq!(
                redact_free_text(&input),
                "Authorization:******** ******** ********",
                "glued names: {count}"
            );
            assert!(
                ranges.len() <= 3,
                "{count} glued names collected {} ranges; expected at most 3",
                ranges.len()
            );
        }
    }
}
