//! A tiny persisted `key=value` settings file.
//!
//! Every setting lives in the same file, so writing one key must keep the
//! others: the language and the photographer's name are saved independently.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const CONFIG_DIR: &str = "collage-editor";
const CONFIG_FILE: &str = "settings.conf";

pub const LANGUAGE: &str = "language";
pub const PHOTOGRAPHER: &str = "photographer";

/// Reads one setting, or `None` when it is missing or the file is unreadable.
pub fn get(key: &str) -> Option<String> {
    let path = config_path()?;
    parse(&fs::read_to_string(path).ok()?).remove(key)
}

/// Writes one setting, keeping every other key in the file.
pub fn set(key: &str, value: &str) {
    let Some(path) = config_path() else {
        return;
    };

    let _ = write_to(&path, key, value);
}

fn write_to(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let mut values = fs::read_to_string(path)
        .map(|contents| parse(&contents))
        .unwrap_or_default();

    // Values are single-line by construction; strip line breaks so a pasted
    // name cannot corrupt the file.
    let value: String = value.chars().filter(|c| *c != '\n' && *c != '\r').collect();

    if value.is_empty() {
        values.remove(key);
    } else {
        values.insert(key.to_owned(), value);
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    fs::write(path, serialize(&values))
}

fn parse(contents: &str) -> BTreeMap<String, String> {
    contents
        .lines()
        .filter_map(|line| {
            let line = line.trim_start_matches('\u{feff}');
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            (!key.is_empty()).then(|| (key.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

fn serialize(values: &BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect()
}

fn config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|base| PathBuf::from(base).join(CONFIG_DIR).join(CONFIG_FILE))
    }

    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|base| {
            PathBuf::from(base)
                .join("Library")
                .join("Application Support")
                .join(CONFIG_DIR)
                .join(CONFIG_FILE)
        })
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|base| PathBuf::from(base).join(".config")))
            .map(|base| base.join(CONFIG_DIR).join(CONFIG_FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_one_key_keeps_the_others() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("settings.conf");

        write_to(&path, LANGUAGE, "sv").unwrap();
        write_to(&path, PHOTOGRAPHER, "Studio Ljus & Co").unwrap();
        write_to(&path, LANGUAGE, "en").unwrap();

        let values = parse(&fs::read_to_string(&path).unwrap());
        assert_eq!(values.get(LANGUAGE).map(String::as_str), Some("en"));
        assert_eq!(
            values.get(PHOTOGRAPHER).map(String::as_str),
            Some("Studio Ljus & Co")
        );
    }

    #[test]
    fn empty_values_remove_the_key_and_line_breaks_are_stripped() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.conf");

        write_to(&path, PHOTOGRAPHER, "Anna\nInjected=1").unwrap();
        let values = parse(&fs::read_to_string(&path).unwrap());
        assert_eq!(
            values.get(PHOTOGRAPHER).map(String::as_str),
            Some("AnnaInjected=1")
        );
        assert!(!values.contains_key("Injected"));

        write_to(&path, PHOTOGRAPHER, "").unwrap();
        assert!(!parse(&fs::read_to_string(&path).unwrap()).contains_key(PHOTOGRAPHER));
    }

    #[test]
    fn reads_the_legacy_language_only_file() {
        let values = parse("language=sv\n");
        assert_eq!(values.get(LANGUAGE).map(String::as_str), Some("sv"));
    }
}
