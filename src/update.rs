//! 应用自身更新：查询 GitHub Releases、下载新版可执行文件并自我替换重启。
//!
//! 网络请求通过系统自带的 `curl.exe`（Windows 10 1803+ 均内置），不引入额外依赖。

use std::path::{Path, PathBuf};

use crate::util;

/// 更新源仓库（GitHub Releases）。
const REPO: &str = "wenjin-yang/deepclean";

/// 自我更新结果文件名（放在更新临时目录内，重启后由新进程读取）。
const APPLY_RESULT: &str = "apply-result.txt";

#[derive(Clone, Debug)]
pub struct Release {
    /// 版本标签，例如 `v0.1.1`
    pub tag: String,
    /// 去掉 `v` 前缀的版本号，例如 `0.1.1`
    pub version: String,
    /// Release 说明（Markdown 原文）
    pub body: String,
    /// 发布时间（原样字符串）
    pub published_at: String,
    /// 可执行文件下载直链
    pub url: String,
    /// 资产大小（字节，0 表示未知）
    pub size: u64,
    /// 资产 SHA-256（小写十六进制，None 表示服务端未提供）
    pub sha256: Option<String>,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// 解析 `v1.2.3` / `1.2` / `1.2.3-beta` 这样的版本号。
fn parse_version(s: &str) -> Option<[u64; 3]> {
    let core = s.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next().unwrap_or(core);
    let mut out = [0u64; 3];
    for (i, part) in core.split('.').enumerate() {
        if i >= 3 {
            break;
        }
        out[i] = part.parse().ok()?;
    }
    Some(out)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// 更新临时目录：`<系统临时目录>\deepclean-update`。
pub fn update_dir() -> PathBuf {
    std::env::temp_dir().join("deepclean-update")
}

fn result_file() -> PathBuf {
    update_dir().join(APPLY_RESULT)
}

/// 读取上一次自我更新的结果（如果有）并删除该文件。
pub fn take_last_result() -> Option<String> {
    let text = std::fs::read_to_string(result_file()).ok()?;
    let _ = std::fs::remove_file(result_file());
    let text = text.trim_start_matches('\u{feff}').trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// 执行 curl；若因无法联网校验证书吊销状态（CRYPT_E_REVOCATION_OFFLINE）失败，
/// 则加上 `--ssl-no-revoke` 重试一次（内容本身另有 SHA-256 校验把关）。
fn run_curl(args: &[&str]) -> Result<std::process::Output, String> {
    let run = |extra: Option<&str>| -> std::io::Result<std::process::Output> {
        let mut cmd = util::command_hidden("curl.exe");
        cmd.arg("-fsSL");
        if let Some(e) = extra {
            cmd.arg(e);
        }
        cmd.args(args);
        cmd.output()
    };
    let out = run(None).map_err(|e| format!("无法调用系统 curl.exe：{e}"))?;
    if out.status.success() {
        return Ok(out);
    }
    let stderr = util::decode_console_bytes(&out.stderr);
    if needs_no_revoke(&stderr) {
        return run(Some("--ssl-no-revoke")).map_err(|e| format!("无法调用系统 curl.exe：{e}"));
    }
    Ok(out)
}

/// 证书吊销状态无法在线校验（常见于无法访问 CRL/OCSP 的网络）。
fn needs_no_revoke(stderr: &str) -> bool {
    stderr.contains("CRYPT_E_REVOCATION_OFFLINE")
        || stderr.contains("0x80092013")
        || stderr.contains("CRYPT_E_NO_REVOCATION_CHECK")
}

/// 查询最新 Release；`Ok(None)` 表示已是最新版本。
pub fn check_latest() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let out = run_curl(&[
        "--proto",
        "=https",
        "--max-time",
        "20",
        "-H",
        "User-Agent: DeepClean",
        "-H",
        "Accept: application/vnd.github+json",
        &url,
    ])?;
    if !out.status.success() {
        let stderr = util::decode_console_bytes(&out.stderr);
        let stderr = stderr.trim();
        return Err(if stderr.is_empty() {
            format!(
                "请求 GitHub 失败（curl 退出码 {:?}）",
                out.status.code()
            )
        } else {
            format!("请求 GitHub 失败：{stderr}")
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_latest(&text, current_version())
}

/// 解析 GitHub `releases/latest` 的 JSON 响应。
fn parse_latest(text: &str, current: &str) -> Result<Option<Release>, String> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("解析 Release 信息失败：{e}"))?;
    if v.get("tag_name").is_none() {
        let msg = v
            .get("message")
            .and_then(|x| x.as_str())
            .unwrap_or("返回内容中没有版本标签");
        return Err(format!("GitHub 返回错误：{msg}"));
    }
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() {
        return Err("最新 Release 缺少版本号".to_string());
    }

    // 优先取与 tag 同名的安装包，其次取任意 .exe 资产。
    let preferred = format!("deepclean-{tag}.exe").to_lowercase();
    let mut picked: Option<(&serde_json::Value, String)> = None;
    if let Some(assets) = v.get("assets").and_then(|a| a.as_array()) {
        for a in assets {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            let lower = name.to_lowercase();
            if lower.ends_with(".exe") {
                if lower == preferred {
                    picked = Some((a, name.to_string()));
                    break;
                }
                if picked.is_none() {
                    picked = Some((a, name.to_string()));
                }
            }
        }
    }
    let Some((asset, _name)) = picked else {
        return Err(format!("最新发布 {tag} 中没有可用的 exe 安装包"));
    };
    let url = asset
        .get("browser_download_url")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if url.is_empty() {
        return Err("Release 资产缺少下载地址".to_string());
    }
    let size = asset.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
    let sha256 = asset
        .get("digest")
        .and_then(|x| x.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| h.len() == 64)
        .map(|h| h.to_ascii_lowercase());
    let body = v
        .get("body")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let published_at = v
        .get("published_at")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    if !is_newer(&version, current) {
        return Ok(None);
    }
    Ok(Some(Release {
        tag,
        version,
        body,
        published_at,
        url,
        size,
        sha256,
    }))
}

/// 下载新版本可执行文件到临时目录，返回本地路径。
pub fn download(rel: &Release) -> Result<PathBuf, String> {
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let dest = dir.join(format!("deepclean-{}.exe", rel.version));
    let _ = std::fs::remove_file(&dest);
    let dest_str = dest.display().to_string();
    if !rel.url.starts_with("https://") {
        return Err("下载地址不是 HTTPS，已取消更新".to_string());
    }
    let out = run_curl(&[
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-time",
        "300",
        "-H",
        "User-Agent: DeepClean",
        "-o",
        &dest_str,
        &rel.url,
    ])?;
    if !out.status.success() {
        let stderr = util::decode_console_bytes(&out.stderr);
        let stderr = stderr.trim();
        let _ = std::fs::remove_file(&dest);
        return Err(if stderr.is_empty() {
            format!("下载失败（curl 退出码 {:?}）", out.status.code())
        } else {
            format!("下载失败：{stderr}")
        });
    }
    let meta = std::fs::metadata(&dest).map_err(|e| format!("下载文件不存在：{e}"))?;
    let len = meta.len();
    if len < 64 * 1024 {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("下载的文件不完整（仅 {} 字节）", len));
    }
    if rel.size > 0 && len != rel.size {
        let _ = std::fs::remove_file(&dest);
        return Err(format!(
            "下载文件大小不符（期望 {}，实际 {}）",
            util::format_size(rel.size),
            util::format_size(len)
        ));
    }
    let mut head = [0u8; 2];
    {
        use std::io::Read;
        let mut f = std::fs::File::open(&dest).map_err(|e| format!("打开下载文件失败：{e}"))?;
        f.read_exact(&mut head)
            .map_err(|e| format!("读取下载文件失败：{e}"))?;
    }
    if &head != b"MZ" {
        let _ = std::fs::remove_file(&dest);
        return Err("下载的文件不是有效的 Windows 可执行文件".to_string());
    }
    // 校验下载内容的 SHA-256：GitHub Release API 提供 digest 时必验，防传输损坏/被篡改。
    if let Some(expected) = &rel.sha256
        && let Err(msg) = verify_sha256(&dest, expected)
    {
        let _ = std::fs::remove_file(&dest);
        return Err(msg);
    }
    Ok(dest)
}

/// 校验文件的 SHA-256 是否与期望的小写十六进制值一致。
fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    let actual = crate::sha256::file_hex(path).map_err(|e| format!("计算下载文件校验值时失败：{e}"))?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "下载文件校验失败（SHA-256 不匹配，已取消更新；期望 {expected}，实际 {actual}）"
        ))
    }
}

/// 生成自我替换脚本并启动：等当前进程退出 → 覆盖 exe → 重新启动新版本。
pub fn apply_and_restart(new_exe: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;
    let script_path = dir.join("apply-update.ps1");
    let script = format!(
        "$ErrorActionPreference = 'SilentlyContinue'\r\n\
         $src = '{src}'\r\n\
         $dst = '{dst}'\r\n\
         $result = '{result}'\r\n\
         Wait-Process -Id {pid} -Timeout 30\r\n\
         Start-Sleep -Milliseconds 400\r\n\
         $ok = $false\r\n\
         $err = ''\r\n\
         for ($i = 0; $i -lt 80; $i++) {{\r\n\
         \t try {{\r\n\
         \t\t Copy-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop\r\n\
         \t\t $ok = $true\r\n\
         \t\t break\r\n\
         \t }} catch {{\r\n\
         \t\t $err = $_.Exception.Message\r\n\
         \t\t Start-Sleep -Milliseconds 250\r\n\
         \t }}\r\n\
         }}\r\n\
         if ($ok) {{ 'ok' | Out-File -LiteralPath $result -Encoding utf8 }}\r\n\
         else {{ ('fail: ' + $err) | Out-File -LiteralPath $result -Encoding utf8 }}\r\n\
         Start-Process -FilePath $dst\r\n\
         Remove-Item -LiteralPath $src -Force\r\n\
         Remove-Item -LiteralPath $PSCommandPath -Force\r\n",
        src = ps_quote(&new_exe.display().to_string()),
        dst = ps_quote(&exe.display().to_string()),
        result = ps_quote(&result_file().display().to_string()),
        pid = std::process::id(),
    );
    std::fs::write(&script_path, script).map_err(|e| format!("写入更新脚本失败：{e}"))?;
    util::command_hidden("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
            &script_path.display().to_string(),
        ])
        .spawn()
        .map_err(|e| format!("启动更新脚本失败：{e}"))?;
    Ok(())
}

/// PowerShell 单引号字符串转义。
fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.2", "0.1.9"));
        assert!(!is_newer("abc", "0.1.0"));
    }

    #[test]
    fn ps_quoting() {
        assert_eq!(ps_quote("C:\\a'b"), "C:\\a''b");
    }

    #[test]
    fn revocation_offline_detection() {
        let real = "curl: (35) schannel: next InitializeSecurityContext failed: CRYPT_E_REVOCATION_OFFLINE (0x80092013)";
        assert!(needs_no_revoke(real));
        assert!(!needs_no_revoke("curl: (6) Could not resolve host"));
    }

    #[test]
    fn sha256_verification() {
        let path = std::env::temp_dir().join(format!("deepclean-sha-test-{}.bin", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let ok = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(&path, ok).is_ok());
        assert!(verify_sha256(&path, &ok.to_ascii_uppercase()).is_ok());
        let err = verify_sha256(&path, &"0".repeat(64)).unwrap_err();
        assert!(err.contains("SHA-256"), "unexpected: {err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn parse_release_json() {
        let json = r##"{
            "tag_name": "v0.2.0",
            "body": "# 新增\n- 自动更新",
            "published_at": "2026-02-01T00:00:00Z",
            "assets": [
                { "name": "sha256.txt", "size": 64, "browser_download_url": "https://example.com/sha.txt" },
                { "name": "deepclean-v0.2.0.exe", "size": 9700000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD", "browser_download_url": "https://example.com/deepclean-v0.2.0.exe" }
            ]
        }"##;
        let rel = parse_latest(json, "0.1.0").unwrap().unwrap();
        assert_eq!(rel.version, "0.2.0");
        assert_eq!(rel.tag, "v0.2.0");
        assert_eq!(rel.size, 9_700_000);
        assert_eq!(
            rel.sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(rel.url.ends_with("deepclean-v0.2.0.exe"));
        // 已是最新 / 更旧的标签都不提示
        assert!(parse_latest(json, "0.2.0").unwrap().is_none());
        assert!(parse_latest(json, "0.3.0").unwrap().is_none());
    }

    #[test]
    fn parse_release_errors() {
        // 仓库无 Release 时 GitHub 返回 message
        let no_release = r#"{"message":"Not Found","documentation_url":"https://docs.github.com"}"#;
        assert!(parse_latest(no_release, "0.1.0").is_err());
        // 有 Release 但没有 exe 资产
        let no_asset = r#"{"tag_name":"v9.9.9","assets":[{"name":"notes.txt","size":10,"browser_download_url":"https://example.com/n.txt"}]}"#;
        let err = parse_latest(no_asset, "0.1.0").unwrap_err();
        assert!(err.contains("exe"), "unexpected: {err}");
        // 非 JSON
        assert!(parse_latest("<html>oops</html>", "0.1.0").is_err());
    }
}
