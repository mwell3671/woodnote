use std::cmp::Ordering;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

const UPDATE_PUBLIC_KEY_HEX: &str =
    "bc5612885c872cd170f1fd7536fe1b373580fd4f81cd3c11a6be915e9e85a35f";
const GITHUB_FEED: &str =
    "https://github.com/mwell3671/woodnote/releases/latest/download/woodnote-update.txt";
const GITEE_FEED: &str =
    "https://gitee.com/mwell3671/woodnote/raw/main/updates/woodnote-update.txt";
const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
const FEED_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_UPDATE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub url_github: String,
    pub url_gitee: String,
    pub sha256: [u8; 32],
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub preview: Option<u64>,
}

impl Version {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (core, suffix) = text
            .split_once('-')
            .map_or((text, None), |(a, b)| (a, Some(b)));
        let nums: Vec<&str> = core.split('.').collect();
        if nums.len() != 3 {
            return Err("版本号格式无效".into());
        }
        let parse = |s: &str| s.parse::<u64>().map_err(|_| "版本号格式无效".to_string());
        let preview = match suffix {
            None => None,
            Some(s) => {
                let n = s
                    .strip_prefix("preview.")
                    .ok_or_else(|| "不支持的预览版本格式".to_string())?;
                Some(n.parse::<u64>().map_err(|_| "预览编号无效".to_string())?)
            }
        };
        Ok(Self {
            major: parse(nums[0])?,
            minor: parse(nums[1])?,
            patch: parse(nums[2])?,
            preview,
        })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.preview, other.preview) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(&b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version is valid")
}

pub fn manifest_payload(m: &Manifest) -> String {
    format!(
        "format=woodnote-update-v1\nversion={}\ngithub={}\ngitee={}\nsha256={}\nsize={}\n",
        m.version,
        m.url_github,
        m.url_gitee,
        hex::encode(m.sha256),
        m.size
    )
}

fn safe_update_url(url: &str) -> bool {
    url.starts_with("https://github.com/mwell3671/woodnote/")
        || url.starts_with("https://gitee.com/mwell3671/woodnote/")
}

pub fn verify_manifest_text(text: &str, public_key: &[u8; 32]) -> Result<Manifest, String> {
    let marker = "signature=";
    let signature_start = text
        .rfind(marker)
        .ok_or_else(|| "更新清单缺少签名".to_string())?;
    if signature_start != 0 {
        let prev = text.as_bytes()[signature_start - 1];
        if prev != b'\n' && prev != b'\r' {
            return Err("更新清单签名位置无效".into());
        }
    }
    let signed = &text[..signature_start];
    let signature_hex = text[signature_start + marker.len()..].trim();
    let signature_bytes =
        hex::decode(signature_hex).map_err(|_| "更新清单签名不是有效十六进制".to_string())?;
    let signature_bytes: [u8; 64] = signature_bytes
        .try_into()
        .map_err(|_| "更新清单签名长度无效".to_string())?;
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| "内置更新公钥无效".to_string())?;
    key.verify(signed.as_bytes(), &Signature::from_bytes(&signature_bytes))
        .map_err(|_| "更新清单签名校验失败".to_string())?;

    let mut map = std::collections::HashMap::new();
    for line in signed.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        map.insert(k.trim(), v.trim());
    }
    if map.get("format") != Some(&"woodnote-update-v1") {
        return Err("更新清单格式不支持".into());
    }
    let version = map
        .get("version")
        .ok_or_else(|| "更新清单缺少版本号".to_string())?
        .to_string();
    Version::parse(&version)?;
    let url_github = map.get("github").copied().unwrap_or_default().to_string();
    let url_gitee = map.get("gitee").copied().unwrap_or_default().to_string();
    if !safe_update_url(&url_github) && !safe_update_url(&url_gitee) {
        return Err("更新清单没有可信的下载地址".into());
    }
    if !url_github.is_empty() && !safe_update_url(&url_github) {
        return Err("GitHub 更新地址不可信".into());
    }
    if !url_gitee.is_empty() && !safe_update_url(&url_gitee) {
        return Err("Gitee 更新地址不可信".into());
    }
    let hash_bytes = hex::decode(
        map.get("sha256")
            .ok_or_else(|| "更新清单缺少哈希".to_string())?,
    )
    .map_err(|_| "更新哈希格式无效".to_string())?;
    let sha256: [u8; 32] = hash_bytes
        .try_into()
        .map_err(|_| "更新哈希长度无效".to_string())?;
    let size: u64 = map
        .get("size")
        .ok_or_else(|| "更新清单缺少文件大小".to_string())?
        .parse()
        .map_err(|_| "更新文件大小无效".to_string())?;
    if size == 0 || size > MAX_UPDATE_BYTES {
        return Err("更新包大小超出范围".into());
    }
    Ok(Manifest {
        version,
        url_github,
        url_gitee,
        sha256,
        size,
    })
}

pub fn verify_manifest(text: &str) -> Result<Manifest, String> {
    let key: [u8; 32] = hex::decode(UPDATE_PUBLIC_KEY_HEX)
        .expect("embedded public key hex")
        .try_into()
        .expect("embedded public key length");
    verify_manifest_text(text, &key)
}

fn https_agent(timeout: Duration) -> Result<ureq::Agent, String> {
    // ureq's `native-tls` feature only compiles the backend; it deliberately does not install
    // it as the default connector. Leaving this builder off produces an HTTPS agent with
    // `NoTlsConfig`, which fails every request before touching the network.
    let tls = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| format!("无法初始化系统 TLS：{e}"))?;
    Ok(ureq::AgentBuilder::new()
        .timeout(timeout)
        .redirects(5)
        .tls_connector(Arc::new(tls))
        .build())
}

fn fetch_text(url: &str, timeout: Duration) -> Result<String, String> {
    let agent = https_agent(timeout)?;
    let response = agent
        .get(url)
        .set("User-Agent", "Woodnote-Updater")
        .call()
        .map_err(|e| format!("{e}"))?;
    let mut text = String::new();
    response
        .into_reader()
        .take(256 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| format!("读取更新清单失败：{e}"))?;
    Ok(text)
}

fn fetch_manifest() -> Result<(Manifest, bool), String> {
    // false = GitHub feed, true = Gitee fallback feed.
    match fetch_text(GITHUB_FEED, FEED_TIMEOUT) {
        Ok(text) => verify_manifest(&text).map(|m| (m, false)),
        Err(github_error) => match fetch_text(GITEE_FEED, FEED_TIMEOUT) {
            Ok(text) => verify_manifest(&text).map(|m| (m, true)),
            Err(gitee_error) => Err(format!(
                "GitHub 与 Gitee 都暂时无法获取更新信息（{github_error}；{gitee_error}）"
            )),
        },
    }
}

pub fn update_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Woodnote").join("updates")
}

fn sha256_file(path: &Path) -> Result<[u8; 32], String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("无法读取文件：{e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取文件失败：{e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

fn download_candidate(url: &str, manifest: &Manifest, dest: &Path) -> Result<(), String> {
    let agent = https_agent(DOWNLOAD_TIMEOUT)?;
    let response = agent
        .get(url)
        .set("User-Agent", "Woodnote-Updater")
        .call()
        .map_err(|e| format!("{e}"))?;
    let mut reader = response.into_reader();
    let part = dest.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| format!("无法创建更新包：{e}"))?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("下载中断：{e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > manifest.size || total > MAX_UPDATE_BYTES {
            let _ = std::fs::remove_file(&part);
            return Err("更新包超过清单声明的大小".into());
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| format!("写入更新包失败：{e}"))?;
    }
    drop(file);
    let got: [u8; 32] = hasher.finalize().into();
    if total != manifest.size || got != manifest.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err("更新包大小或 SHA-256 不匹配".into());
    }
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&part, dest).map_err(|e| format!("无法完成更新包落盘：{e}"))?;
    Ok(())
}

fn download_update(manifest: &Manifest, gitee_first: bool) -> Result<PathBuf, String> {
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建更新目录：{e}"))?;
    let safe_version = manifest
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect::<String>();
    let dest = dir.join(format!("woodnote-{safe_version}.exe"));
    if dest.is_file() && sha256_file(&dest).ok() == Some(manifest.sha256) {
        return Ok(dest);
    }
    let mut urls = Vec::new();
    if gitee_first {
        urls.extend([manifest.url_gitee.as_str(), manifest.url_github.as_str()]);
    } else {
        urls.extend([manifest.url_github.as_str(), manifest.url_gitee.as_str()]);
    }
    let mut last = "没有可用更新地址".to_string();
    for url in urls.into_iter().filter(|u| !u.is_empty()) {
        match download_candidate(url, manifest, &dest) {
            Ok(()) => return Ok(dest),
            Err(e) => last = e,
        }
    }
    Err(format!("更新包下载失败：{last}"))
}

pub fn check_for_update() -> Result<Option<(Manifest, PathBuf)>, String> {
    let (manifest, gitee_feed) = fetch_manifest()?;
    let offered = Version::parse(&manifest.version)?;
    if offered <= current_version() {
        return Ok(None);
    }
    let path = download_update(&manifest, gitee_feed)?;
    Ok(Some((manifest, path)))
}

#[derive(Clone, Debug)]
pub enum UpdateEvent {
    Status(String),
    Ready {
        version: String,
        path: PathBuf,
        sha256: String,
    },
}

pub struct UpdateService {
    stop: Arc<AtomicBool>,
    pub rx: Receiver<UpdateEvent>,
    handle: Option<JoinHandle<()>>,
}

impl UpdateService {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let handle = thread::Builder::new()
            .name("woodnote-update".into())
            .spawn(move || loop {
                if stop_thread.load(AtomicOrdering::Relaxed) {
                    break;
                }
                let _ = tx.send(UpdateEvent::Status("正在检查更新…".into()));
                match check_for_update() {
                    Ok(Some((m, path))) => {
                        let _ = tx.send(UpdateEvent::Ready {
                            version: m.version.clone(),
                            path,
                            sha256: hex::encode(m.sha256),
                        });
                        break;
                    }
                    Ok(None) => {
                        let ver = env!("CARGO_PKG_VERSION");
                        let _ = tx.send(UpdateEvent::Status(format!("已是最新版本（{ver}）")));
                    }
                    Err(_e) => {
                        let _ =
                            tx.send(UpdateEvent::Status("暂时无法检查更新，5 分钟后再试".into()));
                    }
                }
                let started = Instant::now();
                while started.elapsed() < CHECK_INTERVAL {
                    if stop_thread.load(AtomicOrdering::Relaxed) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            })
            .ok();
        Self { stop, rx, handle }
    }
}

impl Drop for UpdateService {
    fn drop(&mut self) {
        self.stop.store(true, AtomicOrdering::Relaxed);
        let _ = self.handle.take();
    }
}

pub fn spawn_update_helper(
    replacement: &Path,
    expected_hash: &str,
    relaunch: bool,
) -> Result<(), String> {
    let current = std::env::current_exe().map_err(|e| format!("无法定位当前程序：{e}"))?;
    let dir = update_dir().join("helper");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法准备更新助手目录：{e}"))?;
    let helper = dir.join(format!("woodnote-update-helper-{}.exe", std::process::id()));
    if helper.exists() {
        let _ = std::fs::remove_file(&helper);
    }
    std::fs::copy(&current, &helper).map_err(|e| format!("无法复制更新助手：{e}"))?;
    let mut command = std::process::Command::new(&helper);
    command
        .arg("--apply-update")
        .arg(std::process::id().to_string())
        .arg(replacement)
        .arg(&current)
        .arg(expected_hash)
        .arg(if relaunch { "1" } else { "0" })
        .arg("--");
    for arg in std::env::args().skip(1) {
        command.arg(arg);
    }
    command
        .current_dir(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法启动更新助手：{e}"))
}

fn wait_for_pid_exit(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, 60_000);
            let _ = CloseHandle(handle);
        } else {
            thread::sleep(Duration::from_millis(500));
        }
    }
}

fn install_replacement(replacement: &Path, target: &Path, expected_hash: &str) -> Result<(), i32> {
    if sha256_file(replacement).map(hex::encode).as_deref() != Ok(expected_hash) {
        return Err(4);
    }
    let backup = target.with_extension("exe.old");
    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }
    if target.exists() && std::fs::rename(target, &backup).is_err() {
        return Err(5);
    }
    if std::fs::copy(replacement, target).is_err() {
        if backup.exists() {
            let _ = std::fs::rename(&backup, target);
        }
        return Err(6);
    }
    if sha256_file(target).map(hex::encode).as_deref() != Ok(expected_hash) {
        let _ = std::fs::remove_file(target);
        if backup.exists() {
            let _ = std::fs::rename(&backup, target);
        }
        return Err(7);
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
}

/// Invoked from `main` before Win32/GDI startup when this copy is running as the update helper.
pub fn run_helper_if_requested() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--apply-update") {
        return None;
    }
    let fail = |code: i32| Some(code);
    if args.len() < 8 {
        return fail(2);
    }
    let Ok(pid) = args[2].parse::<u32>() else {
        return fail(3);
    };
    let replacement = PathBuf::from(&args[3]);
    let target = PathBuf::from(&args[4]);
    let expected_hash = &args[5];
    let relaunch = args[6] == "1";
    let dash = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let original_args = if dash + 1 < args.len() {
        args[dash + 1..].to_vec()
    } else {
        Vec::new()
    };

    wait_for_pid_exit(pid);
    if let Err(code) = install_replacement(&replacement, &target, expected_hash) {
        return fail(code);
    }
    if relaunch {
        let mut command = std::process::Command::new(&target);
        command.args(&original_args);
        if let Some(parent) = target.parent() {
            command.current_dir(parent);
        }
        if command.spawn().is_err() {
            return fail(8);
        }
    }
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signed(manifest: &Manifest, key: &SigningKey) -> String {
        let mut text = manifest_payload(manifest);
        let sig = key.sign(text.as_bytes());
        text.push_str("signature=");
        text.push_str(&hex::encode(sig.to_bytes()));
        text.push('\n');
        text
    }

    fn sample() -> Manifest {
        Manifest {
            version: "0.2.0-preview.3".into(),
            url_github: "https://github.com/mwell3671/woodnote/releases/download/v0.2.0-preview.3/woodnote.exe".into(),
            url_gitee: "https://gitee.com/mwell3671/woodnote/releases/download/v0.2.0-preview.3/woodnote.exe".into(),
            sha256: [7u8; 32],
            size: 700_000,
        }
    }

    #[test]
    fn versions_order_previews_and_stable_correctly() {
        let p2 = Version::parse("0.2.0-preview.2").unwrap();
        let p10 = Version::parse("0.2.0-preview.10").unwrap();
        let stable = Version::parse("0.2.0").unwrap();
        assert!(p10 > p2);
        assert!(stable > p10);
        // Keep this independent of the package version so every small preview registration
        // does not break the version-ordering regression.
        let current = current_version();
        let mut newer = current.clone();
        match newer.preview.as_mut() {
            Some(n) => *n += 1,
            None => newer.patch += 1,
        }
        assert!(newer > current);
        if let Some(n) = current.preview {
            assert!(n > 0);
            let mut older = current.clone();
            older.preview = Some(n - 1);
            assert!(older < current);
        }
        assert!(Version::parse("0.2.0-preview.3-x86").is_err());
    }

    #[test]
    fn signed_manifest_verifies_and_tampering_is_rejected() {
        let key = SigningKey::from_bytes(&[9u8; 32]);
        let public = key.verifying_key().to_bytes();
        let good = signed(&sample(), &key);
        let parsed = verify_manifest_text(&good, &public).unwrap();
        assert_eq!(parsed, sample());
        let tampered = good.replace("700000", "700001");
        assert!(verify_manifest_text(&tampered, &public).is_err());
        assert!(verify_manifest_text(&good, &[8u8; 32]).is_err());
    }

    #[test]
    fn embedded_update_key_verifies_offline_signed_release_vector() {
        let text = "format=woodnote-update-v1\nversion=0.2.0-preview.3\ngithub=https://github.com/mwell3671/woodnote/releases/download/v0.2.0-preview.3/woodnote.exe\ngitee=https://gitee.com/mwell3671/woodnote/releases/download/v0.2.0-preview.3/woodnote.exe\nsha256=ba92d39873f0ebf60c3b651fa88b8fb58aa8d794c0533442228e7b36342c2429\nsize=684032\nsignature=44afce47969386adbc6cda9a856e38dc9c4692127f22ff695207d14f758a1b9e80a53649ad68758ebf92394a1b876a55255c7002d5f940eaf194de5ca74ead0b\n";
        let manifest = verify_manifest(text).unwrap();
        assert_eq!(manifest.version, "0.2.0-preview.3");
        assert_eq!(manifest.size, 684032);
        assert_eq!(manifest.sha256[0], 0xba);
    }

    #[test]
    fn helper_rejects_bad_hash_and_atomically_installs_verified_exe() {
        let base = std::env::temp_dir().join(format!(
            "woodnote_update_helper_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let target = base.join("木笺.exe");
        let replacement = base.join("new.exe");
        std::fs::write(&target, b"old-binary").unwrap();
        std::fs::write(&replacement, b"new-binary").unwrap();
        let hash = sha256_file(&replacement).unwrap();
        let good = hex::encode(hash);
        assert_eq!(install_replacement(&replacement, &target, "00"), Err(4));
        assert_eq!(std::fs::read(&target).unwrap(), b"old-binary");
        install_replacement(&replacement, &target, &good).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new-binary");
        assert!(!target.with_extension("exe.old").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn manifest_rejects_untrusted_urls_and_bad_hashes() {
        let key = SigningKey::from_bytes(&[5u8; 32]);
        let public = key.verifying_key().to_bytes();
        let mut m = sample();
        m.url_github =
            "http://github.com/mwell3671/woodnote/releases/download/x/woodnote.exe".into();
        assert!(verify_manifest_text(&signed(&m, &key), &public).is_err());
        let mut m = sample();
        m.url_gitee = "https://evil.example/woodnote.exe".into();
        assert!(verify_manifest_text(&signed(&m, &key), &public).is_err());
    }
}
