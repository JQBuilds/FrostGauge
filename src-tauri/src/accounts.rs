//! Read-only discovery of local multi-account config folders for Claude Code / Codex.
//!
//! An "account" here is simply another config folder that the unmodified official CLI
//! can be pointed at with `CLAUDE_CONFIG_DIR` / `CODEX_HOME`. Discovery only inspects
//! folder names and structure (never opens credential files or reads their contents).

use crate::storage::{AccountProfile, PROVIDER_ANTIGRAVITY, PROVIDER_CLAUDE, PROVIDER_CODEX};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiscoveredAccount {
    pub provider: String,
    pub config_dir: String,
    pub label: String,
    pub suggested_id: String,
}

/// Discover `~/.claude-*` and `~/.codex-*` folders that look like real CLI config dirs.
pub fn discover_local_accounts() -> Vec<DiscoveredAccount> {
    match dirs::home_dir() {
        Some(home) => discover_accounts_in(&home),
        None => Vec::new(),
    }
}

pub fn discover_accounts_in(home: &Path) -> Vec<DiscoveredAccount> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(home) else {
        return found;
    };
    let mut names: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if path.is_dir() {
                Some((name, path))
            } else {
                None
            }
        })
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in names {
        if let Some(suffix) = name.strip_prefix(".claude-") {
            if !suffix.is_empty() && looks_like_claude_dir(&path) {
                found.push(make_discovered(PROVIDER_CLAUDE, &path, suffix));
            }
        } else if let Some(suffix) = name.strip_prefix(".codex-") {
            if !suffix.is_empty() && looks_like_codex_dir(&path) {
                found.push(make_discovered(PROVIDER_CODEX, &path, suffix));
            }
        } else if let Some(suffix) = name.strip_prefix(".gemini-") {
            if !suffix.is_empty() && looks_like_antigravity_dir(&path) {
                found.push(make_discovered(PROVIDER_ANTIGRAVITY, &path, suffix));
            }
        }
    }
    found
}

/// An Antigravity account is an isolated gemini directory (e.g. `~/.gemini-work`) containing
/// `antigravity-cli/` (settings, installation id and the file-backed oauth token).
fn looks_like_antigravity_dir(dir: &Path) -> bool {
    dir.join("antigravity-cli").is_dir()
}

fn looks_like_claude_dir(dir: &Path) -> bool {
    dir.join("projects").is_dir()
        || dir.join("settings.json").is_file()
        || dir.join(".claude.json").is_file()
}

fn looks_like_codex_dir(dir: &Path) -> bool {
    dir.join("sessions").is_dir()
        || dir.join("config.toml").is_file()
        || dir.join("auth.json").is_file()
}

fn make_discovered(provider: &str, path: &Path, suffix: &str) -> DiscoveredAccount {
    let cleaned = suffix.replace(['-', '_'], " ");
    let label = title_case(cleaned.trim());
    let label = if label.is_empty() {
        suffix.to_string()
    } else {
        label
    };
    DiscoveredAccount {
        provider: provider.to_string(),
        config_dir: path.to_string_lossy().into_owned(),
        label,
        suggested_id: format!("{provider}:{}", suffix.to_ascii_lowercase()),
    }
}

fn title_case(raw: &str) -> String {
    raw.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a profile's config dir is eligible for multi-account monitoring.
#[allow(dead_code)]
pub fn provider_supports_accounts(provider: &str) -> bool {
    crate::storage::ACCOUNT_PROVIDERS.contains(&provider)
}

#[allow(dead_code)]
pub fn profile_from_discovered(item: &DiscoveredAccount) -> AccountProfile {
    AccountProfile {
        id: item.suggested_id.clone(),
        provider: item.provider.clone(),
        label: item.label.clone(),
        config_dir: item.config_dir.clone(),
        enabled: true,
        main: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_claude_and_codex_folders_and_ignores_non_matching_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join(".claude-work/projects")).unwrap();
        fs::create_dir_all(home.join(".claude").join("projects")).unwrap();
        fs::create_dir_all(home.join(".codex-personal/sessions")).unwrap();
        fs::create_dir_all(home.join(".codex").join("sessions")).unwrap();
        // Looks like a backup folder, not a CLI config dir: ignored.
        fs::create_dir_all(home.join(".claude-backup")).unwrap();
        // A plain file with a matching prefix is ignored too.
        fs::write(home.join(".codex-file"), b"x").unwrap();
        // Default folder without suffix is never reported as an extra account.
        fs::create_dir_all(home.join(".claude-")).unwrap();

        let found = discover_accounts_in(home);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].provider, PROVIDER_CLAUDE);
        assert_eq!(found[0].label, "Work");
        assert_eq!(found[0].suggested_id, "claude:work");
        assert!(found[0].config_dir.ends_with(".claude-work"));
        assert_eq!(found[1].provider, PROVIDER_CODEX);
        assert_eq!(found[1].label, "Personal");
        assert_eq!(found[1].suggested_id, "codex:personal");
    }

    #[test]
    fn discovers_codex_folder_by_config_file_only() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join(".codex-team")).unwrap();
        fs::write(home.join(".codex-team/config.toml"), b"").unwrap();
        let found = discover_accounts_in(home);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].provider, PROVIDER_CODEX);
        assert_eq!(found[0].label, "Team");
    }

    #[test]
    fn discovers_antigravity_gemini_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        fs::create_dir_all(home.join(".gemini-work/antigravity-cli")).unwrap();
        // Default ~/.gemini and unrelated folders are never reported.
        fs::create_dir_all(home.join(".gemini")).unwrap();
        fs::create_dir_all(home.join(".gemini-backup")).unwrap();
        let found = discover_accounts_in(home);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].provider, PROVIDER_ANTIGRAVITY);
        assert_eq!(found[0].label, "Work");
        assert_eq!(found[0].suggested_id, "antigravity:work");
        assert!(found[0].config_dir.ends_with(".gemini-work"));
    }

    #[test]
    fn supports_accounts_for_claude_codex_and_antigravity() {
        assert!(provider_supports_accounts(PROVIDER_CLAUDE));
        assert!(provider_supports_accounts(PROVIDER_CODEX));
        assert!(provider_supports_accounts(PROVIDER_ANTIGRAVITY));
        assert!(!provider_supports_accounts("kimi"));
    }
}
