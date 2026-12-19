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

/// 清除单个路径的只读属性。Windows 上只读文件会让删除以“拒绝访问”失败。
#[cfg(windows)]
fn clear_readonly_attr(p: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_READONLY, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let attrs = GetFileAttributesW(wide.as_ptr());
        if attrs == INVALID_FILE_ATTRIBUTES {
            return;
        }
        if attrs & FILE_ATTRIBUTE_READONLY != 0 {
            SetFileAttributesW(wide.as_ptr(), attrs & !FILE_ATTRIBUTE_READONLY);
        }
    }
}

#[cfg(not(windows))]
fn clear_readonly_attr(p: &Path) {
    let Ok(md) = std::fs::symlink_metadata(p) else {
        return;
    };
    let mut perms = md.permissions();
    if perms.readonly() {
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        let _ = std::fs::set_permissions(p, perms);
    }
}

/// 递归清除只读属性。
fn clear_readonly(p: &Path) {
    if let Ok(md) = std::fs::symlink_metadata(p)
        && md.is_dir()
        && let Ok(rd) = std::fs::read_dir(p)
    {
        for e in rd.flatten() {
            clear_readonly(&e.path());
        }
    }
    clear_readonly_attr(p);
}

/// 删除目录，遇“拒绝访问”时先清掉只读属性再重试。
pub fn remove_dir_all_force(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(first) => {
            clear_readonly(dir);
            std::fs::remove_dir_all(dir).map_err(|_| first)
        }
    }
}

/// 删除文件，遇“拒绝访问”时先清掉只读属性再重试。
pub fn remove_file_force(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(first) => {
            clear_readonly_attr(file);
            std::fs::remove_file(file).map_err(|_| first)
        }
    }
}

/// 删除文件或目录，自动处理只读属性。
pub fn remove_path_force(p: &Path) -> std::io::Result<()> {
    let md = std::fs::symlink_metadata(p)?;
    if md.is_dir() {
        remove_dir_all_force(p)
    } else {
        remove_file_force(p)
    }
}

/// 逐项递归删除目录树，返回第一个失败项（含路径）。比 std::fs::remove_dir_all 更容易定位问题。
pub fn remove_tree(dir: &Path) -> Result<(), (PathBuf, std::io::Error)> {
    let mut entries: Vec<PathBuf> = Vec::new();
    for e in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .contents_first(true)
        .into_iter()
    {
        match e {
            Ok(en) => entries.push(en.path().to_path_buf()),
            Err(err) => {
                let p = err
                    .path()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| dir.to_path_buf());
                if let Some(io_err) = err.io_error() {
                    return Err((p, std::io::Error::new(io_err.kind(), io_err.to_string())));
                }
                return Err((p, std::io::Error::other("遍历目录失败")));
            }
        }
    }
    for p in entries {
        clear_readonly_attr(&p);
        let is_dir = std::fs::symlink_metadata(&p).map(|m| m.is_dir()).unwrap_or(false);
        let res = if is_dir {
            std::fs::remove_dir(&p)
        } else {
            std::fs::remove_file(&p)
        };
        if let Err(e) = res {
            // 再试一次：有些项只在属性清除后才能删。
            clear_readonly_attr(&p);
            let retry = if is_dir {
                std::fs::remove_dir(&p)
            } else {
                std::fs::remove_file(&p)
            };
            if let Err(e2) = retry {
                return Err((p, if e2.kind() == std::io::ErrorKind::NotFound { e } else { e2 }));
            }
        }
    }
    Ok(())
}

/// 启用当前进程令牌里的指定特权（失败忽略）。
#[cfg(windows)]
fn enable_privilege(name: &str) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut token = std::mem::zeroed();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            return;
        }
        let mut luid = std::mem::zeroed();
        if LookupPrivilegeValueW(std::ptr::null(), wname.as_ptr(), &mut luid) != 0 {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [windows_sys::Win32::Security::LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            AdjustTokenPrivileges(token, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut());
        }
        CloseHandle(token);
    }
}

/// 递归接管目录树所有权并授予 Everyone / Administrators / SYSTEM 完全控制。
/// 用于修复旧版本隔离时从 Program Files 带进来的受限 ACL。
/// 需要管理员权限；否则返回错误但不会影响调用方继续删除。
#[cfg(windows)]
pub fn grant_full_control_tree(root: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
        SE_FILE_OBJECT, SetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::{
        DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, OWNER_SECURITY_INFORMATION, PSID,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    enable_privilege("SeTakeOwnershipPrivilege");
    enable_privilege("SeRestorePrivilege");

    // 构造 DACL：Everyone / Administrators / SYSTEM 完全控制，可继承。
    let sddl = wide("D:(A;OICI;FA;;;WD)(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)");
    let mut sd = std::ptr::null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(format!(
            "构造安全描述符失败: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut present = 0i32;
    let mut dacl = std::ptr::null_mut();
    let mut defaulted = 0i32;
    let dacl_ok = unsafe {
        GetSecurityDescriptorDacl(
            sd,
            &mut present,
            &mut dacl,
            &mut defaulted,
        )
    };
    if dacl_ok == 0 || present == 0 {
        unsafe { LocalFree(sd) };
        return Err("安全描述符缺少 DACL".to_string());
    }
    // 所有者设为 Administrators
    let admins = wide("S-1-5-32-544");
    let mut owner: PSID = std::ptr::null_mut();
    if unsafe { ConvertStringSidToSidW(admins.as_ptr(), &mut owner) } == 0 {
        unsafe { LocalFree(sd) };
        return Err("构造所有者 SID 失败".to_string());
    }

    let mut failed: Option<String> = None;
    // 自顶向下（父目录先拿到完全控制，再处理子项），避免受限子项无法打开。
    for e in walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        let p = e.path().to_path_buf();
        let s = p.to_string_lossy();
        // 长路径加 \\?\ 前缀，避免 API 报路径不存在。
        let full = if s.len() >= 240 && !s.starts_with("\\\\?\\") {
            format!("\\\\?\\{s}")
        } else {
            s.to_string()
        };
        let w: Vec<u16> = std::ffi::OsStr::new(&full)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let e1 = SetNamedSecurityInfoW(
                w.as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            let e2 = SetNamedSecurityInfoW(
                w.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null_mut(),
            );
            if e2 != 0 && failed.is_none() {
                failed = Some(format!(
                    "{} 设置权限失败（{}，owner错误码 {}）",
                    p.display(),
                    e2,
                    e1
                ));
            }
        }
    }
    unsafe {
        LocalFree(sd);
        LocalFree(owner);
    }
    match failed {
        Some(msg) => Err(msg),
        None => Ok(()),
    }
}

#[cfg(not(windows))]
pub fn grant_full_control_tree(root: &Path) -> Result<(), String> {
    let _ = root;
    Ok(())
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
        if u != 0
            && let Some(c) = char::from_u32(u as u32) {
                s.push(c);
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
    if exact.contains(&p) {
        return true;
    }

    // Windows 目录下只允许清理 Prefetch 的 .pf 文件、Windows\Temp 子项、
    // Windows 更新下载缓存与传递优化缓存的子项。
    if p.starts_with(&(windir.clone() + "\\")) {
        let prefetch = format!("{windir}\\prefetch\\");
        if p.starts_with(&prefetch) && p.ends_with(".pf") {
            return false;
        }
        let wtemp = format!("{windir}\\temp\\");
        if p.starts_with(&wtemp) {
            return false;
        }
        let wu_download = format!("{windir}\\softwaredistribution\\download\\");
        if p.starts_with(&wu_download) {
            return false;
        }
        let do_cache = format!("{windir}\\softwaredistribution\\deliveryoptimization\\");
        if p.starts_with(&do_cache) {
            return false;
        }
        let do_cache_net = format!(
            "{windir}\\serviceprofiles\\networkservice\\appdata\\local\\microsoft\\windows\\deliveryoptimization\\"
        );
        if p.starts_with(&do_cache_net) {
            return false;
        }
        return true;
    }
    false
}

/// 查询路径所在磁盘的（可用字节，总字节数）。
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut free = 0u64;
        let mut total = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free,
                &mut total,
                std::ptr::null_mut(),
            )
        };
        if ok != 0 {
            Some((free, total))
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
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

/// 把子进程输出（控制台/ANSI 代码页）转成 UTF-8 字符串。
///
/// 子进程（curl.exe、sc.exe 等）在中文 Windows 上通常按 GBK 写 stderr，
/// 直接 from_utf8_lossy 会把中文变成 `????`；先试 UTF-8，失败则按系统 ANSI 代码页解码。
pub fn decode_console_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    #[cfg(windows)]
    {
        // 先按系统 ANSI 代码页（CP_ACP = 0）解码，不行再试 GBK（简体中文常见）。
        for cp in [0u32, 936u32] {
            if let Some(s) = mb_to_string(cp, bytes)
                && !s.contains('\u{FFFD}')
            {
                return s;
            }
        }
        if let Some(s) = mb_to_string(936, bytes) {
            return s;
        }
    }
    String::from_utf8_lossy(bytes).to_string()
}

#[cfg(windows)]
fn mb_to_string(cp: u32, bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    unsafe {
        let len = MultiByteToWideChar(
            cp,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        );
        if len <= 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        let n = MultiByteToWideChar(
            cp,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            buf.as_mut_ptr(),
            len,
        );
        if n <= 0 {
            return None;
        }
        buf.truncate(n as usize);
        Some(String::from_utf16_lossy(&buf))
    }
}

pub fn open_folder(path: &Path) {
    let _ = command_hidden("explorer.exe").arg(path).spawn();
}

/// 复制单个文件但不沿用源文件的 ACL/只读属性：新建目标文件，继承目标目录的权限。
pub fn copy_file_fresh(from: &Path, to: &Path) -> Result<(), String> {
    let mut r = std::fs::File::open(from)
        .map_err(|e| format!("读取文件失败 {}: {e}", from.display()))?;
    let mut w = std::fs::File::create(to)
        .map_err(|e| format!("创建文件失败 {}: {e}", to.display()))?;
    std::io::copy(&mut r, &mut w).map_err(|e| format!("复制文件失败 {}: {e}", from.display()))?;
    Ok(())
}

/// 递归复制目录内容（跳过符号链接），目标目录已存在时合并。
/// 不用 std::fs::copy：它会连带复制源文件 ACL，导致隔离区里的文件沿用受限权限。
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
            copy_file_fresh(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_console_bytes_handles_utf8_and_acp() {
        assert_eq!(decode_console_bytes(b"plain ascii"), "plain ascii");
        assert_eq!(decode_console_bytes("中文".as_bytes()), "中文");
        // GBK 字节串：“下载失败”
        let gbk = [0xCF, 0xC2, 0xD4, 0xD8, 0xCA, 0xA7, 0xB0, 0xDC];
        #[cfg(windows)]
        {
            // GBK 解码器本身必须正确（不依赖当前系统的 ANSI 代码页）
            assert_eq!(mb_to_string(936, &gbk).as_deref(), Some("下载失败"));
            // 非 UTF-8 字节优先按系统 ANSI 代码页解码（若产生替换字符则回退 GBK）；
            // CI 上是英文 Windows（ACP=1252），结果随代码页变化。
            let acp = unsafe { windows_sys::Win32::Globalization::GetACP() };
            let expected = match mb_to_string(acp as u32, &gbk) {
                Some(s) if !s.contains('\u{FFFD}') => s,
                _ => "下载失败".to_string(),
            };
            assert_eq!(decode_console_bytes(&gbk), expected);
        }
        #[cfg(not(windows))]
        {
            let _ = gbk;
            assert!(decode_console_bytes(&[0xCF, 0xC2]).contains('\u{FFFD}'));
        }
    }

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
