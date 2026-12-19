//! 清读 QingDu 自动更新
//!
//! 流程：读取带 Ed25519 签名的 update.json（Release 资产）→ 比较版本 →
//! 后台按「记住的镜像 → 直连 GitHub → 内置 GH Proxy 前缀」顺序下载 Setup →
//! 校验大小 + SHA-256 → 通知前端「已就绪」。安装由主进程执行 `launch_installer`：
//! 临时 PowerShell 等本进程退出后静默运行安装包并重新拉起新版本。
//!
//! 所有这些都发生在后台线程里，不阻塞窗口启动与阅读。

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// GitHub Release 上固定指向「最新版」的清单资产（不走 API，避免匿名限流）。
const MANIFEST_URL: &str =
    "https://github.com/lhp9916/qingdu/releases/latest/download/update.json";

/// Ed25519 公钥（CI 用对应私钥给 update.json 签名）。
const SIGN_PUBKEY_HEX: &str = "25b211bc1bf10be59bffdd6a6d0fdca2580b104086a00e04f1096e2d18d8240d";

/// 国内常用的 GitHub 代理前缀（URL 直接接在原 GitHub 链接前面）。公共镜像随时可能失效，
/// 所以这里只是候选：直连优先，失败后依次尝试，并且记住上次成功的那个。
const MIRROR_PREFIXES: &[&str] = &["https://ghfast.top/", "https://gh-proxy.com/", "https://ghproxy.net/"];

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_SETUP_BYTES: u64 = 64 * 1024 * 1024;
const CONNECT_TIMEOUT_SECS: u64 = 4;

#[derive(Deserialize, Debug)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
    url: String,
}

#[derive(Deserialize, Debug)]
struct Assets {
    setup: Asset,
    #[serde(default)]
    #[allow(dead_code)]
    portable: Option<Asset>,
}

#[derive(Deserialize, Debug)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes_url: Option<String>,
    assets: Assets,
}

#[derive(Deserialize, Debug)]
struct Envelope {
    v: u8,
    payload: String,
    sig: String,
}

/// 仅当 exe 旁边有 Inno Setup 卸载器时视为「安装版」，才允许自动下载安装；
/// 便携版只提示去 Release 页面下载。测试可用环境变量强制打开。
pub fn is_installed() -> bool {
    if std::env::var_os("QINGDU_UPDATE_FORCE_AUTOINSTALL").is_some() {
        return true;
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("unins000.exe").exists()))
        .unwrap_or(false)
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    for i in (0..b.len()).step_by(2) {
        out.push(val(b[i])? * 16 + val(b[i + 1])?);
    }
    Some(out)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches('v').trim_start_matches('V');
    let core = v.split(['-', '+']).next().unwrap_or(v);
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let a = it.next()??;
    let b = it.next().unwrap_or(Some(0))?;
    let c = it.next().unwrap_or(Some(0))?;
    Some((a, b, c))
}

fn verify_and_parse(bytes: &[u8]) -> Result<Manifest, String> {
    let env: Envelope =
        serde_json::from_slice(bytes).map_err(|_| "更新清单格式无效".to_string())?;
    if env.v != 1 {
        return Err("不支持的清单版本".to_string());
    }
    let payload = base64::engine::general_purpose::STANDARD
        .decode(env.payload.trim())
        .map_err(|_| "清单载荷解码失败".to_string())?;
    let sig_bytes = hex_decode(env.sig.trim()).ok_or_else(|| "签名格式无效".to_string())?;
    let sig_arr: [u8; 64] = sig_bytes
        .as_slice()
        .try_into()
        .map_err(|_| "签名长度无效".to_string())?;
    let pub_bytes: [u8; 32] = hex_decode(SIGN_PUBKEY_HEX)
        .and_then(|v| v.as_slice().try_into().ok())
        .ok_or_else(|| "内置公钥无效".to_string())?;
    let key = VerifyingKey::from_bytes(&pub_bytes).map_err(|_| "内置公钥无效".to_string())?;
    let sig = Signature::from_bytes(&sig_arr);
    use ed25519_dalek::Verifier;
    key.verify(&payload, &sig)
        .map_err(|_| "更新清单签名校验失败".to_string())?;
    serde_json::from_slice::<Manifest>(&payload).map_err(|_| "更新清单内容无效".to_string())
}

fn url_with_prefix(prefix: &str, url: &str) -> String {
    if prefix.is_empty() {
        url.to_string()
    } else if prefix.contains("{url}") {
        prefix.replace("{url}", url)
    } else {
        format!("{}{}", prefix, url)
    }
}

/// 候选镜像前缀顺序：环境变量 > 上次成功的镜像 > 直连 GitHub > 内置 GH Proxy 列表。
fn candidate_prefixes(hint: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |p: String| {
        if !out.iter().any(|x| x == &p) {
            out.push(p);
        }
    };
    if let Ok(env_m) = std::env::var("QINGDU_UPDATE_MIRROR") {
        let env_m = env_m.trim().to_string();
        if !env_m.is_empty() {
            push(env_m);
        }
    }
    if let Some(h) = hint {
        let h = h.trim().to_string();
        if !h.is_empty() {
            push(h);
        }
    }
    push(String::new()); // 直连
    for m in MIRROR_PREFIXES {
        push((*m).to_string());
    }
    out
}

fn build_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(timeout_secs))
        .redirects(8)
        .user_agent(&format!("QingDu-Updater/{}", APP_VERSION))
        .try_proxy_from_env(true)
        .build()
}

/// 取一个小文件（清单），依次尝试各镜像，返回 (内容, 成功的前缀)。
fn fetch_small(prefixes: &[String], url: &str, max_bytes: u64) -> Result<(Vec<u8>, String), String> {
    let mut last_err = String::from("网络不可用");
    for prefix in prefixes {
        let full = url_with_prefix(prefix, url);
        let agent = build_agent(15);
        match agent.get(&full).call() {
            Ok(resp) => {
                let mut buf = Vec::new();
                match resp.into_reader().take(max_bytes + 1).read_to_end(&mut buf) {
                    Ok(_) if (buf.len() as u64) <= max_bytes => return Ok((buf, prefix.clone())),
                    Ok(_) => last_err = "更新清单过大".to_string(),
                    Err(_) => last_err = "读取更新清单失败".to_string(),
                }
            }
            Err(e) => last_err = format!("{e}"),
        }
    }
    Err(last_err)
}

/// 流式下载安装包到 dest，校验大小与 SHA-256。
fn download_verified(
    prefixes: &[String],
    asset: &Asset,
    dest: &PathBuf,
) -> Result<String, String> {
    let want_sha = asset.sha256.trim().to_ascii_lowercase();
    let mut last_err = String::from("下载失败");
    let mut verify_err: Option<String> = None;
    for prefix in prefixes {
        let full = url_with_prefix(prefix, &asset.url);
        let agent = build_agent(180);
        let resp = match agent.get(&full).call() {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("{e}");
                continue;
            }
        };
        let mut reader = resp.into_reader();
        let tmp = dest.with_extension("part");
        let mut file = match fs::File::create(&tmp) {
            Ok(f) => f,
            Err(e) => {
                last_err = format!("无法写入临时文件: {e}");
                continue;
            }
        };
        let mut hasher = Sha256::new();
        let mut total: u64 = 0;
        let mut buf = [0u8; 64 * 1024];
        let mut io_ok = true;
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    total += n as u64;
                    if total > MAX_SETUP_BYTES {
                        io_ok = false;
                        last_err = "安装包超出大小限制".to_string();
                        break;
                    }
                    hasher.update(&buf[..n]);
                    if file.write_all(&buf[..n]).is_err() {
                        io_ok = false;
                        last_err = "写入安装包失败".to_string();
                        break;
                    }
                }
                Err(e) => {
                    io_ok = false;
                    last_err = format!("下载中断: {e}");
                    break;
                }
            }
        }
        drop(file);
        if !io_ok {
            let _ = fs::remove_file(&tmp);
            continue;
        }
        let got_sha = hex_encode(&hasher.finalize());
        if total != asset.size {
            verify_err = Some(format!("安装包大小不符（{} / {}）", total, asset.size));
            last_err = verify_err.clone().unwrap_or_default();
            let _ = fs::remove_file(&tmp);
            continue;
        }
        if !want_sha.is_empty() && got_sha != want_sha {
            verify_err = Some("安装包 SHA-256 校验失败".to_string());
            last_err = verify_err.clone().unwrap_or_default();
            let _ = fs::remove_file(&tmp);
            continue;
        }
        if fs::rename(&tmp, dest).is_err() {
            let _ = fs::remove_file(&tmp);
            last_err = "保存安装包失败".to_string();
            continue;
        }
        return Ok(prefix.clone());
    }
    Err(verify_err.unwrap_or(last_err))
}

fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("QingDu-Setup.exe");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if cleaned.is_empty() || !cleaned.to_ascii_lowercase().ends_with(".exe") {
        "QingDu-Setup.exe".to_string()
    } else {
        cleaned
    }
}

fn run_check(
    emit: &dyn Fn(Value),
    manual: bool,
    mirror_hint: Option<String>,
    skipped: Option<String>,
    manifest_override: Option<String>,
) {
    emit(json!({ "type": "update-checking", "manual": manual }));
    let manifest_url = manifest_override
        .or_else(|| std::env::var("QINGDU_UPDATE_MANIFEST_URL").ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| MANIFEST_URL.to_string());
    let prefixes = candidate_prefixes(mirror_hint.as_deref());

    let (bytes, manifest_mirror) = match fetch_small(&prefixes, &manifest_url, MAX_MANIFEST_BYTES) {
        Ok(v) => v,
        Err(e) => {
            emit(json!({ "type": "update-error", "manual": manual, "message": format!("检查更新失败：{e}") }));
            return;
        }
    };
    let manifest = match verify_and_parse(&bytes) {
        Ok(m) => m,
        Err(e) => {
            emit(json!({ "type": "update-error", "manual": manual, "message": e }));
            return;
        }
    };
    let cur = parse_version(APP_VERSION).unwrap_or((0, 0, 0));
    let remote = match parse_version(&manifest.version) {
        Some(v) => v,
        None => {
            emit(json!({ "type": "update-error", "manual": manual, "message": "版本号无效" }));
            return;
        }
    };
    if remote <= cur {
        emit(json!({ "type": "update-none", "manual": manual, "version": APP_VERSION }));
        return;
    }
    if !manual && skipped.as_deref() == Some(manifest.version.as_str()) {
        emit(json!({ "type": "update-none", "manual": false, "version": APP_VERSION, "skipped": true }));
        return;
    }
    let installed = is_installed();
    emit(json!({
        "type": "update-found",
        "manual": manual,
        "version": manifest.version,
        "notesUrl": manifest.notes_url,
        "autoInstall": installed,
        "mirror": manifest_mirror,
    }));
    if !installed {
        // 便携版不自动替换，前端给出「去下载」入口即可
        return;
    }

    let setup = &manifest.assets.setup;
    let dir = std::env::temp_dir().join("qingdu-update");
    if fs::create_dir_all(&dir).is_err() {
        emit(json!({ "type": "update-error", "manual": manual, "message": "无法创建更新目录" }));
        return;
    }
    let dest = dir.join(safe_file_name(&setup.name));
    if let Ok(md) = fs::metadata(&dest) {
        if md.len() == setup.size && !setup.sha256.trim().is_empty() {
            // 可能是上次已下载好的同版本安装包，校验通过则直接复用
            if let Ok(data) = fs::read(&dest) {
                let sha = hex_encode(&Sha256::digest(&data));
                if sha == setup.sha256.trim().to_ascii_lowercase() {
                    emit(json!({ "type": "update-ready", "manual": manual, "version": manifest.version, "path": dest.to_string_lossy(), "mirror": manifest_mirror }));
                    return;
                }
            }
        }
        let _ = fs::remove_file(&dest);
    }
    emit(json!({ "type": "update-downloading", "manual": manual, "version": manifest.version }));
    match download_verified(&prefixes, setup, &dest) {
        Ok(prefix) => emit(json!({
            "type": "update-ready",
            "manual": manual,
            "version": manifest.version,
            "path": dest.to_string_lossy(),
            "mirror": prefix,
        })),
        Err(e) => emit(json!({ "type": "update-error", "manual": manual, "message": format!("下载更新失败：{e}") })),
    }
}

/// 后台线程执行检查（可带自动下载）。`emit` 把事件回调到 UI 线程。
pub fn spawn_check<F>(emit: F, manual: bool, mirror_hint: Option<String>, skipped: Option<String>)
where
    F: Fn(Value) + Send + 'static,
{
    std::thread::spawn(move || {
        run_check(&emit, manual, mirror_hint, skipped, None);
    });
}

/// 隐藏自测入口：`qingdu --update-probe <manifest-url>`，同步跑一遍检查流程并把事件打到 stdout。
pub fn probe(manifest_url: Option<&str>) {
    let emit = |v: Value| {
        println!("{v}");
    };
    run_check(&emit, true, None, None, manifest_url.map(|s| s.to_string()));
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// 等本进程退出 → 静默安装新版本到同一目录 → 重新启动。返回 true 表示已派发（调用方应立刻退出）。
pub fn launch_installer(setup: &PathBuf) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let pid = std::process::id();
    let setup_s = ps_quote(&setup.to_string_lossy());
    let exe_s = ps_quote(&exe.to_string_lossy());
    let dir_s = ps_quote(&exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let script = format!(
        r#"$ErrorActionPreference='SilentlyContinue'
$deadline=(Get-Date).AddSeconds(25)
while ((Get-Process -Id {pid} -ErrorAction SilentlyContinue) -and ((Get-Date) -lt $deadline)) {{ Start-Sleep -Milliseconds 150 }}
Start-Sleep -Milliseconds 250
$a = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/CLOSEAPPLICATIONS','/DIR="{dir_s}"')
Start-Process -FilePath '{setup_s}' -ArgumentList $a -Wait
Start-Process -FilePath '{exe_s}'
"#
    );
    let dir = std::env::temp_dir().join("qingdu-update");
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let script_path = dir.join("apply-update.ps1");
    // UTF-8 BOM，保证中文用户名/路径在 PowerShell 5.1 下也能正确解析
    let mut bytes: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(script.as_bytes());
    if fs::write(&script_path, &bytes).is_err() {
        return false;
    }
    use std::process::Command;
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-WindowStyle",
        "Hidden",
        "-File",
    ]);
    cmd.arg(&script_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.spawn().is_ok()
}

/// 用系统默认浏览器打开链接（仅允许本项目的 GitHub 页面）。
pub fn open_in_browser(url: &str) -> bool {
    let ok = url.starts_with("https://github.com/lhp9916/qingdu");
    if !ok {
        return false;
    }
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", "start", "", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().is_ok()
}
