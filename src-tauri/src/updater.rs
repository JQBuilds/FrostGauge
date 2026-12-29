//! GitHub Releases update checker & in-app installer for FrostGauge (霜仪).
//!
//! Network access is strictly limited to JQBuilds/FrostGauge GitHub Releases
//! (`api.github.com` metadata + `github.com` asset downloads) through the system `curl`
//! binary. No AI vendor APIs, no OAuth, no keychain access.
//!
//! macOS in-app install flow:
//! 1. `check_for_updates` fetches `releases/latest` and compares semver with the running app.
//! 2. `download_and_install` downloads the matching `FrostGauge-<version>-macos-<arch>.zip`
//!    asset plus its `.sha256` checksum file into a temp directory.
//! 3. The package SHA-256 is verified, extracted with `ditto`, then a detached helper
//!    script waits for the app to exit, swaps the bundle (with rollback), and relaunches it.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime};
use url::Url;

pub const GITHUB_RELEASES_LATEST_URL: &str = "https://github.com/JQBuilds/FrostGauge/releases";
pub const GITHUB_RELEASES_API_URL: &str =
    "https://api.github.com/repos/JQBuilds/FrostGauge/releases/latest";
const USER_AGENT: &str = "FrostGauge-Desktop-Updater";
const UPDATE_PROGRESS_EMIT_STEP: u64 = 131_072;

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatusSnapshot {
    pub current_version: String,
    /// "idle" | "checking" | "available" | "up_to_date" | "downloading" | "installing" | "error"
    pub status: String,
    pub available_version: Option<String>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub can_auto_install: bool,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
    pub detected_system_proxy: Option<String>,
    pub effective_proxy: Option<String>,
    pub skipped: bool,
    pub pubkey_configured: bool,
}

#[derive(Debug, Clone)]
struct ReleaseAsset {
    name: String,
    download_url: String,
    size: Option<u64>,
}

#[derive(Debug, Clone)]
struct LatestRelease {
    version: String,
    tag: String,
    notes: Option<String>,
    pub_date: Option<String>,
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Default)]
struct UpdaterInner {
    last_checked_at: Option<String>,
    latest: Option<LatestRelease>,
    transient_status: Option<String>,
    last_error: Option<String>,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    detected_system_proxy: Option<String>,
    effective_proxy: Option<String>,
}

#[derive(Clone, Default)]
pub struct UpdateManager {
    inner: Arc<Mutex<UpdaterInner>>,
}

fn normalize_version(raw: &str) -> Option<semver::Version> {
    semver::Version::parse(raw.trim().trim_start_matches(['v', 'V'])).ok()
}

fn current_arch_tag() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    }
}

/// Resolves the `.app` bundle containing the running executable, if any.
fn current_app_bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos_dir = exe.parent()?;
    let contents_dir = macos_dir.parent()?;
    let app_bundle = contents_dir.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    if app_bundle.extension().and_then(|e| e.to_str()) == Some("app") {
        Some(app_bundle.to_path_buf())
    } else {
        None
    }
}

fn can_auto_install_in_place() -> bool {
    cfg!(target_os = "macos") && current_app_bundle_path().is_some()
}

fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

fn curl_binaries() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &["curl.exe"]
    } else if cfg!(target_os = "macos") {
        &["/usr/bin/curl", "curl"]
    } else {
        &["curl", "/usr/bin/curl"]
    }
}

pub(crate) fn curl_error_message(out: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let last = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if last.is_empty() {
        format!("curl exited with status {}", out.status)
    } else {
        last.to_string()
    }
}

pub(crate) fn run_curl(args: &[String]) -> Result<std::process::Output, String> {
    let mut last_err = String::new();
    for bin in curl_binaries() {
        let mut cmd = Command::new(bin);
        configure_hidden_command(&mut cmd);
        cmd.args(args);
        match cmd.output() {
            Ok(out) => return Ok(out),
            Err(err) => last_err = format!("{bin}: {err}"),
        }
    }
    Err(format!("Unable to run curl ({last_err})"))
}

fn curl_fetch_text(url: &str, proxy_args: &[String], max_time_secs: u64) -> Result<String, String> {
    let mut args: Vec<String> = vec![
        "-fsSL".to_string(),
        "--connect-timeout".to_string(),
        "10".to_string(),
        "--max-time".to_string(),
        max_time_secs.to_string(),
        "-H".to_string(),
        "Accept: application/vnd.github+json".to_string(),
        "-H".to_string(),
        format!("User-Agent: {USER_AGENT}"),
    ];
    args.extend(proxy_args.iter().cloned());
    args.push(url.to_string());
    let out = run_curl(&args)?;
    if !out.status.success() {
        return Err(curl_error_message(&out));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) struct ProxyContext {
    pub args: Vec<String>,
    pub detected_system: Option<String>,
    pub effective: Option<String>,
}

pub(crate) fn resolve_proxy(proxy_mode: &str, custom_proxy: Option<&str>) -> ProxyContext {
    match proxy_mode {
        "direct" => ProxyContext {
            args: vec!["--noproxy".to_string(), "*".to_string()],
            detected_system: None,
            effective: None,
        },
        "custom" => {
            let normalized = custom_proxy
                .map(str::trim)
                .filter(|raw| !raw.is_empty())
                .and_then(|raw| normalize_proxy_url(raw).ok());
            match normalized {
                Some(url) => ProxyContext {
                    args: vec!["--proxy".to_string(), url.to_string()],
                    detected_system: None,
                    effective: Some(url.to_string()),
                },
                None => ProxyContext {
                    args: Vec::new(),
                    detected_system: None,
                    effective: None,
                },
            }
        }
        _ => {
            let detected = detect_os_system_proxy();
            match detected {
                Some(url) => ProxyContext {
                    args: vec!["--proxy".to_string(), url.clone()],
                    detected_system: Some(url.clone()),
                    effective: Some(url),
                },
                None => ProxyContext {
                    args: Vec::new(),
                    detected_system: None,
                    effective: None,
                },
            }
        }
    }
}

fn parse_latest_release(json: &str) -> Result<LatestRelease, String> {
    let rel: GithubRelease =
        serde_json::from_str(json).map_err(|e| format!("Invalid GitHub release response: {e}"))?;
    if rel.draft || rel.prerelease {
        return Err("Latest GitHub release is a draft or prerelease".to_string());
    }
    let version = normalize_version(&rel.tag_name)
        .ok_or_else(|| format!("Unrecognized release tag: {}", rel.tag_name))?;
    Ok(LatestRelease {
        version: version.to_string(),
        tag: rel.tag_name,
        notes: rel.body,
        pub_date: rel.published_at,
        assets: rel
            .assets
            .into_iter()
            .map(|a| ReleaseAsset {
                name: a.name,
                download_url: a.browser_download_url,
                size: a.size,
            })
            .collect(),
    })
}

fn select_macos_zip_asset(assets: &[ReleaseAsset]) -> Option<&ReleaseAsset> {
    let arch_suffix = format!("macos-{}", current_arch_tag());
    assets
        .iter()
        .find(|a| a.name.ends_with(".zip") && a.name.contains(&arch_suffix))
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.ends_with(".zip") && a.name.contains("macos"))
        })
}

fn select_sha256_asset<'a>(assets: &'a [ReleaseAsset], zip_name: &str) -> Option<&'a ReleaseAsset> {
    let expected = format!("{}.sha256", zip_name.trim_end_matches(".zip"));
    assets
        .iter()
        .find(|a| a.name == expected)
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.ends_with(".sha256") && a.name.contains("macos"))
        })
}

fn parse_sha256_for_file(text: &str, file_name: &str) -> Option<String> {
    let mut fallback = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let name = parts.next().map(|n| n.trim_start_matches('*'));
        let lowered = hash.to_ascii_lowercase();
        if let Some(n) = name {
            if n == file_name {
                return Some(lowered);
            }
        }
        if fallback.is_none() {
            fallback = Some(lowered);
        }
    }
    fallback
}

fn file_sha256_hex(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn ensure_writable_target(target_app: &Path) -> Result<(), String> {
    let parent = target_app
        .parent()
        .ok_or_else(|| "Invalid app bundle path".to_string())?;
    let probe = parent.join(format!(".frostgauge-update-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(err) => Err(format!(
            "Cannot write to {} ({err}). Please move FrostGauge.app to a writable folder or update manually from {GITHUB_RELEASES_LATEST_URL}.",
            parent.display()
        )),
    }
}

impl UpdateManager {
    fn snapshot_inner(
        &self,
        current_version: &str,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        let inner = self.inner.lock().unwrap();
        let current = normalize_version(current_version);
        let mut available_version = None;
        let mut notes = None;
        let mut pub_date = None;
        if let Some(latest) = inner.latest.as_ref() {
            let is_newer = match (&current, normalize_version(&latest.version)) {
                (Some(cur), Some(lat)) => lat > *cur,
                _ => false,
            };
            if is_newer {
                available_version = Some(latest.version.clone());
                notes = latest.notes.clone();
                pub_date = latest.pub_date.clone();
            }
        }
        let status = if let Some(transient) = inner.transient_status.clone() {
            transient
        } else if inner.last_error.is_some() {
            "error".to_string()
        } else if available_version.is_some() {
            "available".to_string()
        } else if inner.latest.is_some() {
            "up_to_date".to_string()
        } else {
            "idle".to_string()
        };
        let skipped = match (&available_version, skipped_version) {
            (Some(v), Some(s)) => v == s,
            _ => false,
        };
        UpdateStatusSnapshot {
            current_version: current_version.to_string(),
            status,
            available_version,
            notes,
            pub_date,
            can_auto_install: can_auto_install_in_place(),
            downloaded_bytes: inner.downloaded_bytes,
            total_bytes: inner.total_bytes,
            last_checked_at: inner.last_checked_at.clone(),
            last_error: inner.last_error.clone(),
            detected_system_proxy: inner.detected_system_proxy.clone(),
            effective_proxy: inner.effective_proxy.clone(),
            skipped,
            pubkey_configured: false,
        }
    }

    pub fn snapshot<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        self.snapshot_inner(&app.package_info().version.to_string(), skipped_version)
    }

    pub async fn snapshot_async<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        self.snapshot(app, skipped_version)
    }

    fn perform_check(
        &self,
        current_version: &str,
        proxy_mode: &str,
        custom_proxy: Option<&str>,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        let proxy = resolve_proxy(proxy_mode, custom_proxy);
        let fetched = curl_fetch_text(GITHUB_RELEASES_API_URL, &proxy.args, 20)
            .and_then(|text| parse_latest_release(&text));
        {
            let mut inner = self.inner.lock().unwrap();
            inner.last_checked_at = Some(Utc::now().to_rfc3339());
            inner.detected_system_proxy = proxy.detected_system.clone();
            inner.effective_proxy = proxy.effective.clone();
            inner.transient_status = None;
            inner.downloaded_bytes = 0;
            inner.total_bytes = None;
            match fetched {
                Ok(release) => {
                    inner.latest = Some(release);
                    inner.last_error = None;
                }
                Err(err) => {
                    inner.last_error = Some(err);
                }
            }
        }
        self.snapshot_inner(current_version, skipped_version)
    }

    pub async fn check_for_updates<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        proxy_mode: &str,
        custom_proxy: Option<&str>,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        let current_version = app.package_info().version.to_string();
        let skipped = skipped_version.map(str::to_string);
        {
            let mut inner = self.inner.lock().unwrap();
            inner.transient_status = Some("checking".to_string());
            inner.last_error = None;
        }
        let checking_snap = self.snapshot_inner(&current_version, skipped.as_deref());
        let _ = app.emit_to("main", "update-status-changed", &checking_snap);

        let manager = self.clone();
        let proxy_mode_owned = proxy_mode.to_string();
        let custom_proxy_owned = custom_proxy.map(str::to_string);
        let current_owned = current_version.clone();
        let skipped_owned = skipped.clone();
        let snap = match tauri::async_runtime::spawn_blocking(move || {
            manager.perform_check(
                &current_owned,
                &proxy_mode_owned,
                custom_proxy_owned.as_deref(),
                skipped_owned.as_deref(),
            )
        })
        .await
        {
            Ok(snap) => snap,
            Err(err) => {
                let mut inner = self.inner.lock().unwrap();
                inner.transient_status = None;
                inner.last_error = Some(format!("Update check task failed: {err}"));
                drop(inner);
                self.snapshot_inner(&current_version, skipped.as_deref())
            }
        };
        let _ = app.emit_to("main", "update-status-changed", &snap);
        snap
    }

    fn download_with_progress(
        &self,
        url: &str,
        dest: &Path,
        proxy_args: &[String],
        current_version: &str,
        skipped_version: Option<&str>,
        app: &AppHandle<impl Runtime>,
    ) -> Result<(), String> {
        let mut last_err = String::new();
        for bin in curl_binaries() {
            let mut cmd = Command::new(bin);
            configure_hidden_command(&mut cmd);
            let mut args: Vec<String> = vec![
                "-fSL".to_string(),
                "--connect-timeout".to_string(),
                "10".to_string(),
                "--max-time".to_string(),
                "900".to_string(),
                "-H".to_string(),
                format!("User-Agent: {USER_AGENT}"),
            ];
            args.extend(proxy_args.iter().cloned());
            args.push(url.to_string());
            let mut child = match cmd
                .args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(child) => child,
                Err(err) => {
                    last_err = format!("{bin}: {err}");
                    continue;
                }
            };
            let Some(mut stdout) = child.stdout.take() else {
                return Err("Failed to capture curl output".to_string());
            };
            let mut file = File::create(dest)
                .map_err(|e| format!("Failed to create {}: {e}", dest.display()))?;
            let mut buf = [0u8; 65_536];
            let mut downloaded: u64 = 0;
            let mut last_emitted: u64 = 0;
            loop {
                let n = stdout
                    .read(&mut buf)
                    .map_err(|e| format!("Failed to read update package: {e}"))?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n])
                    .map_err(|e| format!("Failed to write update package: {e}"))?;
                downloaded += n as u64;
                let total = { self.inner.lock().unwrap().total_bytes };
                let is_final_chunk = total.map(|t| downloaded >= t).unwrap_or(false);
                if downloaded - last_emitted >= UPDATE_PROGRESS_EMIT_STEP || is_final_chunk {
                    last_emitted = downloaded;
                    {
                        let mut inner = self.inner.lock().unwrap();
                        inner.downloaded_bytes = downloaded;
                    }
                    let snap = self.snapshot_inner(current_version, skipped_version);
                    let _ = app.emit_to("main", "update-status-changed", &snap);
                }
            }
            let _ = file.flush();
            drop(file);
            let output = child
                .wait_with_output()
                .map_err(|e| format!("Failed to finish download: {e}"))?;
            if output.status.success() {
                return Ok(());
            }
            let _ = fs::remove_file(dest);
            return Err(curl_error_message(&output));
        }
        Err(format!("Unable to run curl ({last_err})"))
    }

    #[allow(clippy::too_many_arguments)]
    fn perform_download_and_stage<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        current_version: &str,
        latest: &LatestRelease,
        zip_asset: &ReleaseAsset,
        sha_asset: &ReleaseAsset,
        target_app: &Path,
        proxy_mode: &str,
        custom_proxy: Option<&str>,
        skipped_version: Option<&str>,
    ) -> Result<(), String> {
        let proxy = resolve_proxy(proxy_mode, custom_proxy);
        let update_dir = std::env::temp_dir().join(format!("frostgauge-update-{}", latest.version));
        let _ = fs::remove_dir_all(&update_dir);
        fs::create_dir_all(&update_dir)
            .map_err(|e| format!("Failed to create update directory: {e}"))?;
        let zip_path = update_dir.join(&zip_asset.name);

        self.download_with_progress(
            &zip_asset.download_url,
            &zip_path,
            &proxy.args,
            current_version,
            skipped_version,
            app,
        )?;

        let sha_text = curl_fetch_text(&sha_asset.download_url, &proxy.args, 30)
            .map_err(|e| format!("Failed to download checksum file: {e}"))?;
        let expected = parse_sha256_for_file(&sha_text, &zip_asset.name).ok_or_else(|| {
            "Checksum file did not contain a SHA-256 entry for the update package".to_string()
        })?;
        let actual = file_sha256_hex(&zip_path)?;
        if actual != expected {
            let _ = fs::remove_dir_all(&update_dir);
            return Err(format!(
                "Checksum mismatch for {} (expected {expected}, got {actual})",
                zip_asset.name
            ));
        }

        let extract_dir = update_dir.join("extract");
        fs::create_dir_all(&extract_dir)
            .map_err(|e| format!("Failed to create extract directory: {e}"))?;
        let status = Command::new("/usr/bin/ditto")
            .arg("-x")
            .arg("-k")
            .arg(&zip_path)
            .arg(&extract_dir)
            .status()
            .map_err(|e| format!("Failed to extract update package: {e}"))?;
        if !status.success() {
            let _ = fs::remove_dir_all(&update_dir);
            return Err("Failed to extract update package (ditto)".to_string());
        }
        let new_app = extract_dir.join("FrostGauge.app");
        if !new_app.join("Contents/MacOS/frostgauge").exists() {
            let _ = fs::remove_dir_all(&update_dir);
            return Err("Update package did not contain FrostGauge.app".to_string());
        }

        let script_path = update_dir.join("apply-update.sh");
        let script = r#"#!/bin/bash
OLD_PID="$1"
TARGET_APP="$2"
NEW_APP="$3"
UPDATE_DIR="$4"
i=0
while [ "$i" -lt 80 ]; do
  if ! kill -0 "$OLD_PID" 2>/dev/null; then break; fi
  /bin/sleep 0.2
  i=$((i + 1))
done
/bin/sleep 0.4
if /bin/mv "$TARGET_APP" "${TARGET_APP}.old"; then
  if /usr/bin/ditto "$NEW_APP" "$TARGET_APP"; then
    /bin/rm -rf "${TARGET_APP}.old"
    /usr/bin/xattr -dr com.apple.quarantine "$TARGET_APP" >/dev/null 2>&1 || true
    /bin/rm -rf "$UPDATE_DIR"
    /usr/bin/open "$TARGET_APP"
  else
    /bin/rm -rf "$TARGET_APP"
    /bin/mv "${TARGET_APP}.old" "$TARGET_APP"
    /bin/rm -rf "$UPDATE_DIR"
    /usr/bin/open "$TARGET_APP"
  fi
fi
"#;
        fs::write(&script_path, script)
            .map_err(|e| format!("Failed to write update helper script: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&script_path)
                .map_err(|e| format!("Failed to stat update helper script: {e}"))?
                .permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&script_path, perms)
                .map_err(|e| format!("Failed to chmod update helper script: {e}"))?;
        }
        let pid = std::process::id().to_string();
        Command::new("/bin/bash")
            .arg(&script_path)
            .arg(&pid)
            .arg(target_app)
            .arg(&new_app)
            .arg(&update_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to launch update helper: {e}"))?;
        Ok(())
    }

    pub async fn download_and_install<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        proxy_mode: &str,
        custom_proxy: Option<&str>,
        skipped_version: Option<&str>,
    ) -> Result<UpdateStatusSnapshot, String> {
        if !cfg!(target_os = "macos") {
            return Err(format!(
                "In-app update is only available on macOS. Please download manually from {GITHUB_RELEASES_LATEST_URL}."
            ));
        }
        let current_version = app.package_info().version.to_string();
        let current_parsed = normalize_version(&current_version);

        let needs_check = {
            let inner = self.inner.lock().unwrap();
            match inner.latest.as_ref() {
                Some(latest) => match (current_parsed.as_ref(), normalize_version(&latest.version)) {
                    (Some(cur), Some(lat)) => lat <= *cur,
                    _ => true,
                },
                None => true,
            }
        };
        if needs_check {
            let snap =
                self.check_for_updates(app, proxy_mode, custom_proxy, skipped_version)
                    .await;
            if let Some(err) = snap.last_error {
                return Err(err);
            }
            if snap.available_version.is_none() {
                return Err(format!("FrostGauge is already up to date (v{current_version})."));
            }
        }

        let latest = {
            let inner = self.inner.lock().unwrap();
            inner
                .latest
                .clone()
                .ok_or_else(|| "No release information available".to_string())?
        };
        let target_app = current_app_bundle_path().ok_or_else(|| {
            format!(
                "In-app update is only available when running from FrostGauge.app. Please download manually from {GITHUB_RELEASES_LATEST_URL}."
            )
        })?;
        ensure_writable_target(&target_app)?;
        let zip_asset = select_macos_zip_asset(&latest.assets)
            .cloned()
            .ok_or_else(|| format!("No macOS update package found in release {}", latest.tag))?;
        let sha_asset = select_sha256_asset(&latest.assets, &zip_asset.name)
            .cloned()
            .ok_or_else(|| format!("No checksum file found for {} in release {}", zip_asset.name, latest.tag))?;

        {
            let mut inner = self.inner.lock().unwrap();
            inner.transient_status = Some("downloading".to_string());
            inner.last_error = None;
            inner.downloaded_bytes = 0;
            inner.total_bytes = zip_asset.size;
        }
        let downloading_snap = self.snapshot_inner(&current_version, skipped_version);
        let _ = app.emit_to("main", "update-status-changed", &downloading_snap);

        let manager = self.clone();
        let app_for_task = app.clone();
        let current_owned = current_version.clone();
        let latest_owned = latest.clone();
        let zip_owned = zip_asset.clone();
        let sha_owned = sha_asset.clone();
        let target_owned = target_app.clone();
        let proxy_mode_owned = proxy_mode.to_string();
        let custom_proxy_owned = custom_proxy.map(str::to_string);
        let skipped_owned = skipped_version.map(str::to_string);

        let stage_result = tauri::async_runtime::spawn_blocking(move || {
            manager.perform_download_and_stage(
                &app_for_task,
                &current_owned,
                &latest_owned,
                &zip_owned,
                &sha_owned,
                &target_owned,
                &proxy_mode_owned,
                custom_proxy_owned.as_deref(),
                skipped_owned.as_deref(),
            )
        })
        .await
        .map_err(|e| format!("Update task failed: {e}"))?;

        match stage_result {
            Ok(()) => {
                {
                    let mut inner = self.inner.lock().unwrap();
                    inner.transient_status = Some("installing".to_string());
                    inner.downloaded_bytes = inner.total_bytes.unwrap_or(inner.downloaded_bytes);
                }
                let snap = self.snapshot_inner(&current_version, skipped_version);
                let _ = app.emit_to("main", "update-status-changed", &snap);
                // Let the UI paint the installing state before the helper swaps the bundle.
                let app_exit = app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                    app_exit.exit(0);
                });
                Ok(snap)
            }
            Err(err) => {
                {
                    let mut inner = self.inner.lock().unwrap();
                    inner.transient_status = None;
                    inner.last_error = Some(err.clone());
                }
                let snap = self.snapshot_inner(&current_version, skipped_version);
                let _ = app.emit_to("main", "update-status-changed", &snap);
                Err(err)
            }
        }
    }
}

pub fn normalize_proxy_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Proxy URL is empty".to_string());
    }
    let candidate = if let Some(rest) = trimmed
        .strip_prefix("socks://")
        .or_else(|| trimmed.strip_prefix("SOCKS://"))
    {
        format!("socks5h://{rest}")
    } else if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let parsed = Url::parse(&candidate).map_err(|e| format!("Invalid proxy URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" | "socks5" | "socks5h" => {
            if parsed.host_str().is_none() || parsed.path().starts_with("//") {
                return Err("Invalid proxy URL host".to_string());
            }
            Ok(parsed)
        }
        other => Err(format!("Unsupported proxy scheme: {other}")),
    }
}

#[allow(dead_code)]
fn format_host_port(host: &str, port: &str) -> String {
    let host = host.trim();
    let port = port.trim();
    if host.contains(':') && !host.starts_with('[') && !host.ends_with(']') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[allow(dead_code)]
fn normalize_no_proxy_entries<'a>(raw_entries: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for raw in raw_entries {
        for part in raw.split([',', ';']) {
            for token in part.split_whitespace() {
                let trimmed = token.trim();
                if trimmed.is_empty()
                    || trimmed == "*"
                    || trimmed.eq_ignore_ascii_case("<local>")
                {
                    continue;
                }
                if !cleaned
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(trimmed))
                {
                    cleaned.push(trimmed.to_string());
                }
            }
        }
    }
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.join(","))
    }
}

#[allow(dead_code)]
pub fn parse_macos_scutil_proxy(output: &str) -> Option<String> {
    let mut https_enabled = false;
    let mut https_host = String::new();
    let mut https_port = String::new();
    let mut http_enabled = false;
    let mut http_host = String::new();
    let mut http_port = String::new();
    let mut socks_enabled = false;
    let mut socks_host = String::new();
    let mut socks_port = String::new();

    for line in output.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "HTTPSEnable" => https_enabled = val == "1",
            "HTTPSProxy" => https_host = val.to_string(),
            "HTTPSPort" => https_port = val.to_string(),
            "HTTPEnable" => http_enabled = val == "1",
            "HTTPProxy" => http_host = val.to_string(),
            "HTTPPort" => http_port = val.to_string(),
            "SOCKSEnable" => socks_enabled = val == "1",
            "SOCKSProxy" => socks_host = val.to_string(),
            "SOCKSPort" => socks_port = val.to_string(),
            _ => {}
        }
    }

    if https_enabled && !https_host.is_empty() && !https_port.is_empty() {
        let candidate = format!("http://{}", format_host_port(&https_host, &https_port));
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    if http_enabled && !http_host.is_empty() && !http_port.is_empty() {
        let candidate = format!("http://{}", format_host_port(&http_host, &http_port));
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    if socks_enabled && !socks_host.is_empty() && !socks_port.is_empty() {
        let candidate = format!("socks5h://{}", format_host_port(&socks_host, &socks_port));
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    None
}

#[allow(dead_code)]
pub fn parse_macos_scutil_no_proxy(output: &str) -> Option<String> {
    let mut in_exceptions = false;
    let mut items: Vec<&str> = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if !in_exceptions {
            if let Some((k, v)) = trimmed.split_once(':') {
                if k.trim() == "ExceptionsList" && v.contains('{') {
                    in_exceptions = true;
                }
            }
            continue;
        }

        if trimmed.starts_with('}') {
            in_exceptions = false;
            continue;
        }

        if let Some((idx, val)) = trimmed.split_once(':') {
            let idx = idx.trim();
            if !idx.is_empty() && idx.chars().all(|c| c.is_ascii_digit()) {
                items.push(val.trim());
            }
        }
    }

    normalize_no_proxy_entries(items)
}

#[allow(dead_code)]
pub fn parse_windows_proxy_override(raw: &str) -> Option<String> {
    normalize_no_proxy_entries(std::iter::once(raw))
}

#[allow(dead_code)]
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return normalize_proxy_url(trimmed).ok().map(|u| u.to_string());
    }

    let mut https_val = None;
    let mut http_val = None;
    let mut socks_val = None;
    for part in trimmed.split(';') {
        let Some((scheme, addr)) = part.split_once('=') else {
            continue;
        };
        let addr = addr.trim();
        if addr.is_empty() {
            continue;
        }
        let formatted = |default_prefix: &str| {
            if addr.contains("://") {
                addr.to_string()
            } else {
                format!("{default_prefix}://{addr}")
            }
        };
        match scheme.trim().to_ascii_lowercase().as_str() {
            "https" => https_val = Some(formatted("http")),
            "http" => http_val = Some(formatted("http")),
            "socks" | "socks5" => socks_val = Some(formatted("socks5h")),
            _ => {}
        }
    }

    for candidate in [https_val, http_val, socks_val].into_iter().flatten() {
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    None
}

#[cfg(target_os = "macos")]
pub fn detect_os_system_proxy() -> Option<String> {
    if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(proxy) = parse_macos_scutil_proxy(&text) {
                return Some(proxy);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub fn detect_os_system_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    if let Ok(out) = out {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut enabled = false;
            let mut server = String::new();
            for line in text.lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 3 {
                    match cols[0] {
                        "ProxyEnable" => {
                            enabled = cols[2].eq_ignore_ascii_case("0x1") || cols[2] == "1";
                        }
                        "ProxyServer" => {
                            server = cols[2..].join(" ");
                        }
                        _ => {}
                    }
                }
            }
            if enabled {
                if let Some(proxy) = parse_windows_proxy_server(&server) {
                    return Some(proxy);
                }
            }
        }
    }
    None
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn detect_os_system_proxy() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
pub fn detect_os_system_no_proxy() -> Option<String> {
    if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            return parse_macos_scutil_no_proxy(&text);
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub fn detect_os_system_no_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    if let Ok(out) = out {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut enabled = false;
            let mut override_raw = String::new();
            for line in text.lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 3 {
                    match cols[0] {
                        "ProxyEnable" => {
                            enabled = cols[2].eq_ignore_ascii_case("0x1") || cols[2] == "1";
                        }
                        "ProxyOverride" => {
                            override_raw = cols[2..].join(" ");
                        }
                        _ => {}
                    }
                }
            }
            if enabled {
                return parse_windows_proxy_override(&override_raw);
            }
        }
    }
    None
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn detect_os_system_no_proxy() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_release_json(tag: &str) -> String {
        format!(
            r##"{{
                "tag_name": "{tag}",
                "body": "Highlights\n- Update",
                "published_at": "2026-12-25T18:00:00Z",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {{
                        "name": "FrostGauge-0.1.2-macos-arm64.zip",
                        "browser_download_url": "https://github.com/JQBuilds/FrostGauge/releases/download/v0.1.2/FrostGauge-0.1.2-macos-arm64.zip",
                        "size": 4975584
                    }},
                    {{
                        "name": "FrostGauge-0.1.2-macos-arm64.sha256",
                        "browser_download_url": "https://github.com/JQBuilds/FrostGauge/releases/download/v0.1.2/FrostGauge-0.1.2-macos-arm64.sha256",
                        "size": 198
                    }}
                ]
            }}"##
        )
    }

    #[test]
    fn releases_url_points_only_to_frostgauge_repo() {
        assert_eq!(
            GITHUB_RELEASES_LATEST_URL,
            "https://github.com/JQBuilds/FrostGauge/releases"
        );
        assert!(!GITHUB_RELEASES_LATEST_URL.contains("NanmiCoder"));
        assert!(!GITHUB_RELEASES_LATEST_URL.contains("VibeBar"));
        assert!(GITHUB_RELEASES_API_URL.starts_with("https://api.github.com/repos/JQBuilds/FrostGauge/"));
        assert!(!GITHUB_RELEASES_API_URL.contains("NanmiCoder"));
    }

    #[test]
    fn normalizes_proxy_urls() {
        assert_eq!(
            normalize_proxy_url("127.0.0.1:7897").unwrap().as_str(),
            "http://127.0.0.1:7897/"
        );
        assert_eq!(
            normalize_proxy_url("socks://127.0.0.1:1080").unwrap().as_str(),
            "socks5h://127.0.0.1:1080"
        );
    }

    #[test]
    fn normalize_version_accepts_v_prefix_and_rejects_garbage() {
        assert_eq!(normalize_version("v0.1.2").unwrap().to_string(), "0.1.2");
        assert_eq!(normalize_version(" 0.1.2 ").unwrap().to_string(), "0.1.2");
        assert!(normalize_version("release-latest").is_none());
        assert!(normalize_version("").is_none());
    }

    #[test]
    fn parse_latest_release_extracts_assets_notes_and_date() {
        let release = parse_latest_release(&sample_release_json("v0.1.2")).unwrap();
        assert_eq!(release.version, "0.1.2");
        assert_eq!(release.tag, "v0.1.2");
        assert!(release.notes.unwrap().contains("Highlights"));
        assert_eq!(release.pub_date.as_deref(), Some("2026-12-25T18:00:00Z"));
        assert_eq!(release.assets.len(), 2);
        let zip = select_macos_zip_asset(&release.assets).unwrap();
        assert_eq!(zip.name, "FrostGauge-0.1.2-macos-arm64.zip");
        assert_eq!(zip.size, Some(4_975_584));
        let sha = select_sha256_asset(&release.assets, &zip.name).unwrap();
        assert_eq!(sha.name, "FrostGauge-0.1.2-macos-arm64.sha256");
    }

    #[test]
    fn parse_latest_release_rejects_invalid_or_prerelease_payloads() {
        assert!(parse_latest_release("not json").is_err());
        assert!(parse_latest_release(r#"{"tag_name":"not-a-version","assets":[]}"#).is_err());
        let prerelease = sample_release_json("v0.1.2").replace(
            "\"prerelease\": false",
            "\"prerelease\": true",
        );
        assert!(parse_latest_release(&prerelease).is_err());
    }

    #[test]
    fn parse_sha256_prefers_matching_file_name() {
        let text = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  FrostGauge-0.1.2-macos-arm64.dmg
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  FrostGauge-0.1.2-macos-arm64.zip
";
        assert_eq!(
            parse_sha256_for_file(text, "FrostGauge-0.1.2-macos-arm64.zip").as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        assert_eq!(
            parse_sha256_for_file(text, "unknown.zip").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert!(parse_sha256_for_file("not a checksum file", "x.zip").is_none());
    }

    #[test]
    fn snapshot_reports_available_up_to_date_and_skipped_states() {
        let manager = UpdateManager::default();
        {
            let mut inner = manager.inner.lock().unwrap();
            inner.latest = Some(LatestRelease {
                version: "0.1.2".to_string(),
                tag: "v0.1.2".to_string(),
                notes: Some("notes".to_string()),
                pub_date: Some("2026-12-25T18:00:00Z".to_string()),
                assets: Vec::new(),
            });
        }
        let available = manager.snapshot_inner("0.1.1", None);
        assert_eq!(available.status, "available");
        assert_eq!(available.available_version.as_deref(), Some("0.1.2"));
        assert_eq!(available.notes.as_deref(), Some("notes"));
        assert!(!available.skipped);

        let skipped = manager.snapshot_inner("0.1.1", Some("0.1.2"));
        assert!(skipped.skipped);
        assert_eq!(skipped.status, "available");

        let up_to_date = manager.snapshot_inner("0.1.2", None);
        assert_eq!(up_to_date.status, "up_to_date");
        assert!(up_to_date.available_version.is_none());

        let newer_local = manager.snapshot_inner("0.2.0", None);
        assert_eq!(newer_local.status, "up_to_date");
        assert!(newer_local.available_version.is_none());

        let idle = UpdateManager::default().snapshot_inner("0.1.2", None);
        assert_eq!(idle.status, "idle");
    }

    #[test]
    fn snapshot_keeps_transient_and_error_statuses() {
        let manager = UpdateManager::default();
        {
            let mut inner = manager.inner.lock().unwrap();
            inner.transient_status = Some("downloading".to_string());
            inner.downloaded_bytes = 512;
            inner.total_bytes = Some(2048);
        }
        let downloading = manager.snapshot_inner("0.1.2", None);
        assert_eq!(downloading.status, "downloading");
        assert_eq!(downloading.downloaded_bytes, 512);
        assert_eq!(downloading.total_bytes, Some(2048));

        {
            let mut inner = manager.inner.lock().unwrap();
            inner.transient_status = None;
            inner.last_error = Some("boom".to_string());
        }
        let errored = manager.snapshot_inner("0.1.2", None);
        assert_eq!(errored.status, "error");
        assert_eq!(errored.last_error.as_deref(), Some("boom"));
    }

    #[test]
    fn current_app_bundle_path_is_none_in_test_binary() {
        assert!(current_app_bundle_path().is_none());
        assert!(!can_auto_install_in_place());
    }
}
