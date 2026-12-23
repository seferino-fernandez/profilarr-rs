//! Rules every spec follows: names, titles and the policy presets.

use std::collections::BTreeSet;

use super::specs::specs;
use crate::Policy;

#[test]
fn operation_names_are_unique_snake_case() {
    let mut names = BTreeSet::new();
    for spec in specs() {
        assert!(names.insert(spec.name), "duplicate name {}", spec.name);
        assert!(
            spec.name
                .chars()
                .all(|character| character.is_ascii_lowercase() || character == '_'),
            "{}",
            spec.name
        );
    }
}

#[test]
fn titles_are_sentence_case_and_about_is_set() {
    for spec in specs() {
        let mut words = spec.title.split(' ');
        let first = words.next().unwrap_or_default();
        assert!(
            first.starts_with(|character: char| character.is_ascii_uppercase()),
            "{}: {}",
            spec.name,
            spec.title
        );
        for word in words {
            assert!(
                matches!(word, "Profilarr" | "OpenAPI" | "Arr")
                    || !word.starts_with(|character: char| character.is_ascii_uppercase()),
                "{}: {}",
                spec.name,
                spec.title
            );
        }
        assert!(!spec.about.trim().is_empty(), "{}", spec.name);
    }
}

#[test]
fn each_policy_preset_has_its_documented_flags() {
    let flags = |policy: Policy| {
        (
            policy.read_only,
            policy.destructive,
            policy.idempotent,
            policy.open_world,
        )
    };
    assert_eq!(flags(Policy::READ), (true, Some(false), true, false));
    assert_eq!(
        flags(Policy::CLOSED_CREATE),
        (false, Some(false), false, false)
    );
    assert_eq!(
        flags(Policy::CLOSED_UPDATE),
        (false, Some(false), true, false)
    );
    assert_eq!(
        flags(Policy::EXTERNAL_CREATE),
        (false, Some(false), false, true)
    );
    assert_eq!(
        flags(Policy::EXTERNAL_ACTION),
        (false, Some(false), false, true)
    );
    assert_eq!(
        flags(Policy::DESTRUCTIVE_UPDATE),
        (false, Some(true), true, false)
    );
    assert_eq!(flags(Policy::DELETE), (false, Some(true), true, false));
}
