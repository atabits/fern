//! Edits to the raw user PATH must preserve unrelated text, order, and empty fields.

pub(super) fn contains(value: &str, dir: &str) -> bool {
    fn normalized(path: &str) -> String {
        path.trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    }
    let dir = normalized(dir);
    value.split(';').any(|entry| normalized(entry) == dir)
}

pub(super) fn append(value: &str, dir: &str) -> String {
    if value.is_empty() {
        dir.to_owned()
    } else {
        format!("{value};{dir}")
    }
}

/// Only remove the exact segment written by us. Ambiguous duplicates are left alone.
pub(super) fn remove(value: &str, dir: &str) -> Option<String> {
    let parts: Vec<_> = value.split(';').collect();
    if parts.iter().filter(|&&s| s == dir).count() != 1 {
        return None;
    }
    Some(
        parts
            .into_iter()
            .filter(|&s| s != dir)
            .collect::<Vec<_>>()
            .join(";"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_round_trip_preserves_expansions_empty_fields_and_long_values() {
        let dir = r"C:\Users\Me\Fern\bin";
        let original = format!(r"%USERPROFILE%\bin;;{};", "x".repeat(4096));
        let updated = append(&original, dir);
        assert!(contains(&updated, r"c:/Users/Me/Fern/Bin/"));
        assert!(!contains(&original, dir));
        assert_eq!(remove(&updated, dir).as_ref(), Some(&original));
        assert_eq!(remove(&append(&updated, dir), dir), None);
        assert_eq!(remove(r"C:\Other", dir), None);
        assert_eq!(append("", dir), dir);
    }
}
