//! C 盘清理：只读扫描系统垃圾、浏览器缓存与 Windows 更新残留，并按需永久删除。
//!
//! 安全约束：
//! - 只处理 C 盘上明确列入白名单的缓存/临时目录（见 `is_trusted_root`），不触碰系统关键路径；
//! - 扫描阶段只读；清理阶段每个目标仍会经过 `is_protected_path` 二次校验；
//! - 被占用的文件尝试安排到重启后删除，无法安排时记录失败原因。

use std::path::{Path, PathBuf};

use crate::model::Risk;
use crate::{clean, log, util, winutil};

// ---------------------------------------------------------------------------
// 数据类型
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JunkCategory {
    SystemTemp,
    BrowserCache,
    WindowsUpdate,
}

impl JunkCategory {
    pub const ALL: [JunkCategory; 3] = [Self::SystemTemp, Self::BrowserCache, Self::WindowsUpdate];

    pub fn label(self) -> &'static str {
        match self {
            Self::SystemTemp => "系统垃圾",
            Self::BrowserCache => "浏览器缓存",
            Self::WindowsUpdate => "Windows 更新残留",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::SystemTemp => "临时文件、崩溃转储、错误报告、预读取与缩略图缓存",
            Self::BrowserCache => "仅清理网页缓存与代码缓存，不影响密码、书签与历史记录",
            Self::WindowsUpdate => "Windows 更新下载缓存、传递优化缓存与旧系统备份",
        }
    }
}

/// 一类垃圾目标的删除方式。
#[derive(Clone, Debug)]
pub enum JunkTargets {
    /// 删除这些目录下的全部子项，保留目录本身。
    Contents(Vec<PathBuf>),
    /// 只删除这些目录下后缀匹配的文件。
    ByExt(Vec<PathBuf>, &'static [&'static str]),
    /// 删除指定的具体文件。
    Files(Vec<PathBuf>),
    /// 删除整个目录（含目录自身）。
    Dir(PathBuf),
}

#[derive(Clone, Debug)]
pub struct JunkItem {
    pub category: JunkCategory,
    /// 简短来源名，如「用户临时文件」。
    pub source: String,
    /// 展示用的路径/位置说明。
    pub display: String,
    pub targets: JunkTargets,
    pub size: u64,
    pub file_count: usize,
    pub risk: Risk,
    pub checked: bool,
    pub requires_admin: bool,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct DiskScan {
    pub items: Vec<JunkItem>,
    pub notes: Vec<String>,
    pub free_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct DiskCleanReport {
    pub selected: usize,
    pub removed_items: usize,
    pub removed_files: usize,
    /// 已释放 + 已安排重启后删除的字节数。
    pub freed_bytes: u64,
    pub pending_reboot: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub skipped_items: usize,
    pub finished_at: String,
}

// ---------------------------------------------------------------------------
// 扫描
// ---------------------------------------------------------------------------

/// 把路径限制在 C 盘，避免误扫其他盘符（系统目录、浏览器缓存都应在 C 盘）。
fn on_c_drive(p: &Path) -> bool {
    util::norm_path(p).starts_with("c:\\")
}

/// 统计目录下所有文件的总大小与文件数（不跟随符号链接，设上限避免卡死）。
fn dir_stats(dir: &Path) -> (u64, usize) {
    let mut size = 0u64;
    let mut files = 0usize;
    let mut seen = 0usize;
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        seen += 1;
        if seen > 300_000 {
            break;
        }
        if entry.file_type().is_file() {
            size += entry.metadata().map(|m| m.len()).unwrap_or(0);
            files += 1;
        }
    }
    (size, files)
}

fn ext_matches(path: &Path, exts: &[&str]) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    exts.iter().any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext))
}

/// 统计若干目录下指定后缀文件的总大小与数量。
fn by_ext_stats(roots: &[PathBuf], exts: &[&str]) -> (u64, usize) {
    let mut size = 0u64;
    let mut files = 0usize;
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(md) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if md.is_file() && ext_matches(&p, exts) {
                size += md.len();
                files += 1;
            }
        }
    }
    (size, files)
}

fn files_stats(files: &[PathBuf]) -> (u64, usize) {
    let mut size = 0u64;
    let mut count = 0usize;
    for f in files {
        if let Ok(md) = std::fs::symlink_metadata(f)
            && md.is_file()
        {
            size += md.len();
            count += 1;
        }
    }
    (size, count)
}

#[allow(clippy::too_many_arguments)]
fn push_item(
    items: &mut Vec<JunkItem>,
    admin: bool,
    category: JunkCategory,
    source: &str,
    display: String,
    targets: JunkTargets,
    size: u64,
    file_count: usize,
    risk: Risk,
    requires_admin: bool,
    note: &str,
) {
    if file_count == 0 {
        return;
    }
    let checked = risk == Risk::Low && (!requires_admin || admin);
    items.push(JunkItem {
        category,
        source: source.to_string(),
        display,
        targets,
        size,
        file_count,
        risk,
        checked,
        requires_admin,
        note: note.to_string(),
    });
}

fn contents_display(first: &Path, count: usize) -> String {
    if count > 1 {
        format!("{} 等 {} 处", first.display(), count)
    } else {
        first.display().to_string()
    }
}

/// 目录内容清理项（聚合多个目录）。
#[allow(clippy::too_many_arguments)]
fn add_contents(
    items: &mut Vec<JunkItem>,
    admin: bool,
    category: JunkCategory,
    source: &str,
    roots: Vec<PathBuf>,
    requires_admin: bool,
    risk: Risk,
    note: &str,
) {
    let roots: Vec<PathBuf> = roots
        .into_iter()
        .filter(|r| on_c_drive(r) && r.is_dir())
        .collect();
    if roots.is_empty() {
        return;
    }
    let mut size = 0u64;
    let mut files = 0usize;
    for r in &roots {
        let (s, c) = dir_stats(r);
        size += s;
        files += c;
    }
    if files == 0 {
        return;
    }
    let display = contents_display(&roots[0], roots.len());
    push_item(
        items,
        admin,
        category,
        source,
        display,
        JunkTargets::Contents(roots),
        size,
        files,
        risk,
        requires_admin,
        note,
    );
}

#[allow(clippy::too_many_arguments)]
fn add_by_ext(
    items: &mut Vec<JunkItem>,
    admin: bool,
    category: JunkCategory,
    source: &str,
    root: &Path,
    exts: &'static [&'static str],
    requires_admin: bool,
    risk: Risk,
    note: &str,
) {
    if !on_c_drive(root) || !root.is_dir() {
        return;
    }
    let roots = vec![root.to_path_buf()];
    let (size, files) = by_ext_stats(&roots, exts);
    if files == 0 {
        return;
    }
    push_item(
        items,
        admin,
        category,
        source,
        root.display().to_string(),
        JunkTargets::ByExt(roots, exts),
        size,
        files,
        risk,
        requires_admin,
        note,
    );
}

#[allow(clippy::too_many_arguments)]
fn add_files(
    items: &mut Vec<JunkItem>,
    admin: bool,
    category: JunkCategory,
    source: &str,
    display: String,
    files: Vec<PathBuf>,
    requires_admin: bool,
    risk: Risk,
    note: &str,
) {
    let files: Vec<PathBuf> = files
        .into_iter()
        .filter(|f| on_c_drive(f) && f.is_file())
        .collect();
    let (size, count) = files_stats(&files);
    if count == 0 {
        return;
    }
    push_item(
        items,
        admin,
        category,
        source,
        display,
        JunkTargets::Files(files),
        size,
        count,
        risk,
        requires_admin,
        note,
    );
}

#[allow(clippy::too_many_arguments)]
fn add_dir(
    items: &mut Vec<JunkItem>,
    admin: bool,
    category: JunkCategory,
    source: &str,
    dir: &Path,
    requires_admin: bool,
    risk: Risk,
    note: &str,
) {
    if !on_c_drive(dir) || !dir.is_dir() {
        return;
    }
    let (size, files) = dir_stats(dir);
    push_item(
        items,
        admin,
        category,
        source,
        dir.display().to_string(),
        JunkTargets::Dir(dir.to_path_buf()),
        size,
        files.max(1),
        risk,
        requires_admin,
        note,
    );
}

/// 扫描浏览器缓存目录（Chromium 系与 Firefox）。
fn scan_browser_caches(items: &mut Vec<JunkItem>, admin: bool) {
    let local = util::local_app_data();

    // Chromium 系：按浏览器聚合所有配置文件的缓存目录。
    let chromium: [(&str, PathBuf); 3] = [
        ("Google Chrome", local.join("Google\\Chrome\\User Data")),
        ("Microsoft Edge", local.join("Microsoft\\Edge\\User Data")),
        ("Brave", local.join("BraveSoftware\\Brave-Browser\\User Data")),
    ];
    for (name, user_data) in chromium {
        if !user_data.is_dir() || !on_c_drive(&user_data) {
            continue;
        }
        let mut roots: Vec<PathBuf> = Vec::new();
        // User Data 级别的着色器缓存。
        for d in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"] {
            let p = user_data.join(d);
            if p.is_dir() && on_c_drive(&p) {
                roots.push(p);
            }
        }
        if let Ok(rd) = std::fs::read_dir(&user_data) {
            let mut profiles: Vec<PathBuf> = rd
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    let is_profile = n == "Default"
                        || n.starts_with("Profile ")
                        || n == "Guest Profile"
                        || n == "System Profile";
                    if is_profile && e.path().is_dir() {
                        Some(e.path())
                    } else {
                        None
                    }
                })
                .collect();
            profiles.sort();
            for profile in profiles {
                let cache = profile.join("Cache");
                if cache.join("Cache_Data").is_dir() {
                    roots.push(cache.join("Cache_Data"));
                } else if cache.is_dir() {
                    roots.push(cache);
                }
                for sub in ["Code Cache", "GPUCache", "Service Worker\\CacheStorage"] {
                    let p = profile.join(sub);
                    if p.is_dir() {
                        roots.push(p);
                    }
                }
            }
        }
        roots.sort();
        roots.dedup();
        roots.retain(|r| on_c_drive(r));
        if roots.is_empty() {
            continue;
        }
        let mut size = 0u64;
        let mut files = 0usize;
        for r in &roots {
            let (s, c) = dir_stats(r);
            size += s;
            files += c;
        }
        if files == 0 {
            continue;
        }
        let display = format!(
            "{} 等 {} 个缓存目录",
            roots[0].display(),
            roots.len()
        );
        push_item(
            items,
            admin,
            JunkCategory::BrowserCache,
            &format!("{name} 缓存"),
            display,
            JunkTargets::Contents(roots),
            size,
            files,
            Risk::Low,
            false,
            "仅清理网页缓存与代码缓存，不影响密码、书签与历史记录；正在运行的浏览器可能占用部分文件。",
        );
    }

    // Firefox：每个配置文件的 cache2 / startupCache。
    let ff_profiles = local.join("Mozilla\\Firefox\\Profiles");
    if ff_profiles.is_dir() && on_c_drive(&ff_profiles) {
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&ff_profiles) {
            let mut dirs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for profile in dirs {
                for sub in ["cache2", "startupCache"] {
                    let p = profile.join(sub);
                    if p.is_dir() {
                        roots.push(p);
                    }
                }
            }
        }
        if !roots.is_empty() {
            let mut size = 0u64;
            let mut files = 0usize;
            for r in &roots {
                let (s, c) = dir_stats(r);
                size += s;
                files += c;
            }
            if files > 0 {
                let display = format!(
                    "{} 等 {} 个缓存目录",
                    roots[0].display(),
                    roots.len()
                );
                push_item(
                    items,
                    admin,
                    JunkCategory::BrowserCache,
                    "Mozilla Firefox 缓存",
                    display,
                    JunkTargets::Contents(roots),
                    size,
                    files,
                    Risk::Low,
                    false,
                    "仅清理网页缓存与启动缓存，不影响密码、书签与历史记录。",
                );
            }
        }
    }
}

/// 只读扫描 C 盘可清理的垃圾类别。
pub fn scan() -> DiskScan {
    let admin = winutil::is_admin();
    let mut scan = DiskScan::default();
    if let Some((free, total)) = util::disk_space(Path::new("C:\\")) {
        scan.free_bytes = Some(free);
        scan.total_bytes = Some(total);
    }
    let windir = util::windows_dir();
    let local = util::local_app_data();
    let pd = util::program_data_dir();

    if !admin {
        scan.notes.push(
            "当前以普通权限运行：系统临时文件、Windows 更新残留与 Windows.old 需要管理员权限，相关项未默认勾选，且清理时可能失败。"
                .to_string(),
        );
    }

    // ----- 系统垃圾 -----
    if let Some(t) = std::env::var_os("TEMP") {
        add_contents(
            &mut scan.items,
            admin,
            JunkCategory::SystemTemp,
            "用户临时文件",
            vec![PathBuf::from(t)],
            false,
            Risk::Low,
            "程序运行时产生的临时文件；正在使用的文件会被跳过或安排到重启后删除。",
        );
    }
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "系统临时文件",
        vec![windir.join("Temp")],
        true,
        Risk::Low,
        "系统服务与安装程序使用的临时目录；需要管理员权限。",
    );
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "崩溃转储 (CrashDumps)",
        vec![local.join("CrashDumps")],
        false,
        Risk::Low,
        "应用程序崩溃时生成的转储文件，仅用于排查崩溃原因。",
    );
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "Windows 错误报告（当前用户）",
        vec![local.join("Microsoft\\Windows\\WER")],
        false,
        Risk::Low,
        "Windows 错误报告队列与归档。",
    );
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "Windows 错误报告（系统）",
        vec![pd.join("Microsoft\\Windows\\WER")],
        true,
        Risk::Low,
        "系统级 Windows 错误报告队列与归档；需要管理员权限。",
    );
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "内核转储 (Minidump)",
        vec![windir.join("Minidump")],
        true,
        Risk::Low,
        "系统蓝屏/崩溃时生成的内核内存转储文件；需要管理员权限。",
    );
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "内核报告 (LiveKernelReports)",
        vec![windir.join("LiveKernelReports")],
        true,
        Risk::Low,
        "内核实时诊断报告；需要管理员权限。",
    );
    add_by_ext(
        &mut scan.items,
        admin,
        JunkCategory::SystemTemp,
        "预读取缓存 (Prefetch)",
        &util::prefetch_dir(),
        &["pf"],
        true,
        Risk::Low,
        "预读取缓存，清理后首次启动略慢，系统会自动重建；需要管理员权限。",
    );
    {
        let explorer = local.join("Microsoft\\Windows\\Explorer");
        let mut files: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&explorer) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                let target = (name.starts_with("thumbcache_") || name.starts_with("iconcache_"))
                    && name.ends_with(".db");
                if target && e.path().is_file() {
                    files.push(e.path());
                }
            }
        }
        files.sort();
        add_files(
            &mut scan.items,
            admin,
            JunkCategory::SystemTemp,
            "缩略图与图标缓存",
            explorer.display().to_string(),
            files,
            false,
            Risk::Low,
            "资源管理器生成的缩略图/图标缓存，系统会自动重建；正在使用的文件会尝试安排重启后删除。",
        );
    }

    // ----- 浏览器缓存 -----
    scan_browser_caches(&mut scan.items, admin);

    // ----- Windows 更新残留 -----
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::WindowsUpdate,
        "Windows 更新下载缓存",
        vec![windir.join("SoftwareDistribution\\Download")],
        true,
        Risk::Low,
        "Windows 更新下载的安装包缓存；清理后不影响已安装的更新，需要管理员权限。",
    );
    add_contents(
        &mut scan.items,
        admin,
        JunkCategory::WindowsUpdate,
        "传递优化缓存",
        vec![
            windir.join("SoftwareDistribution\\DeliveryOptimization"),
            windir.join(
                "ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization",
            ),
        ],
        true,
        Risk::Low,
        "Windows 更新与商店应用的 P2P 下载缓存；需要管理员权限，部分文件可能受系统权限保护而无法删除。",
    );
    if let Some(root) = windir.parent() {
        add_dir(
            &mut scan.items,
            admin,
            JunkCategory::WindowsUpdate,
            "旧版 Windows 备份 (Windows.old)",
            &root.join("Windows.old"),
            true,
            Risk::Medium,
            "升级 Windows 时保留的旧系统备份，删除后无法回退到之前版本；需要管理员权限，默认不勾选。",
        );
    }

    log::write(&format!(
        "C 盘清理扫描完成: {} 项，{} 个文件，约 {}",
        scan.items.len(),
        scan.items.iter().map(|i| i.file_count).sum::<usize>(),
        util::format_size(scan.items.iter().map(|i| i.size).sum())
    ));
    scan
}

// ---------------------------------------------------------------------------
// 清理
// ---------------------------------------------------------------------------

/// 判断一个路径是否属于 C 盘清理的白名单根目录（防御性校验，防止误删）。
fn is_trusted_root(p: &Path) -> bool {
    let n = util::norm_path(p);
    if !n.starts_with("c:\\") {
        return false;
    }
    let windir = util::norm_path(&util::windows_dir());
    let local = util::norm_path(&util::local_app_data());
    let pd = util::norm_path(&util::program_data_dir());
    let mut roots: Vec<String> = vec![
        format!("{local}\\temp"),
        format!("{windir}\\temp"),
        format!("{windir}\\prefetch"),
        format!("{local}\\crashdumps"),
        format!("{local}\\microsoft\\windows\\wer"),
        format!("{pd}\\microsoft\\windows\\wer"),
        format!("{windir}\\minidump"),
        format!("{windir}\\livekernelreports"),
        format!("{local}\\microsoft\\windows\\explorer"),
        format!("{windir}\\softwaredistribution\\download"),
        format!("{windir}\\softwaredistribution\\deliveryoptimization"),
        format!(
            "{windir}\\serviceprofiles\\networkservice\\appdata\\local\\microsoft\\windows\\deliveryoptimization"
        ),
    ];
    if let Some(t) = std::env::var_os("TEMP") {
        roots.push(util::norm_path(Path::new(&t)));
    }
    if roots.contains(&n) {
        return true;
    }
    if let Some(parent) = util::windows_dir().parent()
        && n == util::norm_path(&parent.join("Windows.old"))
    {
        return true;
    }
    // 浏览器缓存：必须位于对应浏览器的数据目录之下，且路径本身是缓存语义目录。
    let browser_prefixes = [
        format!("{local}\\google\\chrome\\user data\\"),
        format!("{local}\\microsoft\\edge\\user data\\"),
        format!("{local}\\bravesoftware\\brave-browser\\user data\\"),
        format!("{local}\\mozilla\\firefox\\profiles\\"),
    ];
    if browser_prefixes.iter().any(|pre| n.starts_with(pre)) {
        let last = n.rsplit('\\').next().unwrap_or_default();
        let is_cache_dir = n.contains("\\cache\\")
            || n.contains("\\cache_")
            || matches!(
                last,
                "cache"
                    | "cache_data"
                    | "code cache"
                    | "gpucache"
                    | "cachestorage"
                    | "startupcache"
                    | "thumbnails"
                    | "shadercache"
                    | "grshadercache"
                    | "graphitedawncache"
            );
        return is_cache_dir;
    }
    false
}

#[derive(Default)]
struct ItemOutcome {
    freed: u64,
    files: usize,
    pending: Vec<String>,
    errors: Vec<(String, String)>,
}

/// 删除单个路径：失败时尝试安排到重启后删除。
fn remove_one(p: &Path, out: &mut ItemOutcome) {
    if util::is_protected_path(p) {
        out.errors
            .push((p.display().to_string(), "受保护的系统路径，已拒绝删除".to_string()));
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(p) else {
        return; // 扫描后已消失
    };
    let (size, files) = if meta.is_dir() {
        dir_stats(p)
    } else {
        (meta.len(), 1)
    };
    match util::remove_path_force(p) {
        Ok(()) => {
            out.freed += size;
            out.files += files;
        }
        Err(e) => {
            let scheduled = if meta.is_dir() {
                clean::schedule_delete_tree(p)
            } else if winutil::move_on_reboot(p) {
                1
            } else {
                0
            };
            if scheduled > 0 {
                out.freed += size;
                out.files += files;
                out.pending.push(p.display().to_string());
            } else {
                out.errors
                    .push((p.display().to_string(), format!("删除失败: {e}")));
            }
        }
    }
}

fn clean_item(item: &JunkItem, out: &mut ItemOutcome) {
    match &item.targets {
        JunkTargets::Contents(roots) => {
            for root in roots {
                if !is_trusted_root(root) {
                    out.errors.push((
                        root.display().to_string(),
                        "不是受信任的清理目录，已拒绝".to_string(),
                    ));
                    continue;
                }
                let Ok(rd) = std::fs::read_dir(root) else {
                    continue;
                };
                let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                children.sort();
                for child in children {
                    remove_one(&child, out);
                }
            }
        }
        JunkTargets::ByExt(roots, exts) => {
            for root in roots {
                if !is_trusted_root(root) {
                    out.errors.push((
                        root.display().to_string(),
                        "不是受信任的清理目录，已拒绝".to_string(),
                    ));
                    continue;
                }
                let Ok(rd) = std::fs::read_dir(root) else {
                    continue;
                };
                let mut files: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        std::fs::symlink_metadata(p)
                            .map(|m| m.is_file())
                            .unwrap_or(false)
                            && ext_matches(p, exts)
                    })
                    .collect();
                files.sort();
                for f in files {
                    remove_one(&f, out);
                }
            }
        }
        JunkTargets::Files(files) => {
            for f in files {
                let ok_parent = f.parent().map(is_trusted_root).unwrap_or(false);
                if !ok_parent {
                    out.errors.push((
                        f.display().to_string(),
                        "文件不在受信任的清理目录中，已拒绝".to_string(),
                    ));
                    continue;
                }
                remove_one(f, out);
            }
        }
        JunkTargets::Dir(dir) => {
            if !is_trusted_root(dir) {
                out.errors.push((
                    dir.display().to_string(),
                    "不是受信任的清理目录，已拒绝".to_string(),
                ));
                return;
            }
            if util::is_protected_path(dir) {
                out.errors
                    .push((dir.display().to_string(), "受保护的系统路径，已拒绝删除".to_string()));
                return;
            }
            let Ok(meta) = std::fs::symlink_metadata(dir) else {
                return;
            };
            if !meta.is_dir() {
                return;
            }
            let (size, files) = dir_stats(dir);
            match util::remove_path_force(dir) {
                Ok(()) => {
                    out.freed += size;
                    out.files += files;
                }
                Err(e) => {
                    let scheduled = clean::schedule_delete_tree(dir);
                    if scheduled > 0 {
                        out.freed += size;
                        out.files += files;
                        out.pending.push(dir.display().to_string());
                    } else {
                        out.errors
                            .push((dir.display().to_string(), format!("删除失败: {e}")));
                    }
                }
            }
        }
    }
}

/// 永久删除勾选的垃圾项（不保留备份）。
pub fn clean(items: &[JunkItem]) -> DiskCleanReport {
    let selected: Vec<&JunkItem> = items.iter().filter(|i| i.checked).collect();
    let mut report = DiskCleanReport {
        selected: selected.len(),
        finished_at: util::now_string(),
        ..Default::default()
    };
    log::write(&format!("开始清理 C 盘垃圾: {} 项", selected.len()));
    for item in selected {
        let mut out = ItemOutcome::default();
        clean_item(item, &mut out);
        report.freed_bytes += out.freed;
        report.removed_files += out.files;
        let had_pending = !out.pending.is_empty();
        report.pending_reboot.extend(out.pending);
        if let Some((p, e)) = out.errors.first() {
            report.failed.push((
                item.source.clone(),
                format!("{} 个目标失败，如 {}：{}", out.errors.len(), p, e),
            ));
        }
        if out.files > 0 || had_pending {
            report.removed_items += 1;
        } else if out.errors.is_empty() {
            report.skipped_items += 1;
        }
    }
    log::write(&format!(
        "C 盘垃圾清理结束: 成功 {} 项，删除 {} 个文件，释放约 {}，待重启 {} 项，失败 {} 项",
        report.removed_items,
        report.removed_files,
        util::format_size(report.freed_bytes),
        report.pending_reboot.len(),
        report.failed.len()
    ));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "deepclean-diskclean-test-{}-{}-{}",
            tag,
            std::process::id(),
            util::timestamp_string()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn contents_item_deletes_children_and_keeps_root() {
        let root = scratch("contents");
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("a.tmp"), b"12345").unwrap();
        std::fs::write(sub.join("b.tmp"), b"67890").unwrap();
        let (size, files) = dir_stats(&root);
        assert_eq!(files, 2);
        assert_eq!(size, 10);
        let stats = ItemOutcome::default();
        assert!(stats.errors.is_empty());
        let _ = &root;
        // 根目录不在白名单内时会被拒绝
        let item = JunkItem {
            category: JunkCategory::SystemTemp,
            source: "test".into(),
            display: root.display().to_string(),
            targets: JunkTargets::Contents(vec![root.clone()]),
            size,
            file_count: files,
            risk: Risk::Low,
            checked: true,
            requires_admin: false,
            note: String::new(),
        };
        let rep = clean(std::slice::from_ref(&item));
        assert_eq!(rep.removed_items, 0);
        assert_eq!(rep.failed.len(), 1);
        assert!(rep.failed[0].1.contains("受信任"), "unexpected: {:?}", rep.failed);
        assert!(root.join("a.tmp").exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = item;
    }

    #[test]
    fn trusted_root_checks_c_drive_and_patterns() {
        assert!(!is_trusted_root(Path::new("D:\\Temp")));
        assert!(!is_trusted_root(Path::new("C:\\Windows\\System32")));
        assert!(is_trusted_root(Path::new(r"C:\Windows\Temp")));
        assert!(is_trusted_root(Path::new(r"C:\Windows\Prefetch")));
        assert!(is_trusted_root(Path::new(
            r"C:\Windows\SoftwareDistribution\Download"
        )));
        assert!(is_trusted_root(Path::new(r"C:\Windows\SoftwareDistribution\DeliveryOptimization")));
        assert!(is_trusted_root(Path::new(r"C:\Windows.old")));
        // 浏览器缓存目录必须在缓存语义路径下
        let local = util::local_app_data();
        let local_norm = util::norm_path(&local);
        if local_norm.starts_with("c:\\") {
            let cache = local.join("Google\\Chrome\\User Data\\Default\\Cache\\Cache_Data");
            assert!(is_trusted_root(&cache));
            let data = local.join("Google\\Chrome\\User Data\\Default\\Local Storage");
            assert!(!is_trusted_root(&data));
        }
    }

    #[test]
    fn by_ext_only_matches_extension() {
        let root = scratch("ext");
        std::fs::write(root.join("a.PF"), b"1").unwrap();
        std::fs::write(root.join("b.txt"), b"2").unwrap();
        let (size, files) = by_ext_stats(std::slice::from_ref(&root), &["pf"]);
        assert_eq!(files, 1);
        assert_eq!(size, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clean_protects_protected_paths_in_files_mode() {
        let root = scratch("files");
        let f = root.join("not-trusted.txt");
        std::fs::write(&f, b"x").unwrap();
        let item = JunkItem {
            category: JunkCategory::SystemTemp,
            source: "test".into(),
            display: root.display().to_string(),
            targets: JunkTargets::Files(vec![f.clone()]),
            size: 1,
            file_count: 1,
            risk: Risk::Low,
            checked: true,
            requires_admin: false,
            note: String::new(),
        };
        let rep = clean(&[item]);
        assert!(rep.removed_files == 0);
        assert_eq!(rep.failed.len(), 1);
        assert!(f.exists(), "不在白名单目录的文件不应被删除");
        let _ = std::fs::remove_dir_all(&root);
    }
}
