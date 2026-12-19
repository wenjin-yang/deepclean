//! 磁盘空间分析：枚举所有固定磁盘，并按目录统计各子项的占用空间（只读）。

use std::path::{Path, PathBuf};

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
#[derive(Clone, Debug)]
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
#[derive(Clone, Debug, Default)]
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

fn walk_size(dir: &Path) -> (u64, usize) {
    let mut size = 0u64;
    let mut files = 0usize;
    let mut seen = 0usize;
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        seen += 1;
        if seen > 500_000 {
            break;
        }
        if entry.file_type().is_file() {
            size += entry.metadata().map(|m| m.len()).unwrap_or(0);
            files += 1;
        }
    }
    (size, files)
}

/// 扫描一个目录的直接子项占用（目录递归统计大小）。
pub fn scan_dir(dir: &Path) -> DirScan {
    let mut scan = DirScan {
        path: dir.to_path_buf(),
        ..Default::default()
    };
    let ok = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => {
            scan.denied = 1;
            return scan;
        }
    };
    let mut all: Vec<SpaceEntry> = Vec::new();
    for e in ok.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(md) = std::fs::symlink_metadata(&path) else {
            scan.denied += 1;
            continue;
        };
        // 跳过符号链接/联接点，避免重复统计与跨盘遍历。
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            let (size, files) = walk_size(&path);
            scan.total_size += size;
            scan.total_files += files;
            all.push(SpaceEntry {
                name,
                path,
                size,
                file_count: files,
                is_dir: true,
                is_aggregate: false,
            });
        } else {
            let size = md.len();
            scan.total_size += size;
            scan.total_files += 1;
            all.push(SpaceEntry {
                name,
                path,
                size,
                file_count: 1,
                is_dir: false,
                is_aggregate: false,
            });
        }
    }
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
    scan.entries = all;
    scan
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
                GetDiskFreeSpaceExW(
                    wide.as_ptr(),
                    &mut free,
                    &mut total,
                    std::ptr::null_mut(),
                )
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
                let end = vol_buf.iter().position(|&c| c == 0).unwrap_or(vol_buf.len());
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
        assert!(last.name.starts_with("其他 7 项"), "unexpected: {}", last.name);
        // 前 MAX_ENTRIES 个按大小降序
        for w in scan.entries[..MAX_ENTRIES].windows(2) {
            assert!(w[0].size >= w[1].size);
        }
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
    fn breadcrumb_splits_drive_and_segments() {
        let parts = breadcrumb_parts(Path::new(r"D:\Games\Demo"));
        let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["D:", "Games", "Demo"]);
        assert_eq!(parts[1].1, PathBuf::from(r"D:\Games"));
        assert_eq!(parts[2].1, PathBuf::from(r"D:\Games\Demo"));
    }
}
