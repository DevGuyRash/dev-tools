//! Functional groups in presentation order. The first spelling is the catalog
//! identity. Only category comparisons use aliases, never task ID comparisons.
use std::collections::BTreeSet;

const GROUPS: &[(&[&str], &str)] = &[
    (&["system", "system-packages"], "System Packages"),
    (&["language", "developer-tools"], "Developer Tools"),
    (&["agent-tooling"], "Agent Tooling"),
    (
        &["android-mobile", "mobile-reverse-engineering"],
        "Mobile & Reverse Engineering",
    ),
    (&["game-dev", "game-development"], "Game Development"),
    (&["maintenance"], "Maintenance"),
    (&["custom"], "Custom"),
];

pub(crate) fn rank(category: &str) -> usize {
    GROUPS
        .iter()
        .position(|(names, label)| {
            names.contains(&category) || label.eq_ignore_ascii_case(category)
        })
        .unwrap_or(GROUPS.len())
}

pub(crate) fn canonical(category: &str) -> &str {
    GROUPS
        .get(rank(category))
        .map_or(category, |(names, _)| names[0])
}

pub(crate) fn display_name(category: &str) -> String {
    GROUPS
        .get(rank(category))
        .map_or(category, |(_, label)| label)
        .to_owned()
}

pub(crate) fn selected(requested: &BTreeSet<String>, id: &str, category: &str) -> bool {
    let category = canonical(category);
    requested.contains(id) || requested.iter().any(|name| canonical(name) == category)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_match_both_ways_without_rewriting_task_ids_or_custom_names() {
        for (name, alias) in [
            ("system", "system-packages"),
            ("language", "developer-tools"),
            ("android-mobile", "mobile-reverse-engineering"),
            ("game-dev", "game-development"),
        ] {
            assert_eq!(canonical(alias), name);
            assert!(selected(&BTreeSet::from([name.into()]), "fixture", alias));
            assert!(selected(&BTreeSet::from([alias.into()]), "fixture", name));
            assert!(!selected(&BTreeSet::from([name.into()]), alias, "other"));
        }
        assert_eq!(canonical("Developer Tools"), "language");
        assert_eq!(display_name("lab/tools"), "lab/tools");
        assert_eq!(display_name("Lab/tools"), "Lab/tools");
        assert_eq!(canonical("local/developer-tools"), "local/developer-tools");
        assert_ne!(canonical("my-tooling"), canonical("my_tooling"));
    }
}
