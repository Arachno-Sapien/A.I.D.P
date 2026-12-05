//! LM Studio and Jan on this computer: whether they are installed, and starting
//! them from the Models screen (decision 0035). Program paths and arguments are
//! fixed; nothing from the UI reaches a command line.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;

#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum LocalApp {
    LmStudio,
    Jan,
}

impl LocalApp {
    pub const ALL: [LocalApp; 2] = [LocalApp::LmStudio, LocalApp::Jan];

    pub fn label(self) -> &'static str {
        match self {
            LocalApp::LmStudio => "LM Studio",
            LocalApp::Jan => "Jan",
        }
    }

    /// Its presets in `connections::LOCAL_SERVERS`. `lms` starts the server of
    /// LM Studio or Bionic, whichever is installed.
    pub fn presets(self) -> &'static [&'static str] {
        match self {
            LocalApp::LmStudio => &["lmstudio", "bionic"],
            LocalApp::Jan => &["jan"],
        }
    }
}

const LMS_TIMEOUT: Duration = Duration::from_secs(60);

#[cfg(target_os = "windows")]
const LMS: &str = "lms.exe";
#[cfg(not(target_os = "windows"))]
const LMS: &str = "lms";

/// The program that starts `app`, if it is installed.
pub fn find(app: LocalApp) -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let local_appdata = std::env::var_os("LOCALAPPDATA");
    find_in(app, home.as_deref().map(Path::new), local_appdata.as_deref().map(Path::new))
}

fn find_in(app: LocalApp, home: Option<&Path>, local_appdata: Option<&Path>) -> Option<PathBuf> {
    let program = match app {
        LocalApp::LmStudio => home?.join(".lmstudio").join("bin").join(LMS),
        LocalApp::Jan => jan_path(local_appdata)?,
    };
    // exists, not is_file: on macOS Jan is the Jan.app folder.
    program.exists().then_some(program)
}

/// Where Jan's installer puts it: productName "Jan", mainBinaryName "Jan-Desktop".
#[cfg(target_os = "windows")]
fn jan_path(local_appdata: Option<&Path>) -> Option<PathBuf> {
    Some(local_appdata?.join("Programs").join("Jan").join("Jan-Desktop.exe"))
}
#[cfg(target_os = "macos")]
fn jan_path(_: Option<&Path>) -> Option<PathBuf> {
    Some(PathBuf::from("/Applications/Jan.app"))
}
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn jan_path(_: Option<&Path>) -> Option<PathBuf> {
    Some(PathBuf::from("/usr/bin/Jan-Desktop"))
}

/// Starts `app` with the program `find` returned. LM Studio: runs
/// `lms server start` and reports its error. Jan: opens the app, because only
/// Jan itself can start its server.
pub async fn start(app: LocalApp, program: &Path) -> Result<(), String> {
    match app {
        LocalApp::LmStudio => lms_server_start(program).await,
        LocalApp::Jan => open(program).map_err(|e| e.to_string()),
    }
}

async fn lms_server_start(lms: &Path) -> Result<(), String> {
    let mut cmd = tokio::process::Command::new(lms);
    cmd.args(["server", "start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Waits for lms itself, not for its output to close: a background service it
    // starts could keep the pipe open.
    let status = tokio::time::timeout(LMS_TIMEOUT, child.wait())
        .await
        .map_err(|_| "lms didn't finish in 60 s.".to_string())?
        .map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let mut err = Vec::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = tokio::time::timeout(Duration::from_secs(2), stderr.read_to_end(&mut err)).await;
    }
    Err(last_line(&err).unwrap_or_else(|| format!("lms exited with code {}.", status.code().unwrap_or(-1))))
}

/// The last line with text in it: where lms says what went wrong.
fn last_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(String::from)
}

fn open(program: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(program);
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = std::process::Command::new(program);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    crate::ollama::process::spawn_reaped(&mut cmd).map(|_| ())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn empty_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aidp-local-apps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lms_is_found_under_home() {
        let home = empty_dir("lms");
        let bin = home.join(".lmstudio").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(LMS), b"").unwrap();
        let found = find_in(LocalApp::LmStudio, Some(&home), None);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(found, Some(bin.join(LMS)));
    }

    #[test]
    fn nothing_is_found_in_an_empty_home() {
        let home = empty_dir("empty");
        assert_eq!(find_in(LocalApp::LmStudio, Some(&home), Some(&home)), None);
        assert_eq!(find_in(LocalApp::LmStudio, None, None), None);
        #[cfg(windows)]
        assert_eq!(find_in(LocalApp::Jan, Some(&home), Some(&home)), None);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn jan_is_found_under_local_app_data() {
        let local = empty_dir("jan");
        let dir = local.join("Programs").join("Jan");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Jan-Desktop.exe"), b"").unwrap();
        let found = find_in(LocalApp::Jan, None, Some(&local));
        std::fs::remove_dir_all(&local).unwrap();
        assert_eq!(found, Some(dir.join("Jan-Desktop.exe")));
    }

    #[test]
    fn the_last_line_with_text_is_the_error() {
        assert_eq!(
            last_line(b"Starting the server...\r\nError: port 1234 is in use\n\n  \n"),
            Some("Error: port 1234 is in use".to_string())
        );
        assert_eq!(last_line(b" \n\n"), None);
    }
}
