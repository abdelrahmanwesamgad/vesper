//! New versions come from the releases on GitHub. The file must have the SHA-256 that GitHub names for it, and it must start on
//! this computer before it takes the place of this program.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

const LATEST: &str = "https://api.github.com/repos/abdelrahmanwesamgad/vesper/releases/latest";
const RELEASES: &str = "https://github.com/abdelrahmanwesamgad/vesper/releases/";
const FILE: &str = if cfg!(windows) { "Vesper.exe" } else { "vesper-linux-x64.tar.gz" };

/// The version that is in place now and its program, to start when this one has ended. Locked during a check: one at a time.
static AGAIN: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);

/// Puts a newer version in place and returns its number; None: this one is the newest.
pub fn run() -> Result<Option<String>, String> {
    let mut again = AGAIN.lock().unwrap_or_else(|e| e.into_inner());
    if again.is_none() {
        let exe = std::env::current_exe().ok().filter(|p| p.is_file()).ok_or("Vesper cannot find its own file")?;
        *again = replace(LATEST, RELEASES, env!("CARGO_PKG_VERSION"), &exe)?.map(|version| (version, exe));
    }
    Ok(again.as_ref().map(|a| a.0.clone()))
}

/// Called last, when no window and no lock of this copy is left. Does not wait for a check that still runs.
pub fn start_again() {
    if let Some((_, exe)) = AGAIN.try_lock().ok().and_then(|mut a| a.take()) {
        let _ = Command::new(exe).spawn();
    }
}

/// Windows keeps the file of a running program: the old version can only be removed by the new one.
pub fn tidy() {
    if cfg!(windows) && let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(beside(&exe, "old"));
    }
}

/// "0.10.0" is newer than "0.9.2".
fn newer(new: &str, old: &str) -> bool {
    let numbers = |v: &str| v.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
    matches!((numbers(new), numbers(old)), (Some(n), Some(o)) if n.len() == 3 && n > o)
}

/// "Vesper.exe" -> "Vesper.new.exe"
fn beside(exe: &Path, word: &str) -> PathBuf {
    match exe.extension() {
        Some(end) => exe.with_extension(format!("{word}.{}", end.to_string_lossy())),
        None => exe.with_extension(word),
    }
}

fn replace(latest: &str, releases: &str, have: &str, exe: &Path) -> Result<Option<String>, String> {
    let away = || "Could not reach GitHub".to_string();
    let answer = crate::ai::quiet_curl().args(["-fsSL", "--max-time", "30", latest]).output().map_err(|_| away())?;
    let release: Value = serde_json::from_slice(&answer.stdout).map_err(|_| away())?;
    let version = release["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if !newer(&version, have) {
        return Ok(None);
    }
    let file = release["assets"].as_array().into_iter().flatten().find(|a| a["name"] == FILE);
    let file = file.and_then(|a| Some((a["browser_download_url"].as_str()?, a["digest"].as_str()?.strip_prefix("sha256:")?)));
    let (url, sha) = file.filter(|f| f.0.starts_with(releases)).ok_or_else(|| format!("Vesper {version} has no file for this system"))?;
    // beside the program: the same disk, and it shows at once whether this folder may be changed
    let (dir, new) = (exe.parent().ok_or_else(away)?, beside(exe, "new"));
    std::fs::File::create(&new).map_err(|_| format!("Vesper {version} is out: right-click, About, Releases"))?;
    let done = fetch(url, sha, dir, &new).and_then(|()| starts(&new, &version)).and_then(|()| swap(&new, exe));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done.map(|()| Some(version))
}

fn fetch(url: &str, sha: &str, dir: &Path, new: &Path) -> Result<(), String> {
    let name = new.file_name().unwrap_or_default();
    // a relative name: curl on Windows loses letters like é in arguments, not in the folder it starts in
    let got = crate::ai::quiet_curl().current_dir(dir).args(["-fsSL", "--max-time", "1800", "-o"]).arg(name).arg(url).status();
    if !got.is_ok_and(|s| s.success()) {
        return Err("The new version could not be downloaded".into());
    }
    let bytes = std::fs::read(new).map_err(|e| e.to_string())?;
    if Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() != sha {
        return Err("The new version arrived damaged".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let packed = new.with_extension("tar.gz");
        let out = std::fs::rename(new, &packed).and_then(|()| std::fs::File::create(new)).map_err(|e| e.to_string())?;
        let unpacked = Command::new("tar").arg("-xzOf").arg(&packed).arg("vesper/vesper").stdout(out).status();
        let _ = std::fs::remove_file(&packed);
        if !unpacked.is_ok_and(|s| s.success()) || std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755)).is_err() {
            return Err("The new version could not be unpacked".into());
        }
    }
    Ok(())
}

/// A program that this system cannot run (an older Linux, a virus scanner) must never take the place of one that works.
fn starts(new: &Path, version: &str) -> Result<(), String> {
    let said = Command::new(new).arg("version").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    if said.is_ok_and(|s| s == format!("vesper {version}")) { Ok(()) } else { Err(format!("Vesper {version} does not run on this computer")) }
}

fn swap(new: &Path, exe: &Path) -> Result<(), String> {
    let cannot = |e: std::io::Error| format!("The new version could not be put in place: {e}");
    #[cfg(windows)]
    {
        let old = beside(exe, "old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old).map_err(cannot)?;
        std::fs::rename(new, exe).map_err(|e| {
            let _ = std::fs::rename(&old, exe);
            cannot(e)
        })
    }
    #[cfg(not(windows))]
    std::fs::rename(new, exe).map_err(cannot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert!(newer("0.10.0", "0.9.2") && newer("1.0.0", "0.99.99") && newer("0.1.1", "0.1.0"));
        assert!(!newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0") && !newer("", "0.1.0") && !newer("models-1", "0.1.0") && !newer("1.0", "0.1.0"));
    }

    /// A release on the disk: `program` as version `tag`. Returns the address of its description.
    fn release(dir: &Path, tag: &str, program: &Path, spoil: bool) -> String {
        let file = dir.join(FILE);
        if cfg!(windows) {
            std::fs::copy(program, &file).unwrap();
        } else {
            std::fs::create_dir_all(dir.join("vesper")).unwrap();
            std::fs::copy(program, dir.join("vesper/vesper")).unwrap();
            assert!(Command::new("tar").current_dir(dir).args(["-czf", FILE, "vesper"]).status().unwrap().success());
        }
        let sha: String = Sha256::digest(std::fs::read(&file).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
        let sha = if spoil { sha.replace(['0', '1', '2', '3'], "4") } else { sha };
        let at = |p: &Path| format!("file:///{}", p.display().to_string().replace('\\', "/").trim_start_matches('/'));
        let json = serde_json::json!({ "tag_name": tag, "assets": [{ "name": FILE, "browser_download_url": at(&file), "digest": format!("sha256:{sha}") }] });
        std::fs::write(dir.join("latest.json"), json.to_string()).unwrap();
        at(&dir.join("latest.json"))
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vesper-update-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn takes_only_a_newer_whole_and_working_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("unix");
        let script = |name: &str, says: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\necho {says}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let (exe, good, bad) = (script("program", "vesper 0.1.0"), script("good", "vesper 0.2.0"), script("bad", "Segmentation fault"));
        let old = std::fs::read(&exe).unwrap();
        let try_it = |latest: &str| replace(latest, "file://", "0.1.0", &exe);
        assert_eq!(try_it(&release(&dir, "v0.1.0", &good, false)), Ok(None));
        assert!(try_it(&release(&dir, "v0.2.0", &good, true)).unwrap_err().contains("damaged"));
        assert!(try_it(&release(&dir, "v0.2.0", &bad, false)).unwrap_err().contains("does not run"));
        assert!(replace(&release(&dir, "v0.2.0", &good, false), RELEASES, "0.1.0", &exe).unwrap_err().contains("no file"));
        assert!(std::fs::read(&exe).unwrap() == old && !beside(&exe, "new").exists());
        assert_eq!(try_it(&release(&dir, "v0.2.0", &good, false)), Ok(Some("0.2.0".into())));
        assert!(std::fs::read(&exe).unwrap() == std::fs::read(&good).unwrap() && !beside(&exe, "new").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// With the real program of `cargo build --release`.
    #[test]
    #[ignore]
    fn desktop_replaces_the_program() {
        let dir = folder("مجلد é");
        let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release").join(if cfg!(windows) { "vesper.exe" } else { "vesper" });
        let exe = dir.join(if cfg!(windows) { "Vesper.exe" } else { "own" });
        std::fs::write(&exe, "old").unwrap();
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(replace(&release(&folder("release"), &format!("v{version}"), &built, false), "file://", "0.0.1", &exe), Ok(Some(version.into())));
        assert!(std::fs::read(&exe).unwrap() == std::fs::read(&built).unwrap());
    }
}
