//! 卸载命令解析与执行。

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model::InstalledApp;
use crate::util;

#[derive(Clone, Debug)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

impl Launch {
    /// 卸载程序是否已经不存在（软件目录被手动删掉、安装路径失效等）。
    ///
    /// 只对绝对路径做判断；`msiexec` 这类靠系统 PATH 解析的命令不在此列。
    pub fn program_missing(&self) -> bool {
        let p = std::path::Path::new(&self.program);
        p.is_absolute() && !p.exists()
    }

    pub fn display(&self) -> String {
        let mut s = quote_if_needed(&self.program);
        for a in &self.args {
            s.push(' ');
            s.push_str(&quote_if_needed(a));
        }
        s
    }
}

fn quote_if_needed(s: &str) -> String {
    if s.contains(' ') || s.contains('\t') {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

/// 构造卸载命令。silent=true 时优先使用 QuietUninstallString / msiexec 静默参数。
pub fn build(app: &InstalledApp, silent: bool) -> Option<Launch> {
    // 1) MSI：统一用 msiexec /x {GUID}
    if let Some(guid) = &app.product_code {
        return Some(msi_launch(guid, silent));
    }

    let raw = if silent && !app.quiet_uninstall_string.trim().is_empty() {
        app.quiet_uninstall_string.trim()
    } else {
        app.uninstall_string.trim()
    };
    if raw.is_empty() {
        return None;
    }

    // 2) UninstallString 本身是 msiexec
    if raw.to_lowercase().contains("msiexec")
        && let Some(guid) = extract_msi_guid(raw) {
            return Some(msi_launch(&guid, silent));
        }

    // 3) 普通卸载程序
    let (program, args) = parse_command(raw)?;
    Some(Launch { program, args })
}

fn msi_launch(guid: &str, silent: bool) -> Launch {
    let mut args = vec!["/x".to_string(), guid.to_string(), "/norestart".to_string()];
    if silent {
        args.push("/qn".to_string());
    }
    Launch {
        program: "msiexec.exe".to_string(),
        args,
    }
}

pub fn is_guid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 38 || b[0] != b'{' || b[37] != b'}' {
        return false;
    }
    for (i, c) in b.iter().enumerate().take(37).skip(1) {
        if [9, 14, 19, 24].contains(&i) {
            if *c != b'-' {
                return false;
            }
        } else if !c.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// 从字符串中提取第一个形如 {GUID} 的 MSI 产品码。
pub fn extract_msi_guid(s: &str) -> Option<String> {
    let mut from = 0;
    while let Some(off) = s[from..].find('{') {
        let start = from + off;
        let end = start + 38;
        if end <= s.len() && s.is_char_boundary(end) {
            let candidate = &s[start..end];
            if is_guid(candidate) {
                return Some(candidate.to_string());
            }
        }
        from = start + 1;
        if from >= s.len() {
            break;
        }
    }
    None
}

/// 解析 UninstallString，正确拆分带空格的可执行路径与参数。
pub fn parse_command(cmdline: &str) -> Option<(String, Vec<String>)> {
    let s = cmdline.trim();
    if s.is_empty() {
        return None;
    }
    let (program, rest) = if let Some(stripped) = s.strip_prefix('"') {
        let end = stripped.find('"')?;
        (stripped[..end].to_string(), &stripped[end + 1..])
    } else {
        let lower = s.to_lowercase();
        if let Some(pos) = lower.find(".exe") {
            let end = pos + 4;
            (s[..end].trim().to_string(), &s[end..])
        } else if let Some(pos) = s.find(char::is_whitespace) {
            (s[..pos].to_string(), &s[pos..])
        } else {
            (s.to_string(), "")
        }
    };
    if program.is_empty() {
        return None;
    }
    Some((program, split_args(rest)))
}

/// 类 Windows 命令行参数拆分（支持引号）。
pub fn split_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '\\' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    cur.push('\\');
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

const GENERIC_EXES: &[&str] = &[
    "update.exe",
    "updater.exe",
    "setup.exe",
    "install.exe",
    "uninstall.exe",
    "uninst.exe",
    "helper.exe",
    "launcher.exe",
    "crashpad_handler.exe",
    "crashreporter.exe",
    "crashreportclient.exe",
    "node.exe",
    "python.exe",
    "java.exe",
    "rundll32.exe",
    "msiexec.exe",
    "cmd.exe",
    "powershell.exe",
    "conhost.exe",
];

fn is_generic_exe(name: &str) -> bool {
    GENERIC_EXES.contains(&name)
}

/// 推断软件的主程序 exe 文件名（小写、含 .exe），用于进程/快捷方式匹配。
pub fn app_exe_stems(app: &InstalledApp) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push_path = |raw: &str| {
        let p = raw.trim().trim_matches('"');
        if p.is_empty() {
            return;
        }
        let path = Path::new(p);
        if let Some(name) = path.file_name() {
            let n = name.to_string_lossy().to_lowercase();
            if n.ends_with(".exe") && !is_generic_exe(&n) {
                out.push(n);
            }
        }
    };

    // DisplayIcon: "C:\App\app.exe,0"
    let icon = app.display_icon.split(',').next().unwrap_or("");
    push_path(icon);
    if let Some((prog, _)) = parse_command(&app.uninstall_string) {
        push_path(&prog);
    }
    if let Some((prog, _)) = parse_command(&app.quiet_uninstall_string) {
        push_path(&prog);
    }
    if !app.install_location.is_empty()
        && let Ok(rd) = std::fs::read_dir(&app.install_location) {
            for e in rd.flatten().take(60) {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n.ends_with(".exe") && !is_generic_exe(&n) {
                    out.push(n);
                }
            }
        }
    out.sort();
    out.dedup();
    out
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    pub exe: String,
}

/// 查找与该软件相关的正在运行的进程。
pub fn related_processes(app: &InstalledApp) -> Vec<ProcInfo> {
    let install_norm = util::norm_str_path(&app.install_location);
    let stems = app_exe_stems(app);
    let windir = util::norm_path(&util::windows_dir());
    let self_pid = std::process::id();

    let Ok(mut sys) = sysinfo::System::new() else {
        return Vec::new();
    };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);

    let mut out = Vec::new();
    for (pid, p) in sys.processes() {
        let pid = pid.as_u32();
        if pid == self_pid || pid <= 4 {
            continue;
        }
        let name = p.name().to_string_lossy().to_lowercase();
        let exe_path = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        let exe_norm = util::norm_str_path(&exe_path);
        let in_install = !install_norm.is_empty() && util::path_is_within(&exe_norm, &install_norm);
        let in_windows = exe_norm.starts_with(&(windir.clone() + "\\"));
        let name_match = !in_windows && stems.contains(&name);
        if in_install || name_match {
            out.push(ProcInfo {
                pid,
                name,
                exe: exe_path,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.pid.cmp(&b.pid)));
    out
}

pub fn kill_pids(pids: &[u32]) {
    for pid in pids {
        let ps = pid.to_string();
        let _ = util::run_hidden("taskkill.exe", &["/F", "/T", "/PID", &ps]);
    }
}

/// 启动卸载程序并等待退出（含其派生的子进程），返回退出码。
pub fn launch_and_wait(
    launch: &Launch,
    app: &InstalledApp,
    skip: &AtomicBool,
    log: &mut dyn FnMut(String),
) -> Result<i32, String> {
    log(format!("执行卸载命令: {}", launch.display()));

    let mut cmd = Command::new(&launch.program);
    cmd.args(&launch.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动卸载程序失败（{}）: {e}", launch.program))?;
    let child_pid = child.id();
    log(format!("卸载程序已启动 (PID {child_pid})，等待其完成…"));

    let status = child
        .wait()
        .map_err(|e| format!("等待卸载程序结束时出错: {e}"))?;
    let code = status.code().unwrap_or(-1);
    log(format!("卸载程序已退出，退出码 {code}"));

    // 某些卸载器会复制到临时目录再运行，主进程退出后子进程仍在工作。
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if skip.load(Ordering::Relaxed) {
            log("用户选择跳过等待子进程".to_string());
            break;
        }
        let remaining: Vec<ProcInfo> = related_processes(app)
            .into_iter()
            .filter(|p| p.pid != child_pid)
            .collect();
        if remaining.is_empty() {
            break;
        }
        if Instant::now() >= deadline {
            log(format!(
                "等待子进程超时，仍有 {} 个相关进程运行",
                remaining.len()
            ));
            break;
        }
        std::thread::sleep(Duration::from_millis(600));
    }

    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_quoted() {
        let (p, a) = parse_command(r#""C:\Program Files\Foo\uninstall.exe" /S /quiet"#).unwrap();
        assert_eq!(p, r"C:\Program Files\Foo\uninstall.exe");
        assert_eq!(a, vec!["/S", "/quiet"]);
    }

    #[test]
    fn parse_unquoted_with_spaces() {
        let (p, a) = parse_command(r"C:\Program Files (x86)\Bar\uninst.exe /S").unwrap();
        assert_eq!(p, r"C:\Program Files (x86)\Bar\uninst.exe");
        assert_eq!(a, vec!["/S"]);
    }

    #[test]
    fn parse_no_args() {
        let (p, a) = parse_command(r#""C:\Foo\bar.exe""#).unwrap();
        assert_eq!(p, r"C:\Foo\bar.exe");
        assert!(a.is_empty());
    }

    #[test]
    fn msi_guid() {
        let g = extract_msi_guid("MsiExec.exe /I{12345678-ABCD-EF01-2345-6789ABCDEF01}").unwrap();
        assert_eq!(g, "{12345678-ABCD-EF01-2345-6789ABCDEF01}");
        assert!(extract_msi_guid("MsiExec.exe /I{bad}").is_none());
        assert!(is_guid(&g));
    }

    #[test]
    fn split_quoted_args() {
        let args = split_args(r#"/S "/dir=C:\Program Files\Foo" /x"#);
        assert_eq!(args, vec!["/S", r"/dir=C:\Program Files\Foo", "/x"]);
    }
}
