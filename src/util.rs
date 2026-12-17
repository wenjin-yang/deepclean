//! 通用工具：路径、名称匹配、大小格式化、安全防护等。

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::Local;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 软件名/路径匹配时忽略的常见词。
const STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "inc", "llc", "ltd", "gmbh", "corp", "corporation",
    "company", "software", "technologies", "technology", "limited", "version", "edition",
    "professional", "premium", "ultimate", "standard", "setup", "installer", "update",
    "updater", "helper", "service", "application", "app", "x64", "x86", "win64", "win32",
    "bit", "bits", "desktop", "client", "suite",
];

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_duration(d: std::time::Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs} 秒")
    } else {
        format!("{} 分 {:02} 秒", secs / 60, secs % 60)
    }
}

/// 只保留字母、数字和 CJK 字符，并转为小写，用于宽松名称比较。
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 拆分出有意义的名称词元（>=3 字符），过滤常见无意义词。
pub fn tokens(name: &str) -> Vec<String> {
    let mut out: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() >= 3 && !STOP_WORDS.contains(&w.as_str()))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// 从发布者名称提取可用于目录/注册表厂商键匹配的关键词。
pub fn publisher_key(publisher: &str) -> Option<String> {
    let mut norm = normalize(publisher);
    if norm.chars().count() < 4 {
        return None;
    }
    for w in [
        "corporation", "incorporated", "limited", "technologies", "technology",
        "software", "systems", "company", "gmbh", "ltd", "llc", "inc", "corp",
    ] {
        norm = norm.replace(w, "");
    }
    if norm.chars().count() < 4 {
        return None;
    }
    if norm == "microsoft" || norm == "windows" {
        return None;
    }
    Some(norm)
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let mut out = String::new();
    for _ in 0..max_chars {
        match it.next() {
            Some(c) => out.push(c),
            None => return out,
        }
    }
    if it.next().is_some() {
        out.push('…');
    }
    out
}

pub fn sanitize_filename(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    out = out.trim().trim_matches('.').to_string();
    if out.is_empty() {
        out.push_str("item");
    }
    if out.chars().count() > 60 {
        out = truncate(&out, 60);
    }
    out
}

pub fn now_string() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn timestamp_string() -> String {
    Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// 展开 %VAR% 形式的环境变量。
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('%') {
            let var = &after[..j];
            match std::env::var(var) {
                Ok(v) => out.push_str(&v),
                Err(_) => {
                    out.push('%');
                    out.push_str(var);
                    out.push('%');
                }
            }
            rest = &after[j + 1..];
        } else {
            out.push_str(rest);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn env_path(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

pub fn windows_dir() -> PathBuf {
    env_path("WINDIR", "C:\\Windows")
}

pub fn program_files_dirs() -> Vec<PathBuf> {
    let mut v = vec![env_path("ProgramFiles", "C:\\Program Files")];
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        v.push(PathBuf::from(pf86));
    }
    v
}

pub fn program_data_dir() -> PathBuf {
    env_path("ProgramData", "C:\\ProgramData")
}

pub fn local_app_data() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| env_path("LOCALAPPDATA", "C:\\"))
}

pub fn roaming_app_data() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| env_path("APPDATA", "C:\\"))
}

pub fn user_profile() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| env_path("USERPROFILE", "C:\\"))
}

pub fn public_dir() -> PathBuf {
    env_path("PUBLIC", "C:\\Users\\Public")
}

pub fn desktop_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = dirs::desktop_dir() {
        v.push(d);
    }
    v.push(public_dir().join("Desktop"));
    v.sort();
    v.dedup();
    v
}

pub fn document_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = dirs::document_dir() {
        v.push(d);
    }
    v.push(public_dir().join("Documents"));
    v.sort();
    v.dedup();
    v
}

pub fn download_dir() -> Option<PathBuf> {
    dirs::download_dir()
}

pub fn start_menu_dirs() -> Vec<PathBuf> {
    vec![
        program_data_dir().join("Microsoft\\Windows\\Start Menu\\Programs"),
        roaming_app_data().join("Microsoft\\Windows\\Start Menu\\Programs"),
    ]
}

pub fn startup_dirs() -> Vec<PathBuf> {
    vec![
        program_data_dir().join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
        roaming_app_data().join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"),
    ]
}

pub fn temp_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(t) = std::env::var_os("TEMP") {
        v.push(PathBuf::from(t));
    }
    v.push(windows_dir().join("Temp"));
    v.sort();
    v.dedup();
    v
}

pub fn prefetch_dir() -> PathBuf {
    windows_dir().join("Prefetch")
}

pub fn app_root() -> PathBuf {
    local_app_data().join("DeepClean")
}

pub fn quarantine_root() -> PathBuf {
    app_root().join("Quarantine")
}

pub fn log_dir() -> PathBuf {
    app_root().join("logs")
}

pub fn norm_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    s.trim_end_matches('\\').to_lowercase()
}

pub fn norm_str_path(s: &str) -> String {
    s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub fn path_is_within(child: &str, parent: &str) -> bool {
    if parent.is_empty() {
        return false;
    }
    let c = norm_str_path(child);
    let p = norm_str_path(parent);
    c == p || c.starts_with(&(p + "\\"))
}

pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut count = 0usize;
    for entry in walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
        count += 1;
        if count > 300_000 {
            break;
        }
    }
    total
}

/// 读取 .lnk/.url 文件里的可读文本（UTF-16LE + ASCII 双重视图），用于路径匹配。
pub fn read_shortcut_text(path: &Path) -> String {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return String::new(),
    };
    let mut s = String::with_capacity(bytes.len());
    let mut i = 0;
    while i + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if u != 0 {
            if let Some(c) = char::from_u32(u as u32) {
                s.push(c);
            }
        }
        i += 2;
    }
    s.push('\n');
    for &b in &bytes {
        if b.is_ascii_graphic() || b == b' ' {
            s.push(b as char);
        }
    }
    s.to_lowercase()
}

/// 路径是否属于“绝对不允许删除”的系统关键位置。
pub fn is_protected_path(path: &Path) -> bool {
    let p = norm_path(path);
    if p.chars().count() <= 3 {
        return true;
    }
    let windir = norm_path(&windows_dir());
    let program_data = norm_path(&program_data_dir());
    let local = norm_path(&local_app_data());
    let roaming = norm_path(&roaming_app_data());
    let profile = norm_path(&user_profile());
    let public = norm_path(&public_dir());
    let app_root = norm_path(&app_root());

    let mut exact: Vec<String> = vec![
        windir.clone(),
        format!("{windir}\\system32"),
        format!("{windir}\\syswow64"),
        format!("{windir}\\winsxs"),
        format!("{windir}\\installer"),
        format!("{windir}\\temp"),
        format!("{windir}\\prefetch"),
        program_data.clone(),
        local.clone(),
        roaming.clone(),
        format!("{local}\\programs"),
        format!("{local}\\temp"),
        profile.clone(),
        public.clone(),
        format!("{profile}\\appdata"),
        format!("{profile}\\appdata\\local"),
        format!("{profile}\\appdata\\roaming"),
        format!("{profile}\\appdata\\locallow"),
        format!("{profile}\\desktop"),
        format!("{profile}\\documents"),
        format!("{profile}\\downloads"),
        format!("{profile}\\start menu"),
        format!("{program_data}\\microsoft\\windows\\start menu"),
        format!("{program_data}\\microsoft\\windows\\start menu\\programs"),
        format!("{roaming}\\microsoft\\windows\\start menu"),
        format!("{roaming}\\microsoft\\windows\\start menu\\programs"),
        app_root.clone(),
    ];
    for d in program_files_dirs() {
        exact.push(norm_path(&d));
    }
    for d in desktop_dirs() {
        exact.push(norm_path(&d));
    }
    for d in document_dirs() {
        exact.push(norm_path(&d));
    }
    if let Some(d) = download_dir() {
        exact.push(norm_path(&d));
    }
    // C:\Users 与 C:\Users\Public 本身
    if let Some(root) = Path::new(&profile).parent() {
        exact.push(norm_path(root));
    }
    if exact.iter().any(|e| *e == p) {
        return true;
    }

    // Windows 目录下只允许清理 Prefetch 的 .pf 文件，以及 Windows\Temp 下的子项。
    if p.starts_with(&(windir.clone() + "\\")) {
        let prefetch = format!("{windir}\\prefetch\\");
        if p.starts_with(&prefetch) && p.ends_with(".pf") {
            return false;
        }
        let wtemp = format!("{windir}\\temp\\");
        if p.starts_with(&wtemp) {
            return false;
        }
        return true;
    }
    false
}

/// 注册表关键容器保护。hive 为 HKLM/HKCU，path 为 hive 下的路径。
pub fn is_protected_registry(hive: &str, path: &str) -> bool {
    let hive = hive.to_uppercase();
    let p = path
        .trim_matches('\\')
        .replace('/', "\\")
        .to_uppercase();
    if p.is_empty() {
        return true;
    }
    let protected: &[&str] = &[
        "SOFTWARE",
        "SOFTWARE\\MICROSOFT",
        "SOFTWARE\\MICROSOFT\\WINDOWS",
        "SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION",
        "SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\UNINSTALL",
        "SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUN",
        "SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUNONCE",
        "SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\APP PATHS",
        "SOFTWARE\\CLASSES",
        "SOFTWARE\\CLASSES\\CLSID",
        "SOFTWARE\\CLASSES\\INTERFACE",
        "SOFTWARE\\CLASSES\\TYPELIB",
        "SOFTWARE\\CLASSES\\APPID",
        "SOFTWARE\\CLASSES\\WOW6432NODE",
        "SOFTWARE\\POLICIES",
        "SOFTWARE\\CLIENTS",
        "SOFTWARE\\REGISTEREDAPPLICATIONS",
        "SOFTWARE\\WOW6432NODE",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS\\CURRENTVERSION",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\UNINSTALL",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUN",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUNONCE",
        "SOFTWARE\\WOW6432NODE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\APP PATHS",
        "SYSTEM",
        "SYSTEM\\CURRENTCONTROLSET",
        "SYSTEM\\CURRENTCONTROLSET\\SERVICES",
        "SYSTEM\\CURRENTCONTROLSET\\CONTROL",
        "SYSTEM\\CURRENTCONTROLSET\\ENUM",
        "SYSTEM\\CURRENTCONTROLSET\\HARDWARE PROFILES",
    ];
    if !matches!(hive.as_str(), "HKLM" | "HKCU") {
        return true;
    }
    for prot in protected {
        if p == *prot {
            return true;
        }
        // 不允许删除任何受保护路径的祖先键
        if prot.starts_with(&(p.clone() + "\\")) {
            return true;
        }
    }
    false
}

pub fn command_hidden(program: &str) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub fn run_hidden(program: &str, args: &[&str]) -> Result<Output, String> {
    command_hidden(program)
        .args(args)
        .output()
        .map_err(|e| format!("执行 {program} 失败: {e}"))
}

pub fn open_folder(path: &Path) {
    let _ = command_hidden("explorer.exe").arg(path).spawn();
}

/// 递归复制目录内容（跳过符号链接），目标目录已存在时合并。
pub fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {e}", dst.display()))?;
    let rd = std::fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {e}", src.display()))?;
    for entry in rd {
        let entry = entry.map_err(|e| format!("遍历目录失败: {e}"))?;
        let ty = entry.file_type().map_err(|e| format!("读取文件类型失败: {e}"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&from, &to)?;
        } else if ty.is_file() {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("复制文件失败 {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_format() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert!(format_size(5 * 1024 * 1024).contains("MB"));
    }

    #[test]
    fn names() {
        assert_eq!(normalize("Google Chrome (64-bit)"), "googlechrome64bit");
        assert_eq!(publisher_key("Microsoft Corporation"), None);
        assert_eq!(publisher_key("Google LLC").as_deref(), Some("google"));
        assert!(tokens("Google Chrome").contains(&"chrome".to_string()));
    }

    #[test]
    fn env_expansion() {
        assert!(expand_env("%WINDIR%").to_lowercase().contains("windows"));
        assert_eq!(expand_env("no vars"), "no vars");
    }

    #[test]
    fn protected_paths() {
        assert!(is_protected_path(Path::new("C:\\")));
        assert!(is_protected_path(&windows_dir()));
        assert!(is_protected_path(&windows_dir().join("System32")));
        assert!(!is_protected_path(&windows_dir().join("Prefetch\\FOO.EXE-1234.pf")));
        assert!(!is_protected_path(&windows_dir().join("Temp\\SomeApp")));
        assert!(!is_protected_path(&program_files_dirs()[0].join("MyApp")));
        assert!(is_protected_path(&program_files_dirs()[0]));
        assert!(is_protected_path(&app_root()));
    }

    #[test]
    fn protected_registry() {
        assert!(is_protected_registry("HKLM", "SOFTWARE"));
        assert!(is_protected_registry(
            "HKLM",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"
        ));
        assert!(!is_protected_registry(
            "HKLM",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MyApp"
        ));
        assert!(is_protected_registry("HKLM", "SYSTEM\\CurrentControlSet\\Services"));
        assert!(!is_protected_registry(
            "HKLM",
            "SYSTEM\\CurrentControlSet\\Services\\MyAppSvc"
        ));
    }

    #[test]
    fn shortcut_decode() {
        // 模拟 UTF-16LE 内容
        let s = "C:\\Program Files\\Foo\\foo.exe";
        let mut bytes = Vec::new();
        for u in s.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let tmp = std::env::temp_dir().join("deepclean_lnk_test.bin");
        std::fs::write(&tmp, &bytes).unwrap();
        let text = read_shortcut_text(&tmp);
        assert!(text.contains("c:\\program files\\foo\\foo.exe"));
        let _ = std::fs::remove_file(tmp);
    }
}
