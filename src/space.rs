//! 磁盘空间分析：枚举所有固定磁盘，并按目录统计各子项的占用空间（只读）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::log;

/// 固定磁盘信息。
#[derive(Clone, Debug)]
pub struct DriveInfo {
    /// 盘符，如 `C:`。
    pub letter: String,
    /// 根路径，如 `C:\`。
    pub root: PathBuf,
    /// 卷标（可能为空）。
    pub label: String,
    pub free: u64,
    pub total: u64,
}

impl DriveInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }
}

/// 目录下的一个子项（文件、目录或聚合的“其他”）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpaceEntry {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub file_count: usize,
    pub is_dir: bool,
    /// 为 true 时表示把尾部的多个小项聚合后的“其他 N 项”，不可进入。
    pub is_aggregate: bool,
}

/// 单个目录的占用扫描结果。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DirScan {
    pub path: PathBuf,
    pub total_size: u64,
    pub total_files: usize,
    /// 占用最大的若干子项（降序），末尾可能附带一个聚合“其他”项。
    pub entries: Vec<SpaceEntry>,
    /// 无法读取（无权限等）的子项数量。
    pub denied: usize,
}

/// 每个目录最多展示的子项数量，其余聚合为“其他 N 项”。
pub const MAX_ENTRIES: usize = 24;

/// 一次目录扫描的完整结果：主结果 + 可预先写入缓存的子目录预览。
#[derive(Clone, Debug, Default)]
pub struct ScanOutcome {
    pub scan: DirScan,
    /// 直接子目录的占用概览（已算好，点击进入时可立即命中山缓存）。
    pub preview: Vec<DirScan>,
    /// 扫描是否因取消而提前结束（此时结果不完整）。
    pub cancelled: bool,
}

/// 扫描过程中的增量更新（用于界面展示进度与逐步冒出的结果）。
#[derive(Clone, Debug)]
pub enum ScanUpdate {
    /// 一个顶层子项统计完成（大小已最终确定）。
    TopDone(SpaceEntry),
    /// 定期上报的累计进度。
    Progress {
        files: usize,
        bytes: u64,
        dirs: usize,
    },
}

/// 持久化的磁盘扫描缓存（用于下次打开「磁盘空间」时秒开）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedScan {
    pub saved_at: String,
    pub scan: DirScan,
}

fn cache_file(letter: &str) -> PathBuf {
    let key = letter.trim_end_matches(':').to_lowercase();
    crate::util::app_root()
        .join("cache")
        .join("space")
        .join(format!("{key}.json"))
}

/// 读取某个盘符上次扫描的缓存结果。
pub fn load_cached(letter: &str) -> Option<CachedScan> {
    let text = std::fs::read_to_string(cache_file(letter)).ok()?;
    serde_json::from_str(&text).ok()
}

/// 保存某个盘符的扫描结果（同目录临时文件 + 原子替换）。
pub fn save_cached(letter: &str, scan: &DirScan) {
    let target = cache_file(letter);
    let Some(dir) = target.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let data = CachedScan {
        saved_at: crate::util::now_string(),
        scan: scan.clone(),
    };
    let Ok(text) = serde_json::to_string(&data) else {
        return;
    };
    let tmp = target.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// 从路径提取盘符（`C:\...` → `Some("C:")`）。
pub fn drive_letter_of(path: &Path) -> Option<String> {
    let comp = path.components().next()?;
    match comp {
        std::path::Component::Prefix(p) => {
            let s = p.as_os_str().to_string_lossy();
            let trimmed = s.trim_end_matches('\\');
            if trimmed.len() == 2 && trimmed.ends_with(':') {
                Some(trimmed.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 目录枚举得到的原始条目（不访问条目内容，仅元数据）。
#[derive(Clone, Debug)]
struct RawEntry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    /// 符号链接 / 目录联接点 / 挂载点 / 云占位等重解析点：跳过以免重复统计与跨盘遍历。
    is_reparse: bool,
    size: u64,
}

/// 快速枚举一个目录的直接子项。
#[cfg(windows)]
fn read_dir_fast(dir: &Path) -> std::io::Result<Vec<RawEntry>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        WIN32_FIND_DATAW,
    };
    // 用 FindFirstFileExW + FIND_FIRST_EX_LARGE_FETCH 批量读取目录项，
    // 比 std::fs::read_dir 少大量 FindNextFile 系统调用，且大小/属性直接随条目返回。
    let mut pattern: Vec<u16> = dir.as_os_str().encode_wide().collect();
    if !pattern.ends_with(&[b'\\' as u16]) && !pattern.ends_with(&[b'/' as u16]) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);

    let mut data: WIN32_FIND_DATAW = unsafe {
        // SAFETY: WIN32_FIND_DATAW 是 POD 结构，全零为合法初值。
        std::mem::zeroed()
    };
    let handle = unsafe {
        // SAFETY: pattern 以 NUL 结尾；data 为有效可写缓冲区。
        FindFirstFileExW(
            pattern.as_ptr(),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        let err = std::io::Error::last_os_error();
        // 空目录（通配符匹配不到任何文件）按空列表处理。
        if err.raw_os_error() == Some(2) {
            return Ok(Vec::new());
        }
        return Err(err);
    }
    let mut out: Vec<RawEntry> = Vec::new();
    loop {
        let end = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = String::from_utf16_lossy(&data.cFileName[..end]);
        if name != "." && name != ".." {
            let attrs = data.dwFileAttributes;
            let is_dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
            let is_reparse = attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0;
            let size = if is_dir {
                0
            } else {
                ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64
            };
            let path = dir.join(&name);
            out.push(RawEntry {
                name,
                path,
                is_dir,
                is_reparse,
                size,
            });
        }
        let ok = unsafe {
            // SAFETY: handle 有效，data 为有效可写缓冲区。
            FindNextFileW(handle, &raw mut data)
        };
        if ok == 0 {
            break;
        }
    }
    unsafe {
        // SAFETY: handle 来自 FindFirstFileExW 且尚未关闭。
        FindClose(handle);
    }
    Ok(out)
}

#[cfg(not(windows))]
fn read_dir_fast(dir: &Path) -> std::io::Result<Vec<RawEntry>> {
    let mut out = Vec::new();
    let rd = std::fs::read_dir(dir)?;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().to_string();
        let size = if ft.is_dir() {
            0
        } else {
            e.metadata().map(|m| m.len()).unwrap_or(0)
        };
        out.push(RawEntry {
            name,
            path: e.path(),
            is_dir: ft.is_dir(),
            is_reparse: ft.is_symlink(),
            size,
        });
    }
    Ok(out)
}

/// 顶层子目录的累计结果（用于生成主目录条目 + 其直接子项预览）。
struct TopAcc {
    name: String,
    path: PathBuf,
    size: u64,
    files: usize,
    denied: usize,
    /// 尚未完成的任务数（含自身、各级子目录与正在处理中的）。
    pending: usize,
    /// 是否已上报完成。
    done: bool,
    /// 该目录下直接存放的文件（供预览展示）。
    direct_files: Vec<SpaceEntry>,
    /// 该目录的直接子目录累计。
    children: Vec<ChildAcc>,
}

/// 二级子目录的累计结果。
struct ChildAcc {
    name: String,
    path: PathBuf,
    size: u64,
    files: usize,
    denied: usize,
}

/// 并发遍历任务：遍历 `path` 目录下的所有条目。
struct Task {
    path: PathBuf,
    /// 所属顶层子目录的下标。
    top: usize,
    /// 所属二级子目录的下标（顶层任务为 None）。
    child: Option<usize>,
    /// 是否为顶层子目录任务（需要为其直接子目录建立 ChildAcc）。
    top_level: bool,
}

struct ScanState {
    queue: Vec<Task>,
    tops: Vec<TopAcc>,
    /// 正在处理任务的线程数（用于等待/退出判定）。
    active: usize,
    /// 已处理的目录任务数（进度展示用）。
    dirs_done: usize,
}

/// 线程池共享上下文。
struct PoolCtx<'a> {
    state: Mutex<ScanState>,
    cv: Condvar,
    on_update: &'a (dyn Fn(ScanUpdate) + Sync),
    cancel: &'a AtomicBool,
}

/// 整理排序并截断为最多 `MAX_ENTRIES` 项（尾部聚合为“其他 N 项”）。
fn finish_scan(
    dir: &Path,
    total_size: u64,
    total_files: usize,
    denied: usize,
    mut all: Vec<SpaceEntry>,
) -> DirScan {
    all.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    if all.len() > MAX_ENTRIES {
        let hidden = all.len() - MAX_ENTRIES;
        let rest = &all[MAX_ENTRIES..];
        let rest_size: u64 = rest.iter().map(|e| e.size).sum();
        let rest_files: usize = rest.iter().map(|e| e.file_count).sum();
        all.truncate(MAX_ENTRIES);
        all.push(SpaceEntry {
            name: format!("其他 {hidden} 项"),
            path: dir.to_path_buf(),
            size: rest_size,
            file_count: rest_files,
            is_dir: false,
            is_aggregate: true,
        });
    }
    DirScan {
        path: dir.to_path_buf(),
        total_size,
        total_files,
        entries: all,
        denied,
    }
}

/// 把一个目录的枚举结果并入全局统计，并把子目录加入任务队列。
/// 返回本次处理后刚好完成的顶层子项条目。
fn merge_task(
    state: &mut ScanState,
    task: Task,
    read: std::io::Result<Vec<RawEntry>>,
) -> Vec<SpaceEntry> {
    let ScanState {
        queue,
        tops,
        dirs_done,
        ..
    } = state;
    *dirs_done += 1;
    let top = &mut tops[task.top];
    match read {
        Err(_) => {
            top.denied += 1;
            if let Some(ci) = task.child {
                top.children[ci].denied += 1;
            }
        }
        Ok(entries) => {
            let mut new_tasks: Vec<Task> = Vec::new();
            for ent in entries {
                if ent.is_reparse {
                    continue;
                }
                if ent.is_dir {
                    let child_idx = if task.top_level {
                        let idx = top.children.len();
                        top.children.push(ChildAcc {
                            name: ent.name,
                            path: ent.path.clone(),
                            size: 0,
                            files: 0,
                            denied: 0,
                        });
                        Some(idx)
                    } else {
                        task.child
                    };
                    // 所有层级的子目录都计入所属顶层子项的待完成任务数。
                    top.pending += 1;
                    new_tasks.push(Task {
                        path: ent.path,
                        top: task.top,
                        child: child_idx,
                        top_level: false,
                    });
                } else {
                    top.size += ent.size;
                    top.files += 1;
                    if task.top_level {
                        top.direct_files.push(SpaceEntry {
                            name: ent.name,
                            path: ent.path,
                            size: ent.size,
                            file_count: 1,
                            is_dir: false,
                            is_aggregate: false,
                        });
                    } else if let Some(ci) = task.child {
                        let c = &mut top.children[ci];
                        c.size += ent.size;
                        c.files += 1;
                    }
                }
            }
            queue.extend(new_tasks);
        }
    }
    top.pending = top.pending.saturating_sub(1);
    let mut done = Vec::new();
    if top.pending == 0 && !top.done {
        top.done = true;
        done.push(SpaceEntry {
            name: top.name.clone(),
            path: top.path.clone(),
            size: top.size,
            file_count: top.files,
            is_dir: true,
            is_aggregate: false,
        });
    }
    done
}

/// 工作线程循环：从共享队列领取任务，队列暂时为空但仍有线程在工作时等待条件变量。
fn worker_loop(ctx: &PoolCtx) {
    let mut last_emit = Instant::now();
    loop {
        if ctx.cancel.load(Ordering::Relaxed) {
            return;
        }
        let task = {
            let mut g = ctx.state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if ctx.cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(t) = g.queue.pop() {
                    g.active += 1;
                    break t;
                }
                if g.active == 0 {
                    ctx.cv.notify_all();
                    return;
                }
                let (ng, _) = ctx
                    .cv
                    .wait_timeout(g, Duration::from_millis(50))
                    .unwrap_or_else(|e| e.into_inner());
                g = ng;
            }
        };
        // 枚举目录时不持有锁。
        let read = read_dir_fast(&task.path);
        let (done, progress) = {
            let mut g = ctx.state.lock().unwrap_or_else(|e| e.into_inner());
            let done = merge_task(&mut g, task, read);
            g.active -= 1;
            let progress = if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                Some(ScanUpdate::Progress {
                    files: g.tops.iter().map(|t| t.files).sum(),
                    bytes: g.tops.iter().map(|t| t.size).sum(),
                    dirs: g.dirs_done,
                })
            } else {
                None
            };
            ctx.cv.notify_all();
            (done, progress)
        };
        for entry in done {
            (ctx.on_update)(ScanUpdate::TopDone(entry));
        }
        if let Some(p) = progress {
            (ctx.on_update)(p);
        }
    }
}

/// 扫描目录并返回子目录预览（用于缓存，使点击进入下一级秒开）。
#[cfg(test)]
pub fn scan_dir_deep(dir: &Path) -> ScanOutcome {
    scan_dir_deep_with(dir, &AtomicBool::new(false), &|_| {})
}

/// 带进度回调与取消标记的扫描：
/// 整个目录树由共享队列 + 多线程池协同遍历，任何层级的子目录完成后都会
/// 把结果分别累计到顶层条目与二级预览；因此像 `Users` / `Windows` 这类
/// 单个超大子树也能被所有线程共同分摊。
pub fn scan_dir_deep_with(
    dir: &Path,
    cancel: &AtomicBool,
    on_update: &(dyn Fn(ScanUpdate) + Sync),
) -> ScanOutcome {
    let rd = match read_dir_fast(dir) {
        Ok(rd) => rd,
        Err(_) => {
            return ScanOutcome {
                scan: DirScan {
                    path: dir.to_path_buf(),
                    denied: 1,
                    ..Default::default()
                },
                preview: Vec::new(),
                cancelled: false,
            };
        }
    };
    let mut all_files: Vec<SpaceEntry> = Vec::new();
    let mut tops: Vec<TopAcc> = Vec::new();
    let mut queue: Vec<Task> = Vec::new();
    for ent in rd {
        if ent.is_reparse {
            continue;
        }
        if ent.is_dir {
            let idx = tops.len();
            tops.push(TopAcc {
                name: ent.name,
                path: ent.path.clone(),
                size: 0,
                files: 0,
                denied: 0,
                pending: 1,
                done: false,
                direct_files: Vec::new(),
                children: Vec::new(),
            });
            queue.push(Task {
                path: ent.path,
                top: idx,
                child: None,
                top_level: true,
            });
        } else {
            let entry = SpaceEntry {
                name: ent.name,
                path: ent.path,
                size: ent.size,
                file_count: 1,
                is_dir: false,
                is_aggregate: false,
            };
            // 当前目录的直接文件立即可见（大小已确定）。
            (on_update)(ScanUpdate::TopDone(entry.clone()));
            all_files.push(entry);
        }
    }

    let ctx = PoolCtx {
        state: Mutex::new(ScanState {
            queue,
            tops,
            active: 0,
            dirs_done: 0,
        }),
        cv: Condvar::new(),
        on_update,
        cancel,
    };
    let workers = std::env::var("DEEPCLEAN_SPACE_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(1, 12)
        });
    let queue_empty = ctx.state.lock().map(|g| g.queue.is_empty()).unwrap_or(true);
    if workers <= 1 || queue_empty {
        // 单线程：直接在主线程跑完队列。
        worker_loop(&ctx);
    } else {
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let ctx_ref = &ctx;
                scope.spawn(move || worker_loop(ctx_ref));
            }
        });
    }
    let ScanState { tops, .. } = ctx.state.into_inner().unwrap_or_else(|e| e.into_inner());

    let mut all = all_files;
    let mut preview = Vec::with_capacity(tops.len());
    for top in tops {
        let TopAcc {
            name,
            path,
            size,
            files,
            denied,
            pending: _,
            done: _,
            direct_files,
            children,
        } = top;
        let mut entries = direct_files;
        for c in children {
            entries.push(SpaceEntry {
                name: c.name,
                path: c.path,
                size: c.size,
                file_count: c.files,
                is_dir: true,
                is_aggregate: false,
            });
        }
        preview.push(finish_scan(&path, size, files, denied, entries));
        all.push(SpaceEntry {
            name,
            path,
            size,
            file_count: files,
            is_dir: true,
            is_aggregate: false,
        });
    }
    let total_size: u64 = all.iter().filter(|e| !e.is_aggregate).map(|e| e.size).sum();
    let total_files: usize = all.iter().map(|e| e.file_count).sum();
    let scan = finish_scan(dir, total_size, total_files, 0, all);
    ScanOutcome {
        scan,
        preview,
        cancelled: cancel.load(Ordering::Relaxed),
    }
}

/// 扫描一个目录的直接子项占用（只取主结果，丢弃预览）。
#[cfg(test)]
pub fn scan_dir(dir: &Path) -> DirScan {
    scan_dir_deep(dir).scan
}

/// 枚举所有固定磁盘（带可用/总容量）。
pub fn drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };
        // GetDriveTypeW 返回 DRIVE_FIXED = 3。
        const DRIVE_FIXED: u32 = 3;
        let mut out: Vec<DriveInfo> = Vec::new();
        let mask = unsafe {
            // SAFETY: GetLogicalDrives 无参数、无副作用。
            GetLogicalDrives()
        };
        if mask == 0 {
            return out;
        }
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            let ty = unsafe {
                // SAFETY: wide 是以 NUL 结尾的合法 UTF-16 字符串。
                GetDriveTypeW(wide.as_ptr())
            };
            if ty != DRIVE_FIXED {
                continue;
            }
            let mut free = 0u64;
            let mut total = 0u64;
            let ok = unsafe {
                // SAFETY: wide 合法，free/total 为有效可写指针。
                GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut())
            };
            if ok == 0 || total == 0 {
                continue;
            }
            let mut vol_buf = [0u16; 261];
            let mut fs_buf = [0u16; 261];
            let mut serial = 0u32;
            let mut max_len = 0u32;
            let mut flags = 0u32;
            let okv = unsafe {
                // SAFETY: 所有缓冲区长度与传入的字符数一致，且以 NUL 结尾。
                GetVolumeInformationW(
                    wide.as_ptr(),
                    vol_buf.as_mut_ptr(),
                    vol_buf.len() as u32,
                    &mut serial,
                    &mut max_len,
                    &mut flags,
                    fs_buf.as_mut_ptr(),
                    fs_buf.len() as u32,
                )
            };
            let mut label = String::new();
            if okv != 0 {
                let end = vol_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(vol_buf.len());
                label = String::from_utf16_lossy(&vol_buf[..end]).trim().to_string();
            }
            out.push(DriveInfo {
                letter: format!("{letter}:"),
                root: PathBuf::from(&root),
                label,
                free,
                total,
            });
        }
        out.sort_by(|a, b| a.letter.cmp(&b.letter));
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 格式化盘符路径为面包屑分段（`C:\Users\Demo` → `["C:", "Users", "Demo"]`）。
pub fn breadcrumb_parts(path: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut cur = PathBuf::new();
    for comp in path.components() {
        cur.push(comp.as_os_str());
        let name = match comp {
            std::path::Component::Prefix(p) => p.as_os_str().to_string_lossy().to_string(),
            std::path::Component::RootDir => String::new(),
            other => other.as_os_str().to_string_lossy().to_string(),
        };
        if name.is_empty() {
            if let Some(last) = out.last_mut() {
                // 根目录标记直接附加到盘符项，保留 `C:\` 路径
                last.1 = cur.clone();
            }
            continue;
        }
        // 规范化盘符显示为 `C:`
        let name = name.trim_end_matches('\\').to_string();
        out.push((name, cur.clone()));
    }
    out
}

/// 记录一次空间分析的开始（日志用）。
pub fn log_scan_start(path: &Path) {
    log::write(&format!("开始分析磁盘空间: {}", path.display()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "deepclean-space-test-{}-{}-{}",
            tag,
            std::process::id(),
            crate::util::timestamp_string()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scan_dir_sums_files_and_subdirs() {
        let root = scratch("sum");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(root.join("sub").join("b.bin"), vec![0u8; 250]).unwrap();
        let scan = scan_dir(&root);
        assert_eq!(scan.total_size, 350);
        assert_eq!(scan.total_files, 2);
        assert_eq!(scan.entries.len(), 2);
        // 子目录 250 > 文件 100
        assert_eq!(scan.entries[0].name, "sub");
        assert!(scan.entries[0].is_dir);
        assert_eq!(scan.entries[0].size, 250);
        assert_eq!(scan.entries[1].name, "a.bin");
        assert!(!scan.entries[1].is_dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_dir_aggregates_overflow_entries() {
        let root = scratch("overflow");
        for i in 0..(MAX_ENTRIES + 7) {
            std::fs::write(root.join(format!("f{i:03}.bin")), vec![0u8; 10 + i]).unwrap();
        }
        let scan = scan_dir(&root);
        assert_eq!(scan.total_files, MAX_ENTRIES + 7);
        assert_eq!(scan.entries.len(), MAX_ENTRIES + 1);
        let last = scan.entries.last().unwrap();
        assert!(last.is_aggregate);
        assert!(
            last.name.starts_with("其他 7 项"),
            "unexpected: {}",
            last.name
        );
        // 前 MAX_ENTRIES 个按大小降序
        for w in scan.entries[..MAX_ENTRIES].windows(2) {
            assert!(w[0].size >= w[1].size);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_dir_deep_provides_subdir_previews() {
        let root = scratch("preview");
        std::fs::create_dir_all(root.join("sub").join("deep")).unwrap();
        std::fs::write(root.join("top.bin"), vec![0u8; 40]).unwrap();
        std::fs::write(root.join("sub").join("inner.bin"), vec![0u8; 60]).unwrap();
        std::fs::write(root.join("sub").join("deep").join("x.bin"), vec![0u8; 90]).unwrap();
        let out = scan_dir_deep(&root);
        assert_eq!(out.scan.total_size, 190);
        let pv = out
            .preview
            .iter()
            .find(|p| p.path == root.join("sub"))
            .expect("subdir preview should exist");
        assert_eq!(pv.total_size, 150);
        assert_eq!(pv.total_files, 2);
        // 预览结果应与直接扫描一致（排除路径差异）
        let direct = scan_dir(&root.join("sub"));
        assert_eq!(direct.total_size, pv.total_size);
        assert_eq!(direct.entries.len(), pv.entries.len());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_missing_dir_counts_denied() {
        let scan = scan_dir(Path::new(r"Z:\definitely-not-exist-deepclean"));
        assert!(scan.entries.is_empty());
        assert!(scan.denied >= 1 || scan.total_size == 0);
    }

    #[test]
    fn drives_report_valid_capacity() {
        let list = drives();
        for d in &list {
            assert!(d.letter.len() == 2 && d.letter.ends_with(':'));
            assert!(d.total > 0);
            assert!(d.free <= d.total);
            assert!(d.root.is_dir(), "root should exist: {}", d.root.display());
        }
        // Windows 至少会有一个固定磁盘（系统盘）。
        #[cfg(windows)]
        assert!(!list.is_empty());
    }

    #[test]
    #[ignore = "手工基准测试：cargo test --release bench_scan_root -- --ignored --nocapture"]
    fn bench_scan_root() {
        let drive = std::env::var("DEEPCLEAN_BENCH_ROOT").unwrap_or_else(|_| r"C:\".to_string());
        let root = PathBuf::from(drive);
        let t0 = std::time::Instant::now();
        let out = scan_dir_deep(&root);
        let dt = t0.elapsed();
        println!(
            "scan {}: {} entries, {} files, {} -> {:?}",
            root.display(),
            out.scan.entries.len(),
            out.scan.total_files,
            crate::util::format_size(out.scan.total_size),
            dt
        );
    }

    #[test]
    fn scan_updates_report_completed_tops() {
        let root = scratch("updates");
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        std::fs::write(root.join("a").join("x.bin"), vec![0u8; 30]).unwrap();
        std::fs::write(root.join("b").join("y.bin"), vec![0u8; 70]).unwrap();
        std::fs::write(root.join("top.bin"), vec![0u8; 10]).unwrap();
        let updates: Mutex<Vec<ScanUpdate>> = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let out = scan_dir_deep_with(&root, &cancel, &|u| {
            updates.lock().unwrap().push(u);
        });
        assert_eq!(out.scan.total_size, 110);
        let got = updates.into_inner().unwrap();
        let mut tops: Vec<(String, u64)> = got
            .iter()
            .filter_map(|u| match u {
                ScanUpdate::TopDone(e) => Some((e.name.clone(), e.size)),
                ScanUpdate::Progress { .. } => None,
            })
            .collect();
        tops.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            tops,
            vec![
                ("a".to_string(), 30),
                ("b".to_string(), 70),
                ("top.bin".to_string(), 10),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_scan_and_drive_letter() {
        let scan = DirScan {
            path: PathBuf::from(r"C:\\"),
            total_size: 123,
            total_files: 2,
            entries: vec![SpaceEntry {
                name: "Users".to_string(),
                path: PathBuf::from(r"C:\Users"),
                size: 123,
                file_count: 2,
                is_dir: true,
                is_aggregate: false,
            }],
            denied: 1,
        };
        let cached = CachedScan {
            saved_at: "2026-12-19 10:24:08".to_string(),
            scan,
        };
        let text = serde_json::to_string(&cached).unwrap();
        let back: CachedScan = serde_json::from_str(&text).unwrap();
        assert_eq!(back.saved_at, "2026-12-19 10:24:08");
        assert_eq!(back.scan.total_size, 123);
        assert_eq!(back.scan.entries[0].path, PathBuf::from(r"C:\Users"));
        assert_eq!(
            drive_letter_of(Path::new(r"C:\Users")),
            Some("C:".to_string())
        );
        assert_eq!(drive_letter_of(Path::new("relative")), None);
    }

    #[test]
    fn cancelled_scan_reports_cancelled() {
        let root = scratch("cancel");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub").join("x.bin"), vec![0u8; 10]).unwrap();
        let cancel = AtomicBool::new(true);
        let out = scan_dir_deep_with(&root, &cancel, &|_| {});
        assert!(out.cancelled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn breadcrumb_splits_drive_and_segments() {
        let parts = breadcrumb_parts(Path::new(r"D:\Games\Demo"));
        let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["D:", "Games", "Demo"]);
        assert_eq!(parts[1].1, PathBuf::from(r"D:\Games"));
        assert_eq!(parts[2].1, PathBuf::from(r"D:\Games\Demo"));
    }
}
