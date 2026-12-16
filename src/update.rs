//! Keeping Kyyboard up to date, and leaving nothing behind.
//!
//! Every push to GitHub publishes a release with two files: `kyyboard.exe` and a small
//! `latest.toml` with its version and checksum. A background thread reads the small one now
//! and then. If it names a newer version, the new program is downloaded next to this one as
//! `kyyboard-new.exe`, its checksum is compared, and it has to pass a test run. Then the two
//! trade places: the running program becomes `kyyboard-old.exe`, and the new one deletes
//! that when it starts.
//!
//! Only `app` decides when: never during a game, and only when nobody is at the keyboard.

use crate::gfx::Gfx;
use crate::layouts::Layouts;
use crate::settings::{self, Settings};
use crate::windows_keyboards;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, PCWSTR, w};

/// Set by the release build on GitHub. Copies built by hand don't update themselves.
const RELEASE: Option<&str> = option_env!("KYYBOARD_VERSION");
pub const VERSION: &str = match RELEASE {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

const HOST: PCWSTR = w!("github.com");
const RELEASES: &str = "/Kyyora/kyyboard/releases";
const MAX_SIZE: usize = 32 << 20;
/// Started by the previous version, right after an update.
pub const UPDATED: &str = "--updated";
/// Checks that this program works on this computer, without showing anything.
pub const SELF_TEST: &str = "--self-test";

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    /// Built by hand, so there is nothing to compare with.
    Unreleased,
    NotChecked,
    Checking,
    UpToDate,
    /// This version is downloaded and starts with the next restart.
    Ready(String),
    Failed(String),
}

/// The version and checksum of what was downloaded, if there was something newer.
type Outcome = Result<Option<(String, String)>, String>;

pub struct Updater {
    exe: PathBuf,
    pub status: Status,
    /// Checksum of the version that is ready.
    sha256: String,
    result: Option<Receiver<Outcome>>,
}

impl Updater {
    pub fn new() -> Updater {
        let exe = std::env::current_exe().unwrap_or_default();
        let updates = RELEASE.is_some() && exe.is_absolute();
        let status = if updates { Status::NotChecked } else { Status::Unreleased };
        Updater { exe, status, sha256: String::new(), result: None }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.status, Status::Ready(_))
    }

    /// Looks for a newer version in the background and downloads it. Sends `message` to `notify` when done.
    pub fn check(&mut self, notify: HWND, message: u32) {
        if matches!(self.status, Status::Unreleased | Status::Checking | Status::Ready(_)) {
            return;
        }
        self.status = Status::Checking;
        let (send, receive) = channel();
        self.result = Some(receive);
        let (exe, notify) = (self.exe.clone(), notify.0 as isize);
        std::thread::spawn(move || {
            let _ = send.send(prepare(&exe, VERSION, fetch, passes_self_test));
            unsafe {
                let _ = PostMessageW(Some(HWND(notify as *mut _)), message, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// Takes the result of `check`, if it is there.
    pub fn collect(&mut self) {
        let Some(outcome) = self.result.as_ref().and_then(|r| r.try_recv().ok()) else { return };
        self.result = None;
        self.status = match outcome {
            Ok(Some((version, sha256))) => {
                self.sha256 = sha256;
                Status::Ready(version)
            }
            Ok(None) => Status::UpToDate,
            Err(e) => Status::Failed(e),
        };
    }

    /// Puts the downloaded version in place of this one, and starts it if asked.
    /// On success this program should quit right away: the new one is waiting for that.
    pub fn install(&mut self, start: bool) -> bool {
        if !self.is_ready() {
            return false;
        }
        let result = unchanged(&self.exe, &self.sha256).and_then(|_| swap(&self.exe)).and_then(|_| {
            if start && let Err(e) = std::process::Command::new(&self.exe).arg(UPDATED).spawn() {
                swap_back(&self.exe);
                return Err(format!("The new version didn't start ({e})."));
            }
            Ok(())
        });
        self.status = match result {
            Ok(()) => Status::UpToDate,
            Err(e) => Status::Failed(e),
        };
        self.status == Status::UpToDate
    }

    /// Removes what earlier updates and interrupted saves left on the disk.
    pub fn clean_up(&self) {
        remove_leftovers(&self.exe, settings::data_dir().as_deref());
        let old = sibling(&self.exe, "old");
        if old.exists() {
            // The previous version can still be closing.
            std::thread::spawn(move || {
                for _ in 0..40 {
                    if std::fs::remove_file(&old).is_ok() || !old.exists() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        }
    }
}

/// `kyyboard-new.exe` or `kyyboard-old.exe` in the same folder.
fn sibling(exe: &Path, what: &str) -> PathBuf {
    let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
    exe.with_file_name(format!("{stem}-{what}.exe"))
}

fn remove_leftovers(exe: &Path, data: Option<&Path>) {
    const KEEP_BROKEN: Duration = Duration::from_secs(30 * 24 * 3600);
    let _ = std::fs::remove_file(sibling(exe, "new"));
    let Some(data) = data else { return };
    let _ = std::fs::remove_file(data.join("settings.toml.tmp"));
    // Settings that could not be read are kept for a month, in case they are still wanted.
    let broken = data.join("settings.toml.broken");
    let age = std::fs::metadata(&broken).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|age| age > KEEP_BROKEN) {
        let _ = std::fs::remove_file(&broken);
    }
}

/// It can take hours until the new version gets its turn, so make sure it is still the same file.
fn unchanged(exe: &Path, expected: &str) -> Result<(), String> {
    let new = sibling(exe, "new");
    if std::fs::read(&new).ok().and_then(|data| sha256(&data)).is_some_and(|found| found == expected) {
        return Ok(());
    }
    let _ = std::fs::remove_file(&new);
    Err("The downloaded version was changed or removed, so it was not installed.".into())
}

fn swap(exe: &Path) -> Result<(), String> {
    let (new, old) = (sibling(exe, "new"), sibling(exe, "old"));
    let failed = |e: std::io::Error| format!("The program file couldn't be replaced ({e}).");
    let _ = std::fs::remove_file(&old);
    // Windows lets a running program be renamed, but not deleted.
    std::fs::rename(exe, &old).map_err(failed)?;
    std::fs::rename(&new, exe).map_err(|e| {
        let _ = std::fs::rename(&old, exe);
        failed(e)
    })
}

fn swap_back(exe: &Path) {
    let _ = std::fs::remove_file(exe);
    let _ = std::fs::rename(sibling(exe, "old"), exe);
}

#[derive(Deserialize)]
struct Latest {
    version: String,
    sha256: String,
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// Downloads the newest version next to `exe`, if it is newer than `current`.
fn prepare(exe: &Path, current: &str, fetch: impl Fn(&str) -> Result<Vec<u8>, String>, works: impl Fn(&Path) -> bool) -> Outcome {
    let text = String::from_utf8(fetch(&format!("{RELEASES}/latest/download/latest.toml"))?).map_err(|e| e.to_string())?;
    let latest: Latest = toml::from_str(&text).map_err(|_| "GitHub sent something unexpected.".to_string())?;
    let found = numbers(&latest.version).ok_or("GitHub sent something unexpected.")?;
    if Some(found) <= numbers(current) {
        return Ok(None);
    }
    let [a, b, c] = found;
    let version = format!("{a}.{b}.{c}");
    let program = fetch(&format!("{RELEASES}/download/v{version}/kyyboard.exe"))?;
    let hash = sha256(&program).filter(|hash| hash.eq_ignore_ascii_case(latest.sha256.trim()));
    let hash = hash.ok_or("The download was damaged.")?;
    let new = sibling(exe, "new");
    std::fs::write(&new, &program).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("Can't write to the folder Kyyboard is in ({e}).")
    })?;
    if !works(&new) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("Version {version} doesn't work on this PC, so it was skipped."));
    }
    Ok(Some((version, hash)))
}

fn sha256(data: &[u8]) -> Option<String> {
    let mut hash = [0u8; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.is_ok();
    ok.then(|| hash.iter().map(|b| format!("{b:02x}")).collect())
}

fn passes_self_test(exe: &Path) -> bool {
    let Ok(mut child) = std::process::Command::new(exe).arg(SELF_TEST).spawn() else { return false };
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// What a new version has to manage before it replaces the old one: starting, drawing,
/// and understanding the settings that are there.
pub fn self_test() -> bool {
    let settings = settings::data_dir().and_then(|d| std::fs::read_to_string(d.join("settings.toml")).ok());
    Gfx::new().is_ok()
        && Layouts::new(None).errors.is_empty()
        && windows_keyboards::read(windows_keyboards::US).is_some()
        && settings.is_none_or(|text| toml::from_str::<Settings>(&text).is_ok())
}

// ---------- download ----------

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(h: *mut core::ffi::c_void) -> Result<Handle, String> {
        if h.is_null() { Err(offline(windows::core::Error::from_thread())) } else { Ok(Handle(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn offline(_: windows::core::Error) -> String {
    "Couldn't reach GitHub.".into()
}

/// Downloads a file from GitHub over HTTPS. Windows checks the certificate and follows redirects.
fn fetch(path: &str) -> Result<Vec<u8>, String> {
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("Kyyboard"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let connection = Handle::new(WinHttpConnect(session.0, HOST, 443, 0))?;
        let request = WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        );
        let request = Handle::new(request)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(offline)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(offline)?;

        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, what, None, Some(&mut status as *mut _ as *mut _), &mut size, std::ptr::null_mut())
            .map_err(offline)?;
        if status != 200 {
            return Err(format!("GitHub answered with error {status}."));
        }
        let mut data = Vec::new();
        let mut buffer = vec![0u8; 64 << 10];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut read).map_err(offline)?;
            if read == 0 {
                return Ok(data);
            }
            data.extend_from_slice(&buffer[..read as usize]);
            if data.len() > MAX_SIZE {
                return Err("The download was far too large.".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a pretend program in it, removed again at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("kyyboard-test-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("kyyboard.exe"), "one").unwrap();
            Folder(dir)
        }
        fn exe(&self) -> PathBuf {
            self.0.join("kyyboard.exe")
        }
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> =
                std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn github(version: &'static str, program: &'static str) -> impl Fn(&str) -> Result<Vec<u8>, String> {
        move |path| {
            if path.ends_with("/latest/download/latest.toml") {
                Ok(format!("version = \"{version}\"\nsha256 = \"{}\"\n", sha256(b"two").unwrap()).into_bytes())
            } else if path.ends_with(&format!("/download/v{version}/kyyboard.exe")) {
                Ok(program.into())
            } else {
                Err(format!("unexpected {path}"))
            }
        }
    }

    #[test]
    fn an_update_takes_over_and_leaves_nothing_behind() {
        let dir = Folder::new("swap");
        let exe = dir.exe();
        let two = sha256(b"two").unwrap();
        assert_eq!(prepare(&exe, "0.2.9", github("0.2.10", "two"), |_| true), Ok(Some(("0.2.10".into(), two.clone()))));
        assert_eq!(dir.files(), ["kyyboard-new.exe", "kyyboard.exe"]);

        let mut updater = Updater { exe: exe.clone(), status: Status::Ready("0.2.10".into()), sha256: two, result: None };
        assert!(updater.install(false));
        assert!(!updater.install(false), "installs only once");
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "two");

        for junk in ["settings.toml.tmp", "kyyboard-new.exe"] {
            std::fs::write(dir.0.join(junk), "junk").unwrap();
        }
        std::fs::write(dir.0.join("settings.toml.broken"), "recent").unwrap();
        remove_leftovers(&exe, Some(&dir.0));
        updater.clean_up();
        let end = Instant::now() + Duration::from_secs(5);
        while dir.files().len() > 2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(dir.files(), ["kyyboard.exe", "settings.toml.broken"]);
    }

    #[test]
    fn bad_updates_are_refused_and_removed() {
        let dir = Folder::new("bad");
        let exe = dir.exe();
        for current in ["0.2.10", "0.2.11", "1.0.0"] {
            assert_eq!(prepare(&exe, current, github("0.2.10", "two"), |_| true), Ok(None), "{current}");
        }
        assert!(prepare(&exe, "0.2.9", github("0.2.10", "tampered"), |_| true).is_err());
        assert!(prepare(&exe, "0.2.9", github("0.2.10", "two"), |_| false).is_err());
        assert!(prepare(&exe, "0.2.9", github("../evil", "two"), |_| true).is_err());
        assert!(prepare(&exe, "0.2.9", |_| Err("offline".into()), |_| true).is_err());
        assert_eq!(dir.files(), ["kyyboard.exe"]);
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "one");
    }

    #[test]
    fn a_failed_swap_keeps_the_old_version() {
        let dir = Folder::new("failed");
        let mut updater = Updater { exe: dir.exe(), status: Status::Ready("9.9.9".into()), sha256: sha256(b"two").unwrap(), result: None };
        assert!(!updater.install(false), "there is no new version to install");
        assert!(matches!(updater.status, Status::Failed(_)));
        std::fs::write(sibling(&dir.exe(), "new"), "swapped by someone").unwrap();
        updater.status = Status::Ready("9.9.9".into());
        assert!(!updater.install(false), "the file is not the one that was checked");
        assert!(matches!(updater.status, Status::Failed(_)));
        assert_eq!(dir.files(), ["kyyboard.exe"]);
        assert_eq!(std::fs::read_to_string(dir.exe()).unwrap(), "one");
    }

    #[test]
    fn this_version_passes_its_own_test() {
        assert!(Gfx::new().is_ok());
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(numbers(VERSION).is_some());
    }

    /// Uses the internet, so it only runs when asked: `cargo test -- --ignored github`.
    #[test]
    #[ignore]
    fn github_has_a_release() {
        let dir = Folder::new("github");
        let found = prepare(&dir.exe(), "0.0.0", fetch, passes_self_test);
        println!("{found:?}");
        assert!(matches!(found, Ok(Some(_))));
    }
}
