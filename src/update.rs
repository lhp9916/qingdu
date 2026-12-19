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

/// 应用数据根目录：%LOCALAPPDATA%\QingDu（仅本用户可写）。
pub fn local_app_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(std::env::temp_dir)
        .join("QingDu")
}

/// 更新暂存目录：%LOCALAPPDATA%\QingDu\update（不用 %TEMP%，避免共享写入面）。
fn update_dir() -> PathBuf {
    local_app_data_dir().join("update")
}

/// 随机后缀：时间戳纳秒 + pid，避免固定/可预测文件名。
fn nonce() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}{:x}", t, std::process::id())
}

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
    key.verify_strict(&payload, &sig)
        .map_err(|_| "更新清单签名校验失败".to_string())?;
    let manifest: Manifest =
        serde_json::from_slice(&payload).map_err(|_| "更新清单内容无效".to_string())?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// 清单形状校验：版本号、setup 名称/大小/64 位十六进制 SHA-256/https URL。
fn validate_manifest(m: &Manifest) -> Result<(), String> {
    if parse_version(&m.version).is_none() {
        return Err("更新清单版本号无效".to_string());
    }
    let s = &m.assets.setup;
    if s.name.trim().is_empty()
        || s.size == 0
        || s.size > MAX_SETUP_BYTES
        || s.sha256.len() != 64
        || !s.sha256.chars().all(|c| c.is_ascii_hexdigit())
        || !s.url.starts_with("https://")
    {
        return Err("更新清单 setup 字段无效".to_string());
    }
    Ok(())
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

/// 镜像前缀合法性：必须是 https:// 开头、长度有限、无空白/引号/控制字符，
/// 可含 {url} 占位符或直接作前缀。空串（直连）合法。
pub fn valid_prefix(p: &str) -> bool {
    if p.is_empty() {
        return true;
    }
    if p.len() > 200 || !p.starts_with("https://") {
        return false;
    }
    !p.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | '^' | '|' | '&' | '@'))
}

/// 候选镜像前缀顺序：环境变量 > 上次成功的镜像 > 直连 GitHub > 内置 GH Proxy 列表。
/// 来自页面/localStorage 的 hint 与 env 都要过 valid_prefix（防被引导到任意地址）。
fn candidate_prefixes(hint: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |p: String| {
        if valid_prefix(&p) && !out.iter().any(|x| x == &p) {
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
    let mut errs: Vec<String> = Vec::new();
    for prefix in prefixes {
        let full = url_with_prefix(prefix, url);
        let agent = build_agent(15);
        match agent.get(&full).call() {
            Ok(resp) => {
                let mut buf = Vec::new();
                match resp.into_reader().take(max_bytes + 1).read_to_end(&mut buf) {
                    Ok(_) if (buf.len() as u64) <= max_bytes => return Ok((buf, prefix.clone())),
                    Ok(_) => errs.push("更新清单过大".to_string()),
                    Err(_) => errs.push("读取更新清单失败".to_string()),
                }
            }
            Err(e) => {
                let m = format!("{e}");
                if !errs.contains(&m) {
                    errs.push(m);
                }
            }
        }
    }
    if errs.is_empty() {
        return Err("网络不可用".to_string());
    }
    if errs.len() == 1 {
        Err(errs.remove(0))
    } else {
        let first = errs[0].clone();
        Err(format!("{}（另外 {} 个源也失败）", first, errs.len() - 1))
    }
}

/// 流式计算文件 SHA-256（小写 hex）。文件不存在或读取失败返回 None。
pub fn sha256_file(path: &std::path::Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return None,
        }
    }
    Some(hex_encode(&hasher.finalize()))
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
    let want_sha = setup.sha256.trim().to_ascii_lowercase();
    let dir = update_dir();
    if fs::create_dir_all(&dir).is_err() {
        emit(json!({ "type": "update-error", "manual": manual, "message": "无法创建更新目录" }));
        return;
    }
    let ver_prefix = format!("QingDu-Setup-{}-", manifest.version);
    // 清理旧版本安装包 / 残留 .part / 旧 ps1；同版本且校验通过的安装包直接复用
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            let path = ent.path();
            if !path.is_file() {
                continue;
            }
            if name.ends_with(".part") || name.ends_with(".ps1") {
                let _ = fs::remove_file(&path);
                continue;
            }
            if name.starts_with("QingDu-Setup-") {
                if name.starts_with(&ver_prefix) && name.ends_with(".exe") {
                    let size_ok = fs::metadata(&path).map(|m| m.len() == setup.size).unwrap_or(false);
                    if size_ok && sha256_file(&path).as_deref() == Some(want_sha.as_str()) {
                        emit(json!({ "type": "update-ready", "manual": manual, "version": manifest.version, "path": path.to_string_lossy(), "sha256": want_sha, "mirror": manifest_mirror }));
                        return;
                    }
                }
                let _ = fs::remove_file(&path);
            }
        }
    }
    // 随机文件名，避免可预测路径被预先占位/替换
    let dest = dir.join(format!(
        "{}{}-{}.exe",
        ver_prefix,
        safe_file_name(&setup.name).trim_start_matches(&ver_prefix).trim_end_matches(".exe"),
        nonce()
    ));
    emit(json!({ "type": "update-downloading", "manual": manual, "version": manifest.version }));
    match download_verified(&prefixes, setup, &dest) {
        Ok(prefix) => emit(json!({
            "type": "update-ready",
            "manual": manual,
            "version": manifest.version,
            "path": dest.to_string_lossy(),
            "sha256": want_sha,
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

/// 等本进程退出 →（在 PowerShell 内再次复核 SHA-256）→ 静默安装到同一目录 → 重新启动。
/// 复核不通过时跳过安装、仅重启旧版本。返回 true 表示已派发（调用方应立刻退出）。
pub fn launch_installer(setup: &PathBuf, want_sha: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let pid = std::process::id();
    let setup_s = ps_quote(&setup.to_string_lossy());
    let exe_s = ps_quote(&exe.to_string_lossy());
    let dir_s = ps_quote(&exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let sha_s = ps_quote(&want_sha.trim().to_ascii_lowercase());
    let script = format!(
        r#"$ErrorActionPreference='SilentlyContinue'
$deadline=(Get-Date).AddSeconds(25)
while ((Get-Process -Id {pid} -ErrorAction SilentlyContinue) -and ((Get-Date) -lt $deadline)) {{ Start-Sleep -Milliseconds 150 }}
Start-Sleep -Milliseconds 250
$hash = $null
try {{ $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath '{setup_s}').Hash.ToLower() }} catch {{}}
if ($hash -eq '{sha_s}') {{
  $a = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/CLOSEAPPLICATIONS','/DIR="{dir_s}"')
  $p = Start-Process -FilePath '{setup_s}' -ArgumentList $a -Wait -PassThru
}}
Start-Process -FilePath '{exe_s}'
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#
    );
    let dir = update_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let script_path = dir.join(format!("apply-{}.ps1", nonce()));
    // UTF-8 BOM，保证中文用户名/路径在 PowerShell 5.1 下也能正确解析
    let mut bytes: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(script.as_bytes());
    if fs::write(&script_path, &bytes).is_err() {
        return false;
    }
    use std::process::Command;
    // 用绝对路径调系统 PowerShell，避免被工作目录里的同名 exe 劫持
    let ps_exe = std::env::var_os("SystemRoot")
        .map(|r| PathBuf::from(r).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"))
        .filter(|p| p.exists());
    let mut cmd = match ps_exe {
        Some(p) => Command::new(p),
        None => Command::new("powershell.exe"),
    };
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

/// 本项目 GitHub 页面 URL 白名单（严格校验主机与路径，防 userinfo 绕过与参数注入）。
pub fn valid_project_url(url: &str) -> bool {
    const PREFIX: &str = "https://github.com/lhp9916/qingdu";
    if url.len() > 512 || !url.starts_with(PREFIX) {
        return false;
    }
    // 前缀之后只能是结尾或路径/锚点；不能再接 "&calc"、".evil.com"、 "?" 等
    match url[PREFIX.len()..].chars().next() {
        None => {}
        Some('/') | Some('#') => {}
        _ => return false,
    }
    if url.contains("..") {
        return false;
    }
    !url.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '"' | '\'' | '<' | '>' | '\\' | '^' | '|' | '&' | '@' | '%')
    })
}

/// 一般外链（来自文档里的 http/https 链接）：只允许 http:// 或 https://。
pub fn valid_external_url(url: &str) -> bool {
    if url.is_empty() || url.len() > 2048 {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }
    !url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\'))
}

/// 直接用 ShellExecuteW 让系统打开链接——不经过 cmd.exe，URL 里的 & | ^ 等不会被解释。
#[cfg(windows)]
fn shell_open(url: &str) -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        ) > 32
    }
}

#[cfg(not(windows))]
fn shell_open(_url: &str) -> bool {
    false
}

/// IPC open-url：只允许本项目 GitHub 页面。
pub fn open_in_browser(url: &str) -> bool {
    if !valid_project_url(url) {
        return false;
    }
    shell_open(url)
}

/// 文档外链 / 新窗口请求：只允许 http(s)，用系统浏览器打开。
pub fn open_external(url: &str) -> bool {
    if !valid_external_url(url) {
        return false;
    }
    shell_open(url)
}
