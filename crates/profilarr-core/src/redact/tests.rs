use std::borrow::Cow;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::free_text::{mask_free_text, redact_free_text};
use super::keys::is_sensitive_key;
use super::{MASKED_VALUE, Redacted, redact_text};
use crate::models::DatabaseInstance;
use crate::{Config, ProfilarrClient, SecretString};

const SENTINEL: &str = "ghp_sentinel";

fn redacted_value<T: Serialize>(data: &T) -> serde_json::Value {
    serde_json::to_value(Redacted::new(data).expect("redaction succeeds"))
        .expect("redacted data serializes")
}

fn assert_masked(output: &str, context: &str) {
    assert!(!output.contains(SENTINEL), "{context}: {output}");
    assert!(output.contains(MASKED_VALUE), "{context}: {output}");
}

#[test]
fn each_rule_masks_the_sentinel() {
    for (rule, input) in [
        ("camelCase key", r#"{"apiKey":"ghp_sentinel"}"#),
        ("snake_case key", r#"{"api_key":"ghp_sentinel"}"#),
        ("kebab-case key", r#"{"x-api-key":"ghp_sentinel"}"#),
        ("percent-encoded key", r#"{"api%5Fkey":"ghp_sentinel"}"#),
        (
            "percent-encoded kebab key",
            r#"{"x%2Dapi%2Dkey":"ghp_sentinel"}"#,
        ),
        ("password key", r#"{"password":"ghp_sentinel"}"#),
        ("passwd key", r#"{"passwd":"ghp_sentinel"}"#),
        ("secret key", r#"{"client_secret":"ghp_sentinel"}"#),
        ("token key", r#"{"token":"ghp_sentinel"}"#),
        ("accessToken key", r#"{"accessToken":"ghp_sentinel"}"#),
        (
            "personal_access_token key",
            r#"{"personal_access_token":"ghp_sentinel"}"#,
        ),
        ("pat key", r#"{"pat":"ghp_sentinel"}"#),
        (
            "authorization key",
            r#"{"Authorization":"Bearer ghp_sentinel"}"#,
        ),
        ("cookie key", r#"{"cookie":"session=ghp_sentinel"}"#),
    ] {
        let value: serde_json::Value = serde_json::from_str(input).unwrap();
        assert_masked(&redacted_value(&value).to_string(), rule);
    }
}

#[test]
fn each_text_rule_masks_the_sentinel() {
    for (rule, input) in [
        (
            "URL userinfo",
            "clone https://ghp_sentinel@github.com/o/r failed",
        ),
        (
            "URL userinfo with a password",
            "https://user:ghp_sentinel@github.com/o/r",
        ),
        (
            "JSON-escaped URL userinfo",
            r"https:\/\/ghp_sentinel@github.com\/o\/r",
        ),
        (
            "query secret",
            "https://github.com/o/r?access_token=ghp_sentinel&x=1",
        ),
        ("path secret", "https://h.example/token/ghp_sentinel/rest"),
        ("Authorization Bearer", "Authorization: Bearer ghp_sentinel"),
        ("Authorization Basic", "authorization: Basic ghp_sentinel"),
        ("Cookie header", "Cookie: theme=dark; session=ghp_sentinel"),
        (
            "Set-Cookie header",
            "Set-Cookie: session=ghp_sentinel; Path=/; HttpOnly",
        ),
        ("free-text equals pair", "rejected token=ghp_sentinel"),
        ("free-text colon pair", "rejected password: ghp_sentinel"),
        ("free-text percent-encoded key", "api%5Fkey=ghp_sentinel"),
        ("embedded JSON", r#"body {"pat": "ghp_sentinel"}"#),
    ] {
        assert_masked(&redact_text(input), rule);
    }
}

#[test]
fn cookie_headers_mask_every_pair_to_the_end_of_the_line() {
    for (input, expected) in [
        ("Cookie: a=1; b=2\nnext line", "Cookie: ********\nnext line"),
        (
            "set-cookie :sid=x; Path=/  \r\n",
            "set-cookie :********  \r\n",
        ),
        (
            r#"{"headers":"Cookie: a=1; b=2"}"#,
            r#"{"headers":"Cookie: ********"}"#,
        ),
        ("cookies are tasty", "cookies are tasty"),
        ("fortune-cookie: crumbs", "fortune-cookie: ********"),
        ("biscuitcookie: crumbs", "biscuitcookie: crumbs"),
    ] {
        assert_eq!(redact_text(input), expected, "{input:?}");
    }
}

#[test]
fn the_configured_key_is_masked_in_every_form() {
    let key = "k\"ey\\ghp_sentinel\u{85}";
    let client = ProfilarrClient::from_config(&Config {
        api_key: Some(SecretString::from(key)),
        ..Config::default()
    })
    .unwrap();
    let json = serde_json::to_string(key).unwrap();
    for (form, text) in [
        ("literal", format!("sent {key} back")),
        ("JSON", format!("body {json}")),
        ("Debug", format!("debug {key:?}")),
    ] {
        assert_masked(&client.redact_text(&text), form);
        let redacted = Redacted::with_client(&serde_json::json!({ "message": text }), &client)
            .unwrap()
            .into_value();
        assert_masked(&redacted.to_string(), form);
    }
}

#[test]
fn json_types_survive_under_masked_keys() {
    let data = serde_json::json!({"hasPat": true, "pat": "s", "apiKey": null, "count": 3});

    assert_eq!(
        redacted_value(&data),
        serde_json::json!({"hasPat": true, "pat": "********", "apiKey": null, "count": 3})
    );
}

#[test]
fn nested_values_under_a_masked_key_keep_their_shape() {
    let data = serde_json::json!({
        "token": {"value": "s", "expires": 3, "scopes": ["a", true]},
        "secret": 7,
        "password": false,
    });

    assert_eq!(
        redacted_value(&data),
        serde_json::json!({
            "token": {"value": MASKED_VALUE, "expires": 3, "scopes": [MASKED_VALUE, true]},
            "secret": 7,
            "password": false,
        })
    );
}

#[test]
fn key_names_match_on_part_boundaries_only() {
    for key in [
        "apiKey",
        "API_KEY",
        "x-api-key",
        "X-Api-Key",
        "api%5Fkey",
        "x%2Dapi%2Dkey",
        "password",
        "passwd",
        "secret",
        "client_secret",
        "token",
        "accessToken",
        "access_token",
        "personal_access_token",
        "personalAccessToken",
        "pat",
        "PAT",
        "cookie",
        "Set-Cookie",
    ] {
        assert!(is_sensitive_key(key), "{key}");
    }
    for key in [
        "hasPat",
        "path",
        "patch",
        "mytoken",
        "sortKey",
        "key",
        "repositoryUrl",
        "hasPassword",
        "api%3Dkey",
        "api%5key",
    ] {
        assert!(!is_sensitive_key(key), "{key}");
    }
}

#[test]
fn a_database_repository_url_loses_its_token() {
    let database: DatabaseInstance = serde_json::from_value(serde_json::json!({
        "id": 1,
        "uuid": "u",
        "name": "n",
        "repository_url": "https://ghp_sentinel@github.com/o/r",
        "sync_strategy": 0,
        "auto_pull": 0,
        "enabled": 1,
        "is_private": 1,
        "local_ops_enabled": 0,
        "conflict_strategy": "override",
        "hasPat": true,
        "created_at": "2026-01-01 00:00:00",
        "updated_at": "2026-01-01 00:00:00",
    }))
    .unwrap();

    let redacted = Redacted::new(&database).unwrap().into_value().to_string();

    assert!(!redacted.contains(SENTINEL), "{redacted}");
    assert!(
        redacted.contains("https://********@github.com/o/r"),
        "{redacted}"
    );
}

#[test]
fn redacted_debug_shows_only_the_redacted_value() {
    let redacted = Redacted::new(&serde_json::json!({"pat": SENTINEL})).unwrap();

    assert_eq!(
        format!("{redacted:?}"),
        r#"Redacted(Object {"pat": String("********")})"#
    );
}

#[test]
fn redacted_new_keeps_a_present_null() {
    let data = serde_json::json!({ "name": null, "token": null });

    assert_eq!(redacted_value(&data), data);
}

#[test]
fn redacted_new_masks_each_log_line_on_its_own() {
    let data = serde_json::json!({
        "lines": ["token: S", "Authorization:", "next", "password=S", "keep this"]
    });

    assert_eq!(
        redacted_value(&data),
        serde_json::json!({
            "lines": ["token: ********", "Authorization:", "next", "password=********", "keep this"]
        })
    );
}

#[cfg(feature = "schema")]
#[test]
fn redacted_schema_is_the_inner_schema() {
    assert_eq!(
        schemars::schema_for!(Redacted<DatabaseInstance>),
        schemars::schema_for!(DatabaseInstance)
    );
    assert_eq!(
        schemars::schema_for!((Redacted<DatabaseInstance>, DatabaseInstance)),
        schemars::schema_for!((DatabaseInstance, DatabaseInstance)),
        "a redacted and a plain field share one definition"
    );
    assert_eq!(
        schemars::schema_for!(Vec<Redacted<String>>),
        schemars::schema_for!(Vec<String>),
        "a type schemars inlines stays inline"
    );
}

#[test]
fn redact_text_borrows_text_it_does_not_change() {
    for text in [
        "nothing to hide",
        "Some.Show.S01E01.1080p.WEB-DL",
        "2026-10-27T12:00:00Z",
        "token expired",
        "clone https://github.com/o/r.git failed",
    ] {
        assert!(
            matches!(redact_text(text), Cow::Borrowed(_)),
            "{text:?} is borrowed"
        );
    }
}

/// Times redaction of a JSON document of about `bytes` bytes of messages
/// that every rule has to read.
fn time_redacting(bytes: usize) -> Duration {
    let line = "token=abc https://u:p@h/x?access_token=t Cookie: a=b Authorization: Bearer c ";
    let data = serde_json::json!({ "output": line.repeat(bytes.div_ceil(line.len())) });
    let start = Instant::now();
    let redacted = Redacted::new(&data).unwrap();
    let elapsed = start.elapsed();
    assert!(!redacted.as_value().to_string().contains("abc"));
    elapsed
}

#[test]
fn redaction_time_grows_linearly() {
    const MIB: usize = 1 << 20;
    let one = time_redacting(MIB);
    let two = time_redacting(2 * MIB);

    assert!(
        two < one * 5 + Duration::from_millis(50),
        "1 MiB {one:?}, 2 MiB {two:?}"
    );
}

/// Redacts `input` with every free-text rule, bypassing the shortcut for
/// text without a key word, and returns how long that took.
fn time_free_text_rules(input: &str) -> Duration {
    let start = Instant::now();
    let redacted = mask_free_text(input);
    let elapsed = start.elapsed();
    assert_eq!(redacted, input, "hostile input comes back unchanged");
    elapsed
}

#[test]
fn free_text_redaction_is_linear_on_hostile_inputs() {
    let spaced_long_urls = vec![format!("https://h.invalid/{}", "a".repeat(4077)); 16].join(" ");
    let glued_query_urls = format!("https://h.invalid/?q={}", "a".repeat(43)).repeat(1024);
    let url_before_words = format!(
        "https://h.invalid/{} {}",
        "a".repeat(200),
        "word ".repeat(13_107)
    );
    let cookie_names = "cookie ".repeat(10_000);

    for (name, input) in [
        ("A: 16 spaced 4 KiB URLs", spaced_long_urls),
        ("B: 1,024 glued query URLs", glued_query_urls),
        ("C: one URL before 64 KiB of words", url_before_words),
        ("D: 10,000 cookie names without a colon", cookie_names),
    ] {
        let elapsed = time_free_text_rules(&input);
        assert!(
            elapsed < Duration::from_millis(500),
            "{name} took {elapsed:?}"
        );
    }
}

#[test]
fn glued_authorization_names_before_a_long_gap_read_the_gap_once() {
    let input = format!(
        "{}{}SECRET9",
        "Authorization:".repeat(1_000),
        " ".repeat(50_000)
    );
    let start = Instant::now();
    let redacted = redact_free_text(&input);
    let elapsed = start.elapsed();

    assert!(!redacted.contains("SECRET9"), "the credential is masked");
    assert!(
        elapsed < Duration::from_millis(500),
        "1,000 glued names took {elapsed:?}"
    );
}

#[test]
fn glued_authorization_names_mask_each_credential() {
    for (input, expected) in [
        (
            "Authorization:Authorization : SECRET9",
            "Authorization:Authorization ******** ********",
        ),
        (
            "Proxy-Authorization:Authorization : SECRET9",
            "Proxy-Authorization:Authorization ******** ********",
        ),
        (
            "Authorization:Authorization\t:\tSECRET9",
            "Authorization:Authorization\t********\t********",
        ),
        (
            "Authorization:Authorization : SECRET",
            "Authorization:Authorization ******** ********",
        ),
    ] {
        assert_eq!(redact_text(input), expected, "input: {input:?}");
    }
}

#[test]
fn free_text_redaction_matches_every_case() {
    let failures = FREE_TEXT_CASES
        .iter()
        .filter_map(|&(name, input, expected)| {
            let actual = redact_text(input);
            (actual != expected).then(|| {
                format!(
                    "{name}\n    input:    {input:?}\n    expected: {expected:?}\n    actual:   {actual:?}"
                )
            })
        })
        .collect::<Vec<_>>();

    assert!(
        failures.is_empty(),
        "{} of {} free-text cases failed:\n{}",
        failures.len(),
        FREE_TEXT_CASES.len(),
        failures.join("\n")
    );
}

/// Free-text redaction cases: a name, an input and its expected output.
const FREE_TEXT_CASES: &[(&str, &str, &str)] = &[
    (
        "redact_text_masks_a_pair_and_url_user_info",
        "rejected apikey=S and https://u:S@h",
        "rejected apikey=******** and https://********@h",
    ),
    (
        "url_query_value_after_a_sensitive_key_is_masked",
        "https://example.invalid/download?name=visible&ApiKey=sentinel-secret#fragment",
        "https://example.invalid/download?name=visible&ApiKey=********#fragment",
    ),
    (
        "url_path_segments_after_a_sensitive_segment_are_masked",
        "https://example.invalid/Token/sentinel-secret/release?name=visible#fragment",
        "https://example.invalid/Token/********/********?name=visible#fragment",
    ),
    (
        "url_query_key_containing_a_sensitive_key_is_unchanged",
        "https://example.invalid/download?notapikey=visible#fragment",
        "https://example.invalid/download?notapikey=visible#fragment",
    ),
    (
        "embedded_sensitive_query_url_preserves_delimited_diagnostic_prose",
        "request to \"https://example.invalid/check?name=visible&apiKey=sentinel-secret\" failed",
        "request to \"https://example.invalid/check?name=visible&apiKey=********\" failed",
    ),
    (
        "embedded_sensitive_path_url_preserves_delimited_diagnostic_prose",
        "request to (https://example.invalid/token/sentinel-secret), failed",
        "request to (https://example.invalid/token/********), failed",
    ),
    (
        "ambiguous_matched_punctuation_stays_in_sensitive_url_token",
        "request to (https://example.invalid/token/sentinel-secret)continued failed",
        "request to (https://example.invalid/token/******** failed",
    ),
    (
        "mixed_http_url_redacts_plain_sensitive_prefix_and_suffix",
        "ftp://plain.invalid/token/plain-prefix-secret/before https://example.invalid/check?apiKey=http-query-secret after ftp://plain.invalid/token/plain-suffix-secret",
        "ftp://plain.invalid/token/********/******** https://example.invalid/check?apiKey=******** after ftp://plain.invalid/token/********",
    ),
    (
        "multiple_case_insensitive_http_urls_redact_plain_interstitial_content",
        "HTTPS://one.invalid/check?ApiKey=first-http-secret then ftp://plain.invalid/token/plain-middle-secret/middle HtTp://two.invalid/Token/second-http-secret",
        "HTTPS://one.invalid/check?ApiKey=******** then ftp://plain.invalid/token/********/******** HtTp://two.invalid/Token/********",
    ),
    (
        "adjacent_quoted_mixed_case_query_urls_are_redacted_independently",
        "\"https://one.invalid?name=visible\",\"HtTpS://two.invalid/check?apiKey=adjacent-query-secret\" failed",
        "\"https://one.invalid?name=visible\",\"HtTpS://two.invalid/check?apiKey=********\" failed",
    ),
    (
        "adjacent_matched_delimiter_path_urls_are_redacted_independently",
        "(https://one.invalid?name=visible);[HTTPS://two.invalid/token/adjacent-path-secret], failed",
        "(https://one.invalid?name=visible);[HTTPS://two.invalid/token/********], failed",
    ),
    (
        "adjacent_unquoted_query_urls_are_redacted_independently",
        "https://one.invalid/path?name=visible,https://two.invalid/check?apiKey=adjacent-query-secret failed",
        "https://one.invalid/path?name=visible,https://two.invalid/check?apiKey=******** failed",
    ),
    (
        "adjacent_unquoted_path_urls_are_redacted_independently",
        "https://one.invalid/path?name=visible;HTTPS://two.invalid/token/adjacent-path-secret failed",
        "https://one.invalid/path?name=visible;HTTPS://two.invalid/token/******** failed",
    ),
    (
        "nested_scheme_inside_sensitive_query_value_is_masked_as_one_value",
        "https://one.invalid?apiKey=prefixhttps://two.invalid?name=visible failed",
        "https://one.invalid?apiKey=******** failed",
    ),
    (
        "nested_scheme_inside_sensitive_path_value_masks_the_remaining_url",
        "https://one.invalid/token/prefixhttps://two.invalid?name=visible failed",
        "https://one.invalid/token/******** failed",
    ),
    (
        "unmatched_single_quote_stays_inside_a_sensitive_query_value",
        "request to https://example.invalid/check?apiKey=sentinel-secret'continued failed",
        "request to https://example.invalid/check?apiKey=******** failed",
    ),
    (
        "unmatched_double_quote_stays_inside_a_sensitive_query_value",
        "request to https://example.invalid/check?apiKey=sentinel-secret\"continued failed",
        "request to https://example.invalid/check?apiKey=******** failed",
    ),
    (
        "unmatched_backtick_stays_inside_a_sensitive_query_value",
        "request to https://example.invalid/check?apiKey=sentinel-secret`continued failed",
        "request to https://example.invalid/check?apiKey=******** failed",
    ),
    (
        "unmatched_less_than_sign_stays_inside_a_sensitive_query_value",
        "request to https://example.invalid/check?apiKey=sentinel-secret<continued failed",
        "request to https://example.invalid/check?apiKey=******** failed",
    ),
    (
        "unmatched_greater_than_sign_stays_inside_a_sensitive_query_value",
        "request to https://example.invalid/check?apiKey=sentinel-secret>continued failed",
        "request to https://example.invalid/check?apiKey=******** failed",
    ),
    (
        "unmatched_single_quote_stays_inside_a_sensitive_path_segment",
        "request to https://example.invalid/token/sentinel-secret'continued failed",
        "request to https://example.invalid/token/******** failed",
    ),
    (
        "unmatched_double_quote_stays_inside_a_sensitive_path_segment",
        "request to https://example.invalid/token/sentinel-secret\"continued failed",
        "request to https://example.invalid/token/******** failed",
    ),
    (
        "unmatched_backtick_stays_inside_a_sensitive_path_segment",
        "request to https://example.invalid/token/sentinel-secret`continued failed",
        "request to https://example.invalid/token/******** failed",
    ),
    (
        "unmatched_less_than_sign_stays_inside_a_sensitive_path_segment",
        "request to https://example.invalid/token/sentinel-secret<continued failed",
        "request to https://example.invalid/token/******** failed",
    ),
    (
        "unmatched_greater_than_sign_stays_inside_a_sensitive_path_segment",
        "request to https://example.invalid/token/sentinel-secret>continued failed",
        "request to https://example.invalid/token/******** failed",
    ),
    (
        "sensitive_key_after_a_question_mark_in_the_fragment_is_masked",
        "https://example.invalid/path#next?token=visible",
        "https://example.invalid/path#next?token=********",
    ),
    (
        "scheme_less_query_value_is_masked_without_dropping_the_rest_of_the_text",
        "[GET] /api/v1/system/status?apikey=(removed): 200.OK (3 ms)\nsecond line\nthird line",
        "[GET] /api/v1/system/status?apikey=******** 200.OK (3 ms)\nsecond line\nthird line",
    ),
    (
        "scheme_less_query_value_is_masked_and_the_prose_after_it_kept",
        "GET /api?apikey=SECRET1 returned 401 Unauthorized",
        "GET /api?apikey=******** returned 401 Unauthorized",
    ),
    (
        "scheme_less_query_value_is_masked_after_a_question_mark_on_an_earlier_line",
        "see ?x=1\nGET /api/v1/database?apikey=SECRET3&t=1",
        "see ?x=1\nGET /api/v1/database?apikey=********&t=1",
    ),
    (
        "scheme_less_query_value_is_masked_after_a_hash_on_an_earlier_line",
        "issue #12\nGET /api?apikey=SECRET4",
        "issue #12\nGET /api?apikey=********",
    ),
    (
        "scheme_less_query_value_is_masked_after_a_question_mark_on_the_same_line",
        "see ?x=1 then /api?apikey=SECRET5",
        "see ?x=1 then /api?apikey=********",
    ),
    (
        "scheme_less_path_segment_is_masked_after_an_earlier_question_mark",
        "what? GET /api/token/SECRET6",
        "what? GET /api/token/********",
    ),
    (
        "scheme_less_path_segment_is_masked_after_an_earlier_hash",
        "issue #12 GET /api/token/SECRET7",
        "issue #12 GET /api/token/********",
    ),
    (
        "scheme_less_path_segment_is_masked_and_the_prose_after_it_kept",
        "GET /api/token/SECRET8 failed for database Foo",
        "GET /api/token/******** failed for database Foo",
    ),
    (
        "scheme_less_query_value_before_an_http_url_is_masked_after_an_earlier_question_mark",
        "see ?x=1 /api?apikey=SECRET9 then https://example.invalid/ok",
        "see ?x=1 /api?apikey=******** then https://example.invalid/ok",
    ),
    (
        "http_url_query_value_is_masked_and_the_prose_after_it_kept",
        "GET https://h.invalid/api?apikey=SECRET10 returned 401",
        "GET https://h.invalid/api?apikey=******** returned 401",
    ),
    (
        "scheme_less_token_redaction_keeps_every_whitespace_character",
        " \tGET /api?apikey=SECRET1\r\n  /api/token/SECRET2\rnext\t\tline\n",
        " \tGET /api?apikey=********\r\n  /api/token/********\rnext\t\tline\n",
    ),
    (
        "sensitive_pair_after_whitespace_in_a_query_is_masked",
        "GET /api?q=a b&apikey=SECRETB1",
        "GET /api?q=a b&apikey=********",
    ),
    (
        "sensitive_pair_on_the_line_after_its_query_is_masked",
        "?x=1\n&apikey=SECRETB2",
        "?x=1\n&apikey=********",
    ),
    (
        "sensitive_pair_in_a_token_without_a_question_mark_is_masked",
        "see ?x=1 then GET /api&apikey=SECRETB3",
        "see ?x=1 then GET /api&apikey=********",
    ),
    (
        "sensitive_pair_before_a_later_question_mark_in_the_token_is_masked",
        "see ?a b&apikey=SECRETB4?y=1",
        "see ?a b&apikey=********",
    ),
    (
        "sensitive_pair_split_from_its_query_before_an_http_url_is_masked",
        "GET /api?q=a b&apikey=SECRETB5 then https://example.invalid/ok",
        "GET /api?q=a b&apikey=******** then https://example.invalid/ok",
    ),
    (
        "sensitive_pair_after_an_unencoded_space_in_a_search_query_is_masked",
        "GET /api/v1/search?query=hello world&apikey=SECRETB6&t=1",
        "GET /api/v1/search?query=hello world&apikey=********&t=1",
    ),
    (
        "sensitive_password_pair_split_from_its_query_is_masked",
        "?q=x y&password=SECRETB8",
        "?q=x y&password=********",
    ),
    (
        "question_mark_inside_a_split_off_sensitive_value_is_masked_with_it",
        "?q=a b&apikey=AB?SECRET",
        "?q=a b&apikey=********",
    ),
    (
        "question_mark_inside_a_split_off_password_is_masked_up_to_the_next_pair",
        "?q=a b&password=pa?SECRETss&t=1",
        "?q=a b&password=********&t=1",
    ),
    (
        "question_mark_inside_a_split_off_search_query_api_key_is_masked_with_it",
        "GET /api/v1/search?query=hello world&apikey=abc?SECRET",
        "GET /api/v1/search?query=hello world&apikey=********",
    ),
    (
        "split_off_sensitive_value_starting_with_a_question_mark_is_masked",
        "? &token=?SECRET",
        "? &token=********",
    ),
    (
        "sensitive_pairs_on_both_sides_of_a_hash_are_masked_and_the_fragment_kept",
        "a&apikey=S#frag&token=T",
        "a&apikey=********#frag&token=********",
    ),
    (
        "sensitive_pair_in_prose_is_masked_as_an_accepted_over_mask",
        "Q&A&token=notasecret",
        "Q&A&token=********",
    ),
    (
        "sensitive_pair_starting_a_token_is_masked",
        "apikey=SECRET&t=1",
        "apikey=********&t=1",
    ),
    (
        "both_sensitive_path_segments_after_other_free_text_are_masked",
        "GET token/apikey/SECRETA1",
        "GET token/********/********",
    ),
    (
        "both_sensitive_path_segments_in_a_path_are_masked",
        "/api/token/apikey/SECRETA2",
        "/api/token/********/********",
    ),
    (
        "sensitive_path_segment_ending_a_sensitive_pair_masks_the_next_pair_value",
        "a&apikey=k/token/&x=SECRETA3",
        "a&apikey=********&x=********",
    ),
    (
        "sensitive_path_segment_ending_a_leading_pair_masks_the_next_pair_with_it",
        "apikey=k/token/&SECRET=1",
        "apikey=********",
    ),
    (
        "sensitive_path_segment_ending_a_sensitive_value_masks_the_piece_after_it",
        "&token=/password/&SECRETA4",
        "&token=********",
    ),
    (
        "sensitive_path_segment_after_a_value_prefix_masks_the_piece_after_it",
        "a&token=x/apikey/&SECRETA5",
        "a&token=********",
    ),
    (
        "sensitive_pair_starting_the_free_text_is_masked",
        "apikey=SECRETB1&t=1",
        "apikey=********&t=1",
    ),
    (
        "sensitive_pair_after_free_text_ending_in_a_question_mark_is_masked",
        "what? apikey=SECRETB2",
        "what? apikey=********",
    ),
    (
        "sensitive_pair_inside_free_text_is_masked_and_the_rest_kept",
        "failed with apikey=SECRETB3 for database Foo",
        "failed with apikey=******** for database Foo",
    ),
    (
        "sensitive_key_spaced_from_its_equals_sign_is_masked",
        "apikey =SECRETB4",
        "apikey =********",
    ),
    (
        "sensitive_key_spaced_on_both_sides_of_its_equals_sign_is_masked",
        "apikey = SECRET",
        "apikey = ********",
    ),
    (
        "sensitive_header_name_spaced_on_both_sides_of_its_equals_sign_is_masked",
        "X-Api-Key = SECRET",
        "X-Api-Key = ********",
    ),
    (
        "sensitive_pair_after_an_html_escaped_ampersand_is_masked",
        "/api?x=1&amp;apikey=SECRETB5",
        "/api?x=1&amp;apikey=********",
    ),
    (
        "semicolon_inside_a_pair_value_after_an_html_escaped_ampersand_is_masked_with_it",
        "/api?x=1&amp;apikey=a;SECRET",
        "/api?x=1&amp;apikey=********",
    ),
    (
        "sensitive_pair_between_semicolons_is_masked_up_to_the_next_semicolon",
        "/api;apikey=SECRETB6;x=1",
        "/api;apikey=********;x=1",
    ),
    (
        "sensitive_pair_after_a_semicolon_in_a_query_is_masked",
        "/api?x=1;apikey=SECRETB7",
        "/api?x=1;apikey=********",
    ),
    (
        "sensitive_pair_introduced_by_a_semicolon_ends_at_the_next_semicolon",
        "/api;apikey=S;x=1",
        "/api;apikey=********;x=1",
    ),
    (
        "sensitive_pair_introduced_by_a_semicolon_after_a_query_runs_to_the_token_end",
        "/api?x=1;apikey=S",
        "/api?x=1;apikey=********",
    ),
    (
        "semicolon_inside_a_query_pair_value_is_masked_with_it",
        "?password=abc;def",
        "?password=********",
    ),
    (
        "semicolon_inside_a_leading_pair_value_is_masked_up_to_the_next_pair",
        "apikey=a;b&t=1",
        "apikey=********&t=1",
    ),
    (
        "semicolon_starting_a_query_pair_value_is_masked_with_it",
        "token?token=;:SECRET",
        "token?token=********",
    ),
    (
        "header_value_after_a_sensitive_header_name_is_masked",
        "X-Api-Key: SECRETC1",
        "X-Api-Key: ********",
    ),
    (
        "value_after_a_sensitive_key_and_colon_is_masked",
        "apikey: SECRETC2",
        "apikey: ********",
    ),
    (
        "authorization_credential_is_masked_and_its_scheme_kept",
        "Authorization: Bearer SECRETC3",
        "Authorization: Bearer ********",
    ),
    (
        "authorization_header_and_scheme_match_in_any_case",
        "authorization: bearer SECRET",
        "authorization: bearer ********",
    ),
    (
        "authorization_credential_after_basic_is_masked_and_the_scheme_kept",
        "Authorization: Basic SECRET",
        "Authorization: Basic ********",
    ),
    (
        "authorization_credential_after_digest_is_masked_and_the_scheme_kept",
        "Authorization: Digest SECRET",
        "Authorization: Digest ********",
    ),
    (
        "authorization_credential_after_token_is_masked_and_the_scheme_kept",
        "Authorization: token SECRET",
        "Authorization: token ********",
    ),
    (
        "authorization_value_without_a_scheme_is_masked",
        "Authorization: SECRET",
        "Authorization: ********",
    ),
    (
        "sensitive_header_name_pair_inside_free_text_is_masked",
        "header X-Api-Key=SECRETC4 rejected",
        "header X-Api-Key=******** rejected",
    ),
    (
        "sensitive_key_and_colon_in_one_token_is_masked",
        "apikey:SECRET",
        "apikey:********",
    ),
    (
        "sensitive_header_name_and_colon_in_one_token_is_masked_up_to_the_next_pair",
        "X-Api-Key:SECRET&t=1",
        "X-Api-Key:********&t=1",
    ),
    (
        "colon_after_a_sensitive_key_in_a_query_is_not_a_separator",
        "/api?apikey:x",
        "/api?apikey:x",
    ),
    (
        "compact_embedded_json_sensitive_value_is_masked",
        r#"{"apikey":"SECRETD1"}"#,
        r#"{"apikey":"********"}"#,
    ),
    (
        "spaced_embedded_json_sensitive_value_is_masked_and_the_rest_kept",
        r#"response body {"apiKey": "SECRETD2", "ok": false}"#,
        r#"response body {"apiKey": "********", "ok": false}"#,
    ),
    (
        "embedded_json_sensitive_value_with_an_escaped_quote_is_masked_whole",
        r#"{"apikey": "a\"SECRET", "ok": false}"#,
        r#"{"apikey": "********", "ok": false}"#,
    ),
    (
        "embedded_json_sensitive_value_ending_in_an_escaped_backslash_is_masked",
        r#"{"apikey": "S\\"}"#,
        r#"{"apikey": "********"}"#,
    ),
    (
        "embedded_json_escaped_backslash_before_a_quote_ends_the_masked_value",
        r#"{"apikey": "a\\"}, "ok": "S"}"#,
        r#"{"apikey": "********"}, "ok": "S"}"#,
    ),
    (
        "embedded_json_escaped_quote_inside_a_sensitive_value_is_masked_with_it",
        r#"{"apikey": "a\"b"}"#,
        r#"{"apikey": "********"}"#,
    ),
    (
        "embedded_json_quote_after_three_backslashes_is_masked_with_the_value",
        r#"{"apikey": "a\\\"SECRET"}"#,
        r#"{"apikey": "********"}"#,
    ),
    (
        "embedded_json_sensitive_key_matches_in_any_case",
        r#"response {"Token": "SECRET"} rejected"#,
        r#"response {"Token": "********"} rejected"#,
    ),
    (
        "unterminated_embedded_json_sensitive_value_is_unchanged",
        r#"{"apikey": "SECRET"#,
        r#"{"apikey": "SECRET"#,
    ),
    (
        "non_string_embedded_json_sensitive_value_is_unchanged",
        r#"{"apikey": 12345}"#,
        r#"{"apikey": 12345}"#,
    ),
    (
        "sensitive_pair_after_a_second_question_mark_in_a_token_is_masked",
        "/a?x=1,/b?apikey=SECRETE1",
        "/a?x=1,/b?apikey=********",
    ),
    (
        "sensitive_pair_in_a_nested_redirect_query_is_masked",
        "/x?redirect=/x?apikey=SECRETE2",
        "/x?redirect=/x?apikey=********",
    ),
    (
        "sensitive_pair_after_a_hash_in_a_token_is_masked",
        "see#/api?apikey=SECRETE3",
        "see#/api?apikey=********",
    ),
    (
        "sensitive_path_segment_after_a_question_mark_is_masked",
        "x?/api/token/SECRETE4",
        "x?/api/token/********",
    ),
    (
        "harmless_value_after_a_sensitive_key_and_equals_sign_is_masked",
        "token=abc processed 3 items",
        "token=******** processed 3 items",
    ),
    (
        "harmless_word_after_a_sensitive_key_and_colon_is_masked",
        "password: reset sent",
        "password: ******** sent",
    ),
    (
        "whitespace_around_a_masked_value_after_a_sensitive_key_is_kept",
        "apikey:\t SECRET\nnext line",
        "apikey:\t ********\nnext line",
    ),
    (
        "sensitive_key_without_a_separator_is_unchanged",
        "token expired",
        "token expired",
    ),
    (
        "colon_after_a_harmless_key_is_unchanged",
        "Database key: value pairs are fine",
        "Database key: value pairs are fine",
    ),
    (
        "free_text_with_an_ampersand_and_a_bare_sensitive_key_is_unchanged",
        "Q&A session, password reset sent",
        "Q&A session, password reset sent",
    ),
    (
        "path_split_by_a_newline_is_unchanged",
        "/api/token/\nS",
        "/api/token/\nS",
    ),
    (
        "empty_sensitive_query_value_before_whitespace_masks_only_up_to_the_whitespace",
        "?apikey= S",
        "?apikey=******** S",
    ),
    (
        "http_url_sensitive_pair_after_whitespace_in_its_query_is_masked",
        "https://h.invalid/api?q=a b&apikey=S",
        "https://h.invalid/api?q=a b&apikey=********",
    ),
    (
        "scheme_less_query_value_before_a_status_code_is_masked",
        "GET /api?apikey=S returned 401",
        "GET /api?apikey=******** returned 401",
    ),
    (
        "http_url_standing_alone_in_free_text_keeps_its_query_masking",
        "see https://h.invalid/api?apikey=SECRET now",
        "see https://h.invalid/api?apikey=******** now",
    ),
    (
        "http_url_value_glued_to_a_sensitive_key_is_masked",
        "token=https://h/SECRET",
        "token=********",
    ),
    (
        "http_url_value_glued_to_a_sensitive_key_after_a_newline_is_masked",
        "x\ntoken=https://h/SECRET",
        "x\ntoken=********",
    ),
    (
        "http_url_value_glued_to_a_sensitive_key_after_a_tab_is_masked",
        "x\ttoken=https://h/SECRET",
        "x\ttoken=********",
    ),
    (
        "http_url_value_glued_to_a_sensitive_key_is_masked_up_to_the_next_pair",
        "apikey=https://h.invalid/SECRET&t=1",
        "apikey=********&t=1",
    ),
    (
        "http_url_value_glued_to_a_sensitive_header_name_is_masked",
        "X-Api-Key=https://h/SECRET",
        "X-Api-Key=********",
    ),
    (
        "http_url_value_glued_to_a_sensitive_key_inside_free_text_is_masked",
        "failed with password=http://h/SECRET for database",
        "failed with password=******** for database",
    ),
    (
        "http_url_value_of_a_semicolon_pair_is_masked_up_to_the_next_semicolon",
        "/api;apikey=https://h/SECRET;x=1",
        "/api;apikey=********;x=1",
    ),
    (
        "http_url_value_glued_to_a_sensitive_key_and_colon_is_masked",
        "apikey:https://h/SECRET",
        "apikey:********",
    ),
    (
        "http_url_glued_after_a_sensitive_path_segment_is_masked",
        "/api/token/https://h/SECRET",
        "/api/token/********",
    ),
    (
        "url_user_info_is_masked_whole",
        "https://user:sentinel-secret@example.invalid/path",
        "https://********@example.invalid/path",
    ),
    (
        "url_user_info_bare_token_is_masked",
        "https://sentinel-secret@example.invalid",
        "https://********@example.invalid",
    ),
    (
        "url_user_info_is_masked_for_uppercase_scheme",
        "HTTPS://u:sentinel-secret@example.invalid",
        "HTTPS://********@example.invalid",
    ),
    (
        "url_user_info_is_masked_inside_diagnostic_prose",
        "request to https://user:sentinel-secret@example.invalid/check failed",
        "request to https://********@example.invalid/check failed",
    ),
    (
        "url_user_info_and_sensitive_query_are_both_masked",
        "https://user:sentinel-secret@example.invalid/check?name=visible&apikey=query-secret",
        "https://********@example.invalid/check?name=visible&apikey=********",
    ),
    (
        "at_signs_outside_the_url_authority_are_unchanged",
        "https://example.invalid/@name?x=a@b",
        "https://example.invalid/@name?x=a@b",
    ),
    (
        "url_user_info_ends_at_the_last_at_sign_of_the_authority",
        "https://u:p@ss@example.invalid",
        "https://********@example.invalid",
    ),
    (
        "compound_key_with_an_underscore_header_prefix_is_masked",
        "x_api_key=SECRET",
        "x_api_key=********",
    ),
    (
        "upper_case_compound_key_and_colon_in_one_token_is_masked",
        "X_API_KEY:SECRET",
        "X_API_KEY:********",
    ),
    (
        "header_name_ending_in_a_sensitive_key_is_masked",
        "X-Auth-Token: SECRET",
        "X-Auth-Token: ********",
    ),
    (
        "compound_key_ending_in_token_is_masked",
        "access_token=SECRET",
        "access_token=********",
    ),
    (
        "compound_key_ending_in_token_and_a_colon_is_masked",
        "refresh_token: SECRET",
        "refresh_token: ********",
    ),
    (
        "compound_key_ending_in_secret_is_masked",
        "client_secret=SECRET",
        "client_secret=********",
    ),
    (
        "header_name_api_key_is_masked",
        "X-Api-Key=SECRET",
        "X-Api-Key=********",
    ),
    (
        "header_name_ending_in_token_is_masked",
        "X-Auth-Token=SECRET",
        "X-Auth-Token=********",
    ),
    (
        "refresh_token_pair_is_masked",
        "refresh_token=SECRET",
        "refresh_token=********",
    ),
    (
        "proxy_password_pair_is_masked",
        "proxy_password=SECRET",
        "proxy_password=********",
    ),
    (
        "hyphenated_compound_api_key_is_masked",
        "my-apikey=SECRET",
        "my-apikey=********",
    ),
    (
        "compound_key_ending_in_a_sensitive_key_is_masked_as_an_accepted_over_mask",
        "next_page_token=2",
        "next_page_token=********",
    ),
    (
        "sensitive_key_glued_to_a_word_is_unchanged",
        "mytoken=x",
        "mytoken=x",
    ),
    (
        "sensitive_key_glued_to_another_key_is_unchanged",
        "authtoken=x",
        "authtoken=x",
    ),
    (
        "authorization_scheme_glued_to_its_colon_is_kept_and_the_credential_masked",
        "Authorization:Bearer SECRET",
        "Authorization:Bearer ********",
    ),
    (
        "authorization_colon_spaced_on_both_sides_masks_the_credential",
        "Authorization : Bearer SECRET",
        "Authorization : Bearer ********",
    ),
    (
        "authorization_colon_glued_to_the_scheme_after_a_space_masks_the_credential",
        "Authorization :Bearer SECRET",
        "Authorization :Bearer ********",
    ),
    (
        "authorization_colon_between_tabs_masks_the_credential",
        "Authorization\t:\t Bearer SECRET",
        "Authorization\t:\t Bearer ********",
    ),
    (
        "authorization_ntlm_scheme_is_kept_and_the_credential_masked",
        "Authorization: NTLM SECRET",
        "Authorization: NTLM ********",
    ),
    (
        "authorization_negotiate_scheme_is_kept_and_the_credential_masked",
        "Authorization: Negotiate SECRET",
        "Authorization: Negotiate ********",
    ),
    (
        "authorization_word_that_is_not_only_letters_is_masked_with_the_token_after_it",
        "Authorization: Bearer: SECRET",
        "Authorization: ******** ********",
    ),
    (
        "proxy_authorization_scheme_is_kept_and_the_credential_masked",
        "Proxy-Authorization: Basic SECRET",
        "Proxy-Authorization: Basic ********",
    ),
    (
        "embedded_json_authorization_value_is_masked_whole",
        r#"{"Authorization": "Bearer SECRET"}"#,
        r#"{"Authorization": "********"}"#,
    ),
    (
        "authorization_letters_only_credential_before_more_text_is_read_as_a_scheme",
        "Authorization: abcdef rejected",
        "Authorization: abcdef ********",
    ),
    (
        "authorization_word_with_the_token_after_it_on_the_next_line_masks_both",
        "Authorization: Bearer\nSECRET",
        "Authorization: ********\n********",
    ),
    (
        "authorization_word_with_the_token_after_it_past_a_carriage_return_masks_both",
        "Authorization: Bearer\r SECRET9",
        "Authorization: ********\r ********",
    ),
    (
        "authorization_credential_before_a_vertical_tab_masks_both",
        "Authorization: SECRET\u{0b}more",
        "Authorization: ********\u{0b}********",
    ),
    (
        "authorization_credential_before_a_form_feed_masks_both",
        "Authorization: SECRET\u{0c}more",
        "Authorization: ********\u{0c}********",
    ),
    (
        "authorization_credential_before_a_next_line_masks_both",
        "Authorization: SECRET\u{85}more",
        "Authorization: ********\u{85}********",
    ),
    (
        "authorization_credential_before_a_line_separator_masks_both",
        "Authorization: SECRET\u{2028}more",
        "Authorization: ********\u{2028}********",
    ),
    (
        "authorization_credential_before_a_paragraph_separator_masks_both",
        "Authorization: SECRET\u{2029}more",
        "Authorization: ********\u{2029}********",
    ),
    (
        "proxy_authorization_credential_before_a_line_separator_masks_both",
        "Proxy-Authorization: SECRET\u{2028}more",
        "Proxy-Authorization: ********\u{2028}********",
    ),
    (
        "authorization_credential_masks_the_first_token_of_the_next_line_too",
        "Authorization: SECRET\nnext line",
        "Authorization: ********\n******** line",
    ),
    (
        "authorization_credential_glued_to_its_colon_is_masked",
        "Authorization:SECRET",
        "Authorization:********",
    ),
    (
        "proxy_authorization_credential_glued_to_its_colon_is_masked",
        "Proxy-Authorization:SECRET",
        "Proxy-Authorization:********",
    ),
    (
        "authorization_after_an_opening_parenthesis_masks_the_credential",
        "(Authorization: Bearer SECRET)",
        "(Authorization: Bearer ********)",
    ),
    (
        "sensitive_key_after_an_opening_parenthesis_keeps_the_closing_one",
        "(apikey: SECRET)",
        "(apikey: ********)",
    ),
    (
        "sensitive_pair_after_an_opening_parenthesis_keeps_the_closing_one",
        "foo(apikey=S)",
        "foo(apikey=********)",
    ),
    (
        "sensitive_pair_after_a_comma_is_masked",
        "foo,apikey=SECRET",
        "foo,apikey=********",
    ),
    (
        "sensitive_pair_after_a_hash_glued_to_a_word_is_masked",
        "x#token=SECRET",
        "x#token=********",
    ),
    (
        "sensitive_pair_after_non_ascii_text_is_masked",
        "日本apikey=SECRET",
        "日本apikey=********",
    ),
    (
        "sensitive_pair_after_a_double_quote_is_masked",
        "x\"apikey=SECRET",
        "x\"apikey=********",
    ),
    (
        "sensitive_pair_after_a_single_quote_is_masked",
        "x'apikey=SECRET",
        "x'apikey=********",
    ),
    (
        "sensitive_pair_after_a_dot_is_masked",
        "x.apikey=SECRET",
        "x.apikey=********",
    ),
    (
        "sensitive_pair_after_a_slash_is_masked",
        "x/apikey=SECRET",
        "x/apikey=********",
    ),
    (
        "sensitive_pair_after_an_opening_bracket_is_masked",
        "x[apikey=SECRET",
        "x[apikey=********",
    ),
    (
        "sensitive_pair_after_a_comma_runs_past_a_semicolon_to_the_next_pair",
        "foo,apikey=a;b&t=1",
        "foo,apikey=********&t=1",
    ),
    (
        "colon_equals_spaced_from_a_sensitive_key_masks_the_next_token",
        "apikey := SECRET",
        "apikey := ********",
    ),
    (
        "colon_equals_after_a_sensitive_key_in_one_token_masks_the_value",
        "apikey:=S",
        "apikey:=********",
    ),
    (
        "empty_path_segments_after_a_sensitive_segment_are_skipped",
        "/api/token//SECRET",
        "/api/token//********",
    ),
    (
        "percent_encoded_equals_sign_after_a_sensitive_key_is_a_separator",
        "apikey%3DSECRET",
        "apikey%3D********",
    ),
    (
        "lower_case_percent_encoded_colon_after_a_sensitive_key_is_a_separator",
        "token%3aS",
        "token%3a********",
    ),
    (
        "json_escaped_inside_free_text_masks_the_sensitive_value",
        r#"{\"apikey\":\"SECRET\"}"#,
        r#"{\"apikey\":\"********\"}"#,
    ),
    (
        "json_escaped_inside_free_text_ends_the_masked_value_at_the_next_escaped_quote",
        r#"{\"apikey\": \"S\", \"ok\": \"visible\"}"#,
        r#"{\"apikey\": \"********\", \"ok\": \"visible\"}"#,
    ),
    (
        "embedded_json_header_name_ending_in_a_sensitive_key_is_masked",
        r#"{"X-Api-Key": "SECRET"}"#,
        r#"{"X-Api-Key": "********"}"#,
    ),
    (
        "compound_path_segment_ending_in_token_masks_the_next_segment",
        "/api/access_token/SECRET",
        "/api/access_token/********",
    ),
    (
        "header_name_path_segment_masks_the_next_segment_of_an_http_url",
        "https://h/api/x-api-key/SECRET",
        "https://h/api/x-api-key/********",
    ),
    (
        "compound_path_segment_ending_in_secret_masks_the_next_segment",
        "/api/client_secret/SECRET",
        "/api/client_secret/********",
    ),
    (
        "colon_equals_ending_a_sensitive_key_token_masks_the_next_token",
        "apikey:= SECRET",
        "apikey:= ********",
    ),
    (
        "percent_encoded_colon_ending_a_sensitive_key_token_masks_the_next_token",
        "apikey%3A SECRET",
        "apikey%3A ********",
    ),
    (
        "colon_after_a_key_starting_after_a_parenthesis_is_a_separator",
        "(apikey:SECRET)",
        "(apikey:********)",
    ),
    (
        "colon_after_a_key_starting_after_a_comma_is_a_separator",
        ",token:SECRET",
        ",token:********",
    ),
    (
        "lower_case_percent_encoded_equals_sign_after_a_sensitive_key_is_a_separator",
        "apikey%3dSECRET",
        "apikey%3d********",
    ),
    (
        "upper_case_percent_encoded_colon_after_a_sensitive_key_is_a_separator",
        "apikey%3ASECRET",
        "apikey%3A********",
    ),
    (
        "lower_case_percent_encoded_colon_ending_a_sensitive_key_token_masks_the_next_token",
        "apikey%3a SECRET",
        "apikey%3a ********",
    ),
    (
        "closing_parenthesis_without_an_opener_is_part_of_the_value",
        "apikey=SEC)",
        "apikey=********",
    ),
    (
        "url_host_that_is_a_sensitive_key_masks_the_port_and_path",
        "https://token:443/x",
        "https://token:********",
    ),
    (
        "prefilter_passes_a_secret_key_split_by_a_hyphen",
        "sec-ret=S",
        "sec-ret=********",
    ),
    (
        "prefilter_passes_a_token_key_split_by_an_underscore",
        "to_ken=S",
        "to_ken=********",
    ),
    (
        "prefilter_passes_a_token_key_split_by_hyphens_before_a_colon",
        "t-o-k-e-n: S",
        "t-o-k-e-n: ********",
    ),
    (
        "prefilter_passes_url_user_info",
        "https://u:p@h",
        "https://********@h",
    ),
    (
        "url_glued_to_a_key_ends_at_whitespace_before_a_later_glued_url",
        "token=https://a.invalid/x then=https://b.invalid/y",
        "token=******** then=https://b.invalid/y",
    ),
    (
        "closing_bracket_after_a_bracketed_pair_stays_visible",
        "foo[apikey=SEC]",
        "foo[apikey=********]",
    ),
    (
        "closing_brace_after_a_braced_pair_stays_visible",
        "foo{apikey=SEC}",
        "foo{apikey=********}",
    ),
    (
        "closing_parenthesis_after_a_key_token_without_an_opener_is_part_of_the_value",
        "apikey: SEC)",
        "apikey: ********",
    ),
    (
        "closing_bracket_followed_by_text_stays_inside_the_url",
        "(https://a.invalid)y@b.invalid/",
        "(https://********@b.invalid/",
    ),
    (
        "url_after_a_fragment_that_looks_like_a_query_keeps_its_own_user_info",
        "(https://a.invalid/x#?token=1#)(https://u:p@b.invalid/)",
        "(https://a.invalid/x#?token=********#)(https://********@b.invalid/)",
    ),
    (
        "url_after_a_plain_last_query_parameter_keeps_its_own_user_info",
        "(https://a.invalid/?token=1&x=2)(https://u:p@b.invalid/)",
        "(https://a.invalid/?token=********&x=2)(https://********@b.invalid/)",
    ),
    (
        "url_after_a_query_under_a_sensitive_path_keeps_its_own_user_info",
        "(https://a.invalid/token/?x=1)(https://u:p@b.invalid/)",
        "(https://a.invalid/token/?x=1)(https://********@b.invalid/)",
    ),
    (
        "url_glued_to_a_later_url_keeps_the_later_user_info",
        "https://a.invalid/xhttps://u:p@b.invalid/",
        "https://a.invalid/xhttps://********@b.invalid/",
    ),
    (
        "angle_bracketed_url_keeps_its_closing_bracket",
        "<https://a.invalid/x?token=S> more",
        "<https://a.invalid/x?token=********> more",
    ),
    (
        "braced_url_keeps_its_closing_brace",
        "{https://a.invalid/token/S} more",
        "{https://a.invalid/token/********} more",
    ),
    (
        "single_quoted_url_keeps_its_closing_quote",
        "'https://a.invalid/x?token=S' more",
        "'https://a.invalid/x?token=********' more",
    ),
    (
        "backquoted_url_keeps_its_closing_backquote",
        "`https://a.invalid/x?token=S` more",
        "`https://a.invalid/x?token=********` more",
    ),
    (
        "url_ending_in_a_sensitive_path_segment_runs_on_past_a_later_delimited_url",
        "'https://a.invalid/token/'(https://b.invalid/x)",
        "'https://a.invalid/token/********",
    ),
    (
        "url_ending_in_a_sensitive_query_key_runs_on_past_a_later_delimited_url",
        "'https://a.invalid/x?token='(https://b.invalid/x)",
        "'https://a.invalid/x?token=********",
    ),
    (
        "url_ending_in_a_later_sensitive_query_key_runs_on_past_a_later_delimited_url",
        "'https://a.invalid/x?a=1&token='(https://b.invalid/x)",
        "'https://a.invalid/x?a=1&token=********",
    ),
    (
        "cookie_header_without_a_value_is_kept",
        "Cookie:",
        "Cookie:",
    ),
];

#[test]
fn free_text_rules_alone_match_every_case() {
    let failures = FREE_TEXT_CASES
        .iter()
        .filter_map(|&(name, input, expected)| {
            let actual = redact_free_text(input);
            (actual != expected).then(|| format!("{name}: {actual:?}"))
        })
        .collect::<Vec<_>>();

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_url_value_ends_at_the_bracket_that_closes_before_the_url() {
    for (text, expected) in [
        (
            "{https://a.invalid/x?token=ghp_sentinel} more",
            "{https://a.invalid/x?token=********} more",
        ),
        (
            "(https://a.invalid/x?token=ghp_sentinel) more",
            "(https://a.invalid/x?token=********) more",
        ),
        (
            "[https://a.invalid/x?token=ghp_sentinel] more",
            "[https://a.invalid/x?token=********] more",
        ),
        (
            "{https://ghp_sentinel@a.invalid} more",
            "{https://********@a.invalid} more",
        ),
    ] {
        assert_eq!(redact_text(text), expected, "{text}");
    }
}

#[test]
fn a_value_ends_before_a_trailing_comma() {
    for (text, expected) in [
        ("token: ghp_sentinel, next", "token: ********, next"),
        ("token=ghp_sentinel, next", "token=********, next"),
        (
            "see https://a.invalid/x?token=ghp_sentinel, next",
            "see https://a.invalid/x?token=********, next",
        ),
        ("(apikey=ghp_sentinel), next", "(apikey=********), next"),
    ] {
        assert_eq!(redact_text(text), expected, "{text}");
    }
}
