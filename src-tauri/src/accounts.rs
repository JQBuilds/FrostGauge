//! Read-only discovery of local multi-account config folders for Claude Code / Codex.
//!
//! An "account" here is simply another config folder that the unmodified official CLI
//! can be pointed at with `CLAUDE_CONFIG_DIR` / `CODEX_HOME`. Discovery only inspects
//! folder names and structure (never opens credential files or reads their contents).
//!
//! Orca (stablyai/orca) managed accounts are discovered too: Orca stores each managed Codex
//! account as `<userData>/codex-accounts/<id>/home` and each managed Claude account as
//! `<userData>/claude-profiles/<id>/home`. Those folders are ordinary isolated CLI config
//! folders, so FrostGauge can monitor them with the same environment-variable override.
//! Only non-secret account labels (display name / workspace label / email local part) are
//! read from Orca's `profile-state.db`; Orca's encrypted Antigravity vault is never touched.
//!
//! FrostGauge also keeps its own dedicated account folders under
//! `<app data>/accounts/<provider>/<slug>` (like Orca's managed account homes) so users do not
//! have to scatter `~/.claude-*` folders in their home directory.

use crate::storage::{
    accounts_root_dir, AccountProfile, ACCOUNT_PROVIDERS, PROVIDER_ANTIGRAVITY, PROVIDER_CLAUDE,
    PROVIDER_CODEX,
};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiscoveredAccount {
    pub provider: String,
    pub config_dir: String,
    pub label: String,
    pub suggested_id: String,
}

/// Discover `~/.claude-*` / `~/.codex-*` / `~/.gemini-*` folders, Orca-managed account homes and
/// FrostGauge's own managed account folders.
pub fn discover_local_accounts() -> Vec<DiscoveredAccount> {
    let mut found = Vec::new();
    if let Some(home) = dirs::home_dir() {
        found = discover_accounts_in(&home);
    }
    for item in discover_orca_accounts_in_all() {
        let duplicate = found
            .iter()
            .any(|existing| existing.config_dir.eq_ignore_ascii_case(&item.config_dir));
        if !duplicate {
            found.push(item);
        }
    }
    for item in discover_managed_accounts_in(&managed_accounts_root()) {
        let duplicate = found
            .iter()
            .any(|existing| existing.config_dir.eq_ignore_ascii_case(&item.config_dir));
        if !duplicate {
            found.push(item);
        }
    }
    found
}

fn discover_orca_accounts_in_all() -> Vec<DiscoveredAccount> {
    match orca_user_data_dir() {
        Some(user_data) => discover_orca_accounts_in(&user_data),
        None => Vec::new(),
    }
}

/// Root folder for FrostGauge-managed account config directories.
pub fn managed_accounts_root() -> PathBuf {
    accounts_root_dir()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CreatedManagedAccount {
    pub config_dir: String,
    pub label: String,
}

/// Create a unique dedicated account folder for `provider` named after `name`.
/// The folder lives under `<app data>/accounts/<provider>/<slug>` and is returned together
/// with the display label so the caller can register it as an account profile.
pub fn create_managed_account_dir(
    provider: &str,
    name: &str,
) -> Result<CreatedManagedAccount, String> {
    create_managed_account_dir_in(&managed_accounts_root(), provider, name)
}

pub fn create_managed_account_dir_in(
    root: &Path,
    provider: &str,
    name: &str,
) -> Result<CreatedManagedAccount, String> {
    let provider = provider.trim().to_ascii_lowercase();
    if !ACCOUNT_PROVIDERS.contains(&provider.as_str()) {
        return Err(format!("Unsupported account provider: {provider}"));
    }
    let label = name.trim();
    if label.is_empty() {
        return Err("Account name is required".to_string());
    }
    if label.chars().count() > 48 {
        return Err("Account name is too long (max 48 characters)".to_string());
    }
    let provider_dir = root.join(&provider);
    fs::create_dir_all(&provider_dir)
        .map_err(|err| format!("Could not create {}: {err}", provider_dir.display()))?;
    let base_slug = slugify_account_name(label);
    let mut slug = base_slug.clone();
    let mut suffix = 2;
    while provider_dir.join(&slug).exists() {
        slug = format!("{base_slug}-{suffix}");
        suffix += 1;
    }
    let dir = provider_dir.join(&slug);
    fs::create_dir_all(&dir).map_err(|err| format!("Could not create {}: {err}", dir.display()))?;
    Ok(CreatedManagedAccount {
        config_dir: dir.to_string_lossy().into_owned(),
        label: label.to_string(),
    })
}

fn slugify_account_name(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        "account".to_string()
    } else {
        slug
    }
}

/// Discover accounts inside FrostGauge's own `<app data>/accounts/<provider>/<slug>` tree.
pub fn discover_managed_accounts_in(root: &Path) -> Vec<DiscoveredAccount> {
    let mut found = Vec::new();
    for &provider in ACCOUNT_PROVIDERS {
        let provider_dir = root.join(provider);
        let Ok(entries) = fs::read_dir(&provider_dir) else {
            continue;
        };
        let mut dirs: Vec<(String, PathBuf)> = entries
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
        dirs.sort_by(|a, b| a.0.cmp(&b.0));
        for (slug, path) in dirs {
            let looks_valid = match provider {
                PROVIDER_CLAUDE => looks_like_claude_dir(&path),
                PROVIDER_CODEX => looks_like_codex_dir(&path),
                PROVIDER_ANTIGRAVITY => looks_like_antigravity_dir(&path),
                _ => false,
            };
            if !looks_valid {
                continue;
            }
            let label = slug.replace(['-', '_'], " ");
            let label = title_case(label.trim());
            found.push(DiscoveredAccount {
                provider: provider.to_string(),
                config_dir: path.to_string_lossy().into_owned(),
                label: if label.is_empty() { slug.clone() } else { label },
                suggested_id: format!("{provider}:{slug}"),
            });
        }
    }
    found
}

/// Electron `userData` directory used by Orca on this platform.
pub fn orca_user_data_dir() -> Option<PathBuf> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        dirs::data_dir().map(|dir| dir.join("orca"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        dirs::config_dir().map(|dir| dir.join("orca"))
    }
}

/// Discover Orca-managed Codex / Claude account homes inside Orca's userData directory.
/// Folder structure is validated; only non-secret labels are read from Orca's settings store.
pub fn discover_orca_accounts_in(user_data: &Path) -> Vec<DiscoveredAccount> {
    let labels = orca_account_labels(user_data);
    let mut found = Vec::new();
    collect_orca_managed(
        user_data,
        "codex-accounts",
        PROVIDER_CODEX,
        &labels,
        &mut found,
    );
    collect_orca_managed(
        user_data,
        "claude-profiles",
        PROVIDER_CLAUDE,
        &labels,
        &mut found,
    );
    collect_orca_managed(
        user_data,
        "claude-accounts",
        PROVIDER_CLAUDE,
        &labels,
        &mut found,
    );
    found
}

fn collect_orca_managed(
    user_data: &Path,
    folder: &str,
    provider: &str,
    labels: &HashMap<String, String>,
    found: &mut Vec<DiscoveredAccount>,
) {
    let root = user_data.join(folder);
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    let mut accounts: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let home = entry.path().join("home");
            if home.is_dir() {
                Some((id, home))
            } else {
                None
            }
        })
        .collect();
    accounts.sort_by(|a, b| a.0.cmp(&b.0));
    for (id, home) in accounts {
        let looks_valid = if provider == PROVIDER_CODEX {
            looks_like_codex_dir(&home)
        } else {
            looks_like_claude_dir(&home)
        };
        if !looks_valid {
            continue;
        }
        let config_dir = home.to_string_lossy().into_owned();
        if found
            .iter()
            .any(|existing| existing.config_dir.eq_ignore_ascii_case(&config_dir))
        {
            continue;
        }
        let short: String = id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect();
        let provider_name = if provider == PROVIDER_CODEX {
            "Codex"
        } else {
            "Claude"
        };
        let label = labels
            .get(&id)
            .or_else(|| labels.get(&format!("{provider}:{id}")))
            .cloned()
            .unwrap_or_else(|| {
                if short.is_empty() {
                    format!("Orca {provider_name}")
                } else {
                    format!("Orca {provider_name} {short}")
                }
            });
        let suffix = if short.is_empty() {
            "orca".to_string()
        } else {
            format!("orca-{short}")
        };
        found.push(DiscoveredAccount {
            provider: provider.to_string(),
            config_dir,
            label,
            suggested_id: format!("{provider}:{suffix}"),
        });
    }
}

/// Best-effort read of Orca's non-secret account labels from `profile-state.db`.
/// Failure (missing file, locked database, schema change) simply yields empty labels.
fn orca_account_labels(user_data: &Path) -> HashMap<String, String> {
    let mut labels = HashMap::new();
    let db_path = user_data
        .join("profiles")
        .join("local-default")
        .join("profile-state.db");
    if !db_path.is_file() {
        return labels;
    }
    let Ok(conn) = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return labels;
    };
    let payload: Result<String, _> = conn.query_row(
        "SELECT payload FROM profile_state_documents WHERE domain = 'settings'",
        [],
        |row| row.get(0),
    );
    let Ok(payload) = payload else {
        return labels;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&payload) else {
        return labels;
    };
    if let Some(map) = doc
        .get("managedAccountDisplayNames")
        .and_then(Value::as_object)
    {
        for (key, value) in map {
            let Some(name) = value
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
            else {
                continue;
            };
            labels.insert(key.clone(), name.to_string());
            if let Some((_, id)) = key.split_once(':') {
                labels.entry(id.to_string()).or_insert_with(|| name.to_string());
            }
        }
    }
    for (key, fields) in [
        ("codexManagedAccounts", &["workspaceLabel", "email"][..]),
        (
            "claudeManagedAccounts",
            &["organizationName", "workspaceLabel", "email"][..],
        ),
    ] {
        let Some(list) = doc.get(key).and_then(Value::as_array) else {
            continue;
        };
        for item in list {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            if labels.contains_key(id) {
                continue;
            }
            for field in fields {
                let Some(raw) = item
                    .get(field)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                else {
                    continue;
                };
                let label = if *field == "email" {
                    raw.split('@').next().unwrap_or(raw).trim().to_string()
                } else {
                    raw.to_string()
                };
                if !label.is_empty() {
                    labels.insert(id.to_string(), label);
                    break;
                }
            }
        }
    }
    labels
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
    dir.join("antigravity-cli").is_dir() || dir.join(".gemini").join("antigravity-cli").is_dir()
}

fn looks_like_claude_dir(dir: &Path) -> bool {
    dir.join("projects").is_dir()
        || dir.join("settings.json").is_file()
        || dir.join(".claude.json").is_file()
        || dir.join(".credentials.json").is_file()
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

    fn write_orca_profile_state(user_data: &Path, settings_json: &str) {
        let dir = user_data.join("profiles/local-default");
        fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open(dir.join("profile-state.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE profile_state_documents (domain TEXT PRIMARY KEY, payload TEXT);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO profile_state_documents (domain, payload) VALUES ('settings', ?1)",
            [settings_json],
        )
        .unwrap();
    }

    #[test]
    fn discovers_orca_managed_codex_and_claude_accounts_with_fallback_labels() {
        let tmp = tempfile::tempdir().unwrap();
        let user_data = tmp.path().join("orca");
        fs::create_dir_all(user_data.join("codex-accounts/df4149c9-aaaa/home")).unwrap();
        fs::write(
            user_data.join("codex-accounts/df4149c9-aaaa/home/config.toml"),
            b"",
        )
        .unwrap();
        fs::create_dir_all(user_data.join("claude-profiles/11223344-bbbb/home")).unwrap();
        fs::write(
            user_data.join("claude-profiles/11223344-bbbb/home/.claude.json"),
            b"{}",
        )
        .unwrap();
        // Ignored: no `home` folder / not a CLI config dir / unrelated folders.
        fs::create_dir_all(user_data.join("codex-accounts/no-home/other")).unwrap();
        fs::create_dir_all(user_data.join("claude-profiles/not-a-profile/home")).unwrap();
        fs::create_dir_all(user_data.join("antigravity-accounts/vault")).unwrap();

        let found = discover_orca_accounts_in(&user_data);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].provider, PROVIDER_CODEX);
        assert_eq!(found[0].label, "Orca Codex df4149c9");
        assert_eq!(found[0].suggested_id, "codex:orca-df4149c9");
        assert!(found[0].config_dir.ends_with("codex-accounts/df4149c9-aaaa/home"));
        assert_eq!(found[1].provider, PROVIDER_CLAUDE);
        assert_eq!(found[1].label, "Orca Claude 11223344");
        assert_eq!(found[1].suggested_id, "claude:orca-11223344");
    }

    #[test]
    fn discovers_orca_labels_from_profile_state_and_falls_back_to_email_local_part() {
        let tmp = tempfile::tempdir().unwrap();
        let user_data = tmp.path().join("orca");
        let codex_home = user_data.join("codex-accounts/df4149c9-aaaa/home");
        let claude_home = user_data.join("claude-profiles/11223344-bbbb/home");
        fs::create_dir_all(&codex_home).unwrap();
        fs::write(codex_home.join("auth.json"), b"{}").unwrap();
        fs::create_dir_all(&claude_home).unwrap();
        fs::write(claude_home.join("settings.json"), b"{}").unwrap();
        let settings = r#"{
            "managedAccountDisplayNames": {"codex:df4149c9-aaaa": "Work Plus"},
            "codexManagedAccounts": [{"id": "df4149c9-aaaa", "email": "ignored@example.com", "workspaceLabel": "Personal (Plus)"}],
            "claudeManagedAccounts": [{"id": "11223344-bbbb", "email": "claude.user@example.com"}]
        }"#;
        write_orca_profile_state(&user_data, settings);

        let found = discover_orca_accounts_in(&user_data);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].label, "Work Plus");
        assert_eq!(found[1].label, "claude.user");
    }

    #[test]
    fn orca_user_data_dir_is_absent_safe_and_discovery_handles_missing_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("does-not-exist");
        assert!(discover_orca_accounts_in(&missing).is_empty());
    }

    #[test]
    fn create_managed_account_dir_creates_unique_sanitized_provider_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("accounts");
        let first = create_managed_account_dir_in(&root, "claude", "Work Team").unwrap();
        assert_eq!(first.label, "Work Team");
        assert_eq!(
            Path::new(&first.config_dir),
            root.join("claude").join("work-team")
        );
        assert!(Path::new(&first.config_dir).is_dir());

        let second = create_managed_account_dir_in(&root, "claude", "Work Team").unwrap();
        assert_eq!(
            Path::new(&second.config_dir),
            root.join("claude").join("work-team-2")
        );

        let chinese = create_managed_account_dir_in(&root, "codex", "工作号").unwrap();
        assert_eq!(chinese.label, "工作号");
        assert_eq!(
            Path::new(&chinese.config_dir),
            root.join("codex").join("account")
        );

        assert!(create_managed_account_dir_in(&root, "kimi", "Work").is_err());
        assert!(create_managed_account_dir_in(&root, "claude", "   ").is_err());
    }

    #[test]
    fn discovers_frostgauge_managed_account_folders_by_provider() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("accounts");
        fs::create_dir_all(root.join("claude/work/projects")).unwrap();
        fs::create_dir_all(root.join("codex/personal")).unwrap();
        fs::write(root.join("codex/personal/config.toml"), b"").unwrap();
        fs::create_dir_all(root.join("antigravity/agy/antigravity-cli")).unwrap();
        // Newer agy (>=1.6) keeps the unified token under $HOME/.gemini/antigravity-cli.
        fs::create_dir_all(root.join("antigravity/agy-new/.gemini/antigravity-cli")).unwrap();
        // Empty folder (created but never signed in) is ignored; unsupported provider ignored.
        fs::create_dir_all(root.join("claude/empty")).unwrap();
        fs::create_dir_all(root.join("kimi/ignored/projects")).unwrap();

        let found = discover_managed_accounts_in(&root);
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].provider, PROVIDER_CLAUDE);
        assert_eq!(found[0].suggested_id, "claude:work");
        assert_eq!(found[0].label, "Work");
        assert!(found[0].config_dir.ends_with("accounts/claude/work"));
        assert_eq!(found[1].provider, PROVIDER_CODEX);
        assert_eq!(found[1].suggested_id, "codex:personal");
        assert_eq!(found[2].provider, PROVIDER_ANTIGRAVITY);
        assert_eq!(found[2].suggested_id, "antigravity:agy");
        assert_eq!(found[3].provider, PROVIDER_ANTIGRAVITY);
        assert_eq!(found[3].suggested_id, "antigravity:agy-new");
    }
}
