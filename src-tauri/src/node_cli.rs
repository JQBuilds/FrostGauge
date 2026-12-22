//! Shared discovery and bounded subprocess capture for official Node-based CLIs.
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const PIPE_JOIN_TIMEOUT: Duration = Duration::from_secs(2);

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|meta| (meta.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        matches!(ext.as_deref(), Some("exe" | "cmd" | "bat" | "com"))
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

fn find_in_path(binary_name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        #[cfg(windows)]
        {
            for ext in ["cmd", "exe", "bat", "com"] {
                let with_ext = dir.join(format!("{binary_name}.{ext}"));
                if is_executable_file(&with_ext) {
                    return Some(with_ext);
                }
            }
        }
        let candidate = dir.join(binary_name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn parse_node_semver_key(dir_name: &str) -> (u64, u64, u64) {
    let mut parts = dir_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn sorted_version_bin_dirs(base_dir: &Path, sub_components: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(base_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<((u64, u64, u64), String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut bin_dir = entry.path();
        for comp in sub_components {
            bin_dir = bin_dir.join(comp);
        }
        if !bin_dir.is_dir() {
            continue;
        }
        dirs.push((parse_node_semver_key(&name), name, bin_dir));
    }
    // Prefer newest Node semver first (e.g. v22.14.0 before v9.0.0).
    dirs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    dirs.into_iter().map(|(_, _, p)| p).collect()
}

fn candidate_node_dirs() -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    #[cfg(not(windows))]
    {
        dirs_out.push(PathBuf::from("/opt/homebrew/bin"));
        dirs_out.push(PathBuf::from("/usr/local/bin"));
    }
    if let Some(home) = dirs::home_dir() {
        dirs_out.push(home.join(".local").join("bin"));
        dirs_out.push(home.join(".npm-global").join("bin"));
        dirs_out.push(home.join(".volta").join("bin"));
        dirs_out.push(home.join(".bun").join("bin"));
        #[cfg(windows)]
        if let Some(appdata) = env::var_os("APPDATA") {
            let appdata = PathBuf::from(appdata);
            dirs_out.push(appdata.join("npm"));
            dirs_out.extend(sorted_version_bin_dirs(
                &appdata.join("fnm").join("node-versions"),
                &["installation"],
            ));
            dirs_out.extend(sorted_version_bin_dirs(&appdata.join("nvm"), &[]));
        }
        // Scan nvm / fnm installed node bins (newest semver first)
        #[cfg(windows)]
        {
            dirs_out.extend(sorted_version_bin_dirs(
                &home.join(".fnm").join("node-versions"),
                &["installation"],
            ));
        }
        #[cfg(not(windows))]
        {
            dirs_out.extend(sorted_version_bin_dirs(
                &home.join(".nvm").join("versions").join("node"),
                &["bin"],
            ));
            dirs_out.extend(sorted_version_bin_dirs(
                &home.join(".fnm").join("node-versions"),
                &["installation", "bin"],
            ));
            dirs_out.extend(sorted_version_bin_dirs(
                &home
                    .join(".local")
                    .join("share")
                    .join("fnm")
                    .join("node-versions"),
                &["installation", "bin"],
            ));
        }
    }
    dirs_out
}

pub(crate) fn find_binary(name: &str, custom_path: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = expand_tilde(raw);
        if is_executable_file(&p) {
            return Ok(p);
        }
        return Err(format!(
            "Custom {name} path does not exist or is not executable: {}",
            p.display()
        ));
    }

    if let Some(found) = find_in_path(name) {
        return Ok(found);
    }

    for dir in candidate_node_dirs() {
        #[cfg(windows)]
        {
            for ext in ["cmd", "exe", "bat"] {
                let p = dir.join(format!("{name}.{ext}"));
                if is_executable_file(&p) {
                    return Ok(p);
                }
            }
        }
        let p = dir.join(name);
        if is_executable_file(&p) {
            return Ok(p);
        }
    }

    Err(format!("Official CLI (`{name}`) not found."))
}

fn augmented_path_for(binary: &Path) -> OsString {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut push_unique = |dir: PathBuf| {
        if !dir.as_os_str().is_empty() && !paths.contains(&dir) {
            paths.push(dir);
        }
    };
    if let Some(parent) = binary.parent() {
        push_unique(parent.to_path_buf());
    }
    if let Ok(canon) = fs::canonicalize(binary) {
        if let Some(parent) = canon.parent() {
            push_unique(parent.to_path_buf());
        }
    }
    if let Some(existing) = env::var_os("PATH") {
        for dir in env::split_paths(&existing) {
            push_unique(dir);
        }
    }
    for dir in candidate_node_dirs() {
        push_unique(dir);
    }
    env::join_paths(paths).unwrap_or_else(|_| env::var_os("PATH").unwrap_or_default())
}

fn is_socks_proxy_value(raw: &str) -> bool {
    raw.trim().to_ascii_lowercase().starts_with("socks")
}

/// Strip any effective SOCKS proxy environment variables before invoking Node.js (Node `undici`
/// crashes on `socks://` / `socks5://` / `socks5h://` values in `ALL_PROXY` / `HTTP_PROXY` / `HTTPS_PROXY`).
fn strip_socks_proxies_from_command(cmd: &mut Command) {
    const KEYS: [&str; 6] = [
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
    ];
    let mut keys_to_remove: Vec<&'static str> = Vec::new();
    for key in KEYS {
        let explicit = cmd
            .get_envs()
            .find(|(k, _)| {
                #[cfg(windows)]
                {
                    k.to_string_lossy().eq_ignore_ascii_case(key)
                }
                #[cfg(not(windows))]
                {
                    *k == key
                }
            })
            .map(|(_, v)| v.map(|os| os.to_string_lossy().into_owned()));
        let effective_is_socks = match explicit {
            Some(Some(val)) => is_socks_proxy_value(&val),
            Some(None) => false,
            None => env::var(key).ok().is_some_and(|v| is_socks_proxy_value(&v)),
        };
        if effective_is_socks {
            keys_to_remove.push(key);
        }
    }
    for key in keys_to_remove {
        cmd.env_remove(key);
    }
}

struct ChildGuard {
    child: Child,
    #[cfg_attr(not(any(unix, windows)), allow(dead_code))]
    pid: u32,
}

impl ChildGuard {
    fn new(child: Child) -> Self {
        let pid = child.id();
        Self { child, pid }
    }

    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.child.try_wait()
    }

    fn force_kill_process_group(&self) {
        #[cfg(windows)]
        if self.pid > 0 {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill")
                .args(["/PID", &self.pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        #[cfg(unix)]
        if self.pid > 1 {
            unsafe {
                libc::kill(-(self.pid as i32), libc::SIGKILL);
            }
        }
    }

    fn force_kill(&mut self) {
        #[cfg(windows)]
        self.force_kill_process_group();
        let _ = self.child.kill();
        #[cfg(unix)]
        self.force_kill_process_group();
        let _ = self.child.wait();
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.force_kill();
        }
    }
}

struct PipeCapture {
    buf: Arc<Mutex<Vec<u8>>>,
    eof_rx: mpsc::Receiver<()>,
}

impl PipeCapture {
    fn collect(self, timeout: Duration) -> (Vec<u8>, bool) {
        let eof_reached = self.eof_rx.recv_timeout(timeout).is_ok();
        let bytes = self.buf.lock().map(|g| g.clone()).unwrap_or_default();
        (bytes, eof_reached)
    }
}

fn spawn_pipe_reader<R: Read + Send + 'static>(mut pipe: R) -> PipeCapture {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let buf_clone = Arc::clone(&buf);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if let Ok(mut guard) = buf_clone.lock() {
                        if guard.len() < MAX_OUTPUT_BYTES {
                            let remaining = MAX_OUTPUT_BYTES - guard.len();
                            let take = n.min(remaining);
                            guard.extend_from_slice(&chunk[..take]);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(());
    });
    PipeCapture { buf, eof_rx: rx }
}

pub(crate) fn run(
    name: &str,
    binary: &Path,
    args: &[&str],
    timeout: Duration,
    proxy_plan: &crate::cli_proxy::CliProxyPlan,
    configure: impl FnOnce(&mut Command),
) -> Result<(i32, String, String), String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let is_batch = matches!(
            binary
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("cmd" | "bat")
        );
        let mut c = if is_batch {
            let comspec = env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
            let mut inner = Command::new(comspec);
            let raw_cmd =
                crate::pty_quota::format_windows_cmd_c_raw_arg(&binary.to_string_lossy(), args);
            inner.args(["/D", "/S", "/C"]).raw_arg(raw_cmd);
            inner
        } else {
            let mut inner = Command::new(binary);
            inner.args(args);
            inner
        };
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };

    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(binary);
        c.args(args);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        c
    };

    cmd.env("PATH", augmented_path_for(binary))
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    proxy_plan.apply_to_std_command(&mut cmd);
    strip_socks_proxies_from_command(&mut cmd);

    configure(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn official {name} CLI: {e}"))?;

    let stdout_cap = child.stdout.take().map(spawn_pipe_reader);
    let stderr_cap = child.stderr.take().map(spawn_pipe_reader);
    let mut guard = ChildGuard::new(child);

    let deadline = Instant::now() + timeout;
    let status = loop {
        match guard.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    guard.force_kill();
                    drop(stdout_cap);
                    drop(stderr_cap);
                    return Err(format!("Timed out waiting for official {name} CLI."));
                }
                thread::sleep(Duration::from_millis(30));
            }
            Err(e) => {
                guard.force_kill();
                drop(stdout_cap);
                drop(stderr_cap);
                return Err(format!("Failed waiting for {name} CLI: {e}"));
            }
        }
    };

    let (stdout_bytes, stdout_eof) = stdout_cap
        .map(|c| c.collect(PIPE_JOIN_TIMEOUT))
        .unwrap_or_else(|| (Vec::new(), true));
    let (stderr_bytes, stderr_eof) = stderr_cap
        .map(|c| c.collect(PIPE_JOIN_TIMEOUT))
        .unwrap_or_else(|| (Vec::new(), true));
    if !stdout_eof || !stderr_eof {
        guard.force_kill_process_group();
    }

    Ok((
        status.code().unwrap_or(-1),
        String::from_utf8_lossy(&stdout_bytes).into_owned(),
        String::from_utf8_lossy(&stderr_bytes).into_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sorts_node_versions_by_semver_descending_not_lexicographical() {
        let base = env::temp_dir().join(format!("vibebar-mmx-semver-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        for v in ["v9.11.2", "v18.20.1", "v22.2.0", "v22.14.0", "v20.10.0"] {
            fs::create_dir_all(base.join(v).join("bin")).unwrap();
        }
        let sorted = sorted_version_bin_dirs(&base, &["bin"]);
        let names: Vec<String> = sorted
            .iter()
            .map(|p| {
                p.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let _ = fs::remove_dir_all(&base);

        assert_eq!(
            names,
            vec!["v22.14.0", "v22.2.0", "v20.10.0", "v18.20.1", "v9.11.2"]
        );
    }

    #[test]
    fn strip_socks_proxies_removes_socks_while_preserving_http_proxy() {
        let mut cmd = Command::new("mmx");
        // Insert lowercase first, matching `CliProxyPlan::apply_to_std_command` ordering on Windows.
        cmd.env("all_proxy", "socks5h://127.0.0.1:7897");
        cmd.env("ALL_PROXY", "socks5h://127.0.0.1:7897");
        cmd.env("https_proxy", "http://127.0.0.1:7897");
        cmd.env("HTTPS_PROXY", "http://127.0.0.1:7897");
        strip_socks_proxies_from_command(&mut cmd);

        let lookup = |target: &str| {
            cmd.get_envs()
                .find(|(k, _)| {
                    #[cfg(windows)]
                    {
                        k.to_string_lossy().eq_ignore_ascii_case(target)
                    }
                    #[cfg(not(windows))]
                    {
                        *k == target
                    }
                })
                .map(|(_, v)| v)
        };
        assert_eq!(lookup("ALL_PROXY"), Some(None));
        assert_eq!(
            lookup("HTTPS_PROXY"),
            Some(Some(std::ffi::OsStr::new("http://127.0.0.1:7897")))
        );
    }
}
