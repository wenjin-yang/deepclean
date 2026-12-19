//! QA 截图辅助（仅在 DEEPCLEAN_QA_SHOT 启用时使用）。

use super::*;
use crate::model::{MatchBasis, confidence_of};

// ---------------------------------------------------------------------------
// QA 截图辅助（仅在 DEEPCLEAN_QA_SHOT 启用时使用）
// ---------------------------------------------------------------------------

pub(super) fn qa_write_bmp(path: &std::path::Path, img: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = img.resolution();
    let row_bytes = w * 4;
    let data_size = row_bytes * h;
    let mut buf = Vec::with_capacity(54 + data_size);
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&((54 + data_size) as u32).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&(h as i32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(data_size as u32).to_le_bytes());
    buf.extend_from_slice(&[0u8; 16]);
    for y in (0..h).rev() {
        for x in 0..w {
            let c = img.pixels()[y * w + x];
            buf.extend_from_slice(&[c.b(), c.g(), c.r(), 255]);
        }
    }
    std::fs::write(path, buf)
}

pub(super) fn qa_items(app: &InstalledApp) -> Vec<Leftover> {
    let folder = {
        let f = app.install_folder_name();
        if f.is_empty() {
            "AppData".to_string()
        } else {
            f
        }
    };
    let mk =
        |kind: LeftoverKind, display: &str, note: &str, size: u64, risk: Risk, checked: bool| {
            let bases: Vec<MatchBasis> = if note.contains("安装目录") || note.contains("指向")
            {
                vec![MatchBasis::InstallPath]
            } else if risk == Risk::High {
                vec![MatchBasis::ExeName]
            } else if risk == Risk::Medium {
                vec![MatchBasis::FuzzyName, MatchBasis::Publisher]
            } else if kind == LeftoverKind::RegistryKey {
                vec![MatchBasis::ExactName, MatchBasis::RegistryKey]
            } else {
                vec![MatchBasis::ExactName]
            };
            Leftover {
                kind,
                target: CleanTarget::Path(PathBuf::from(display)),
                display: display.to_string(),
                note: note.to_string(),
                confidence: confidence_of(risk, &bases),
                bases,
                size,
                risk,
                checked,
            }
        };
    vec![
        mk(
            LeftoverKind::Directory,
            &format!(r"C:\Users\Demo\AppData\Local\{folder}\Cache"),
            "目录名精确匹配安装目录名称",
            96_468_992,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::Directory,
            &format!(r"C:\Users\Demo\AppData\Roaming\{folder}\Backups"),
            "目录名包含软件名称关键词，建议确认后再清理",
            21_233_664,
            Risk::Medium,
            false,
        ),
        mk(
            LeftoverKind::File,
            &format!(r"C:\Users\Demo\AppData\Local\Temp\{folder}_install.log"),
            "临时目录中的安装日志，名称精确匹配",
            184_320,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::Shortcut,
            &format!(
                r"C:\Users\Demo\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\{folder}.lnk"
            ),
            "开始菜单中指向已不存在目标的快捷方式",
            2_048,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::Shortcut,
            &format!(r"C:\Users\Public\Desktop\{folder} - 快捷方式.lnk"),
            "公共桌面快捷方式",
            2_048,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::RegistryKey,
            &format!(r"HKCU\Software\{folder}"),
            "注册表项名称与软件名称精确匹配",
            4_096,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::RegistryKey,
            &format!(r"HKLM\SOFTWARE\WOW6432Node\{folder}"),
            "位于 32 位兼容视图，请确认是否仍被其他软件共享",
            4_096,
            Risk::Medium,
            true,
        ),
        mk(
            LeftoverKind::RegistryValue,
            &format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run → {folder}AutoStart"),
            "开机启动项，对应程序已不存在",
            1_024,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::RegistryValue,
            &format!(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{folder}.exe"),
            "App Paths 中登记的程序路径已失效",
            1_024,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::Service,
            &format!("{folder}UpdateSvc"),
            "服务可执行文件已不存在",
            2_048,
            Risk::Medium,
            false,
        ),
        mk(
            LeftoverKind::Task,
            &format!(r"\DeepCleanSample\{folder}AutoUpdate"),
            "计划任务指向已删除的程序",
            2_048,
            Risk::Low,
            true,
        ),
        mk(
            LeftoverKind::File,
            &format!(r"C:\Users\Demo\AppData\Local\CrashDumps\{folder}.exe.4821.dmp"),
            "崩溃转储文件，可能包含其他程序的运行数据",
            13_631_488,
            Risk::High,
            false,
        ),
    ]
}

pub(super) fn qa_release() -> Release {
    Release {
        tag: "v0.1.1".to_string(),
        version: "0.1.1".to_string(),
        body: "## 修复\n- 修复了某些情况下扫描结果重复统计的问题\n- 并行了卸载后残留扫描的速度\n\n## 新增\n- 新增应用内自动更新\n- 新增管理员权限自绘对话框".to_string(),
        published_at: "2026-01-08T10:12:00Z".to_string(),
        url: "https://example.com/deepclean-v0.1.1.exe".to_string(),
        size: 9_650_000,
        sha256: None,
    }
}

pub(super) fn qa_notes() -> Vec<String> {
    vec![
        "其他用户目录需管理员权限才能读取；受系统保护的位置不会被列为可清理项。".to_string(),
        "注册表扫描仅覆盖常见的卸载、启动、App Paths 等位置，其他位置可能仍有零星记录。"
            .to_string(),
    ]
}

pub(super) fn qa_report() -> CleanReport {
    CleanReport {
        mode: Some(CleanMode::Quarantine),
        quarantine_dir: Some(util::quarantine_root().join("20261217-142530-Google Chrome")),
        removed: 5,
        failed: vec![(
            r"HKLM\SOFTWARE\Classes\ChromeHTML".to_string(),
            "拒绝访问（需要管理员权限）".to_string(),
        )],
        pending_reboot: vec![
            r"C:\Program Files\Google\Chrome\Application\161.0\old_chrome.dll".to_string(),
        ],
        bytes: 138_412_032,
    }
}

pub(super) fn qa_disk_scan() -> DiskScan {
    use crate::diskclean::{JunkCategory, JunkItem, JunkTargets};
    let mk = |category: JunkCategory,
              source: &str,
              display: &str,
              size: u64,
              file_count: usize,
              risk: Risk,
              checked: bool,
              requires_admin: bool,
              note: &str| {
        JunkItem {
            category,
            source: source.to_string(),
            display: display.to_string(),
            targets: if category == JunkCategory::WindowsUpdate && source.contains("Windows.old") {
                JunkTargets::Dir(PathBuf::from(display))
            } else {
                JunkTargets::Contents(vec![PathBuf::from(display)])
            },
            size,
            file_count,
            risk,
            checked,
            requires_admin,
            note: note.to_string(),
        }
    };
    let items = vec![
        mk(
            JunkCategory::SystemTemp,
            "用户临时文件",
            r"C:\Users\Demo\AppData\Local\Temp",
            432_013_312,
            812,
            Risk::Low,
            true,
            false,
            "程序运行时产生的临时文件；正在使用的文件会被跳过或安排到重启后删除。",
        ),
        mk(
            JunkCategory::SystemTemp,
            "系统临时文件",
            r"C:\Windows\Temp",
            90_177_536,
            34,
            Risk::Low,
            true,
            true,
            "系统服务与安装程序使用的临时目录；需要管理员权限。",
        ),
        mk(
            JunkCategory::SystemTemp,
            "崩溃转储 (CrashDumps)",
            r"C:\Users\Demo\AppData\Local\CrashDumps",
            146_800_640,
            6,
            Risk::Low,
            true,
            false,
            "应用程序崩溃时生成的转储文件，仅用于排查崩溃原因。",
        ),
        mk(
            JunkCategory::SystemTemp,
            "Windows 错误报告（当前用户）",
            r"C:\Users\Demo\AppData\Local\Microsoft\Windows\WER",
            23_068_672,
            128,
            Risk::Low,
            true,
            false,
            "Windows 错误报告队列与归档。",
        ),
        mk(
            JunkCategory::SystemTemp,
            "预读取缓存 (Prefetch)",
            r"C:\Windows\Prefetch",
            18_874_368,
            47,
            Risk::Low,
            true,
            true,
            "预读取缓存，清理后首次启动略慢，系统会自动重建；需要管理员权限。",
        ),
        mk(
            JunkCategory::SystemTemp,
            "缩略图与图标缓存",
            r"C:\Users\Demo\AppData\Local\Microsoft\Windows\Explorer",
            33_554_432,
            12,
            Risk::Low,
            true,
            false,
            "资源管理器生成的缩略图/图标缓存，系统会自动重建；正在使用的文件会尝试安排重启后删除。",
        ),
        mk(
            JunkCategory::BrowserCache,
            "Google Chrome 缓存",
            r"C:\Users\Demo\AppData\Local\Google\Chrome\User Data\Default\Cache\Cache_Data 等 8 个缓存目录",
            1_300_234_240,
            940,
            Risk::Low,
            true,
            false,
            "仅清理网页缓存与代码缓存，不影响密码、书签与历史记录；正在运行的浏览器可能占用部分文件。",
        ),
        mk(
            JunkCategory::BrowserCache,
            "Microsoft Edge 缓存",
            r"C:\Users\Demo\AppData\Local\Microsoft\Edge\User Data\Default\Cache\Cache_Data 等 5 个缓存目录",
            281_018_368,
            210,
            Risk::Low,
            true,
            false,
            "仅清理网页缓存与代码缓存，不影响密码、书签与历史记录；正在运行的浏览器可能占用部分文件。",
        ),
        mk(
            JunkCategory::BrowserCache,
            "Mozilla Firefox 缓存",
            r"C:\Users\Demo\AppData\Local\Mozilla\Firefox\Profiles\abcd1234.default-release\cache2 等 2 个缓存目录",
            67_108_864,
            88,
            Risk::Low,
            true,
            false,
            "仅清理网页缓存与启动缓存，不影响密码、书签与历史记录。",
        ),
        mk(
            JunkCategory::WindowsUpdate,
            "Windows 更新下载缓存",
            r"C:\Windows\SoftwareDistribution\Download",
            1_718_986_752,
            24,
            Risk::Low,
            true,
            true,
            "Windows 更新下载的安装包缓存；清理后不影响已安装的更新，需要管理员权限。",
        ),
        mk(
            JunkCategory::WindowsUpdate,
            "传递优化缓存",
            r"C:\Windows\SoftwareDistribution\DeliveryOptimization 等 2 处",
            195_035_136,
            12,
            Risk::Low,
            true,
            true,
            "Windows 更新与商店应用的 P2P 下载缓存；需要管理员权限，部分文件可能受系统权限保护而无法删除。",
        ),
        mk(
            JunkCategory::WindowsUpdate,
            "旧版 Windows 备份 (Windows.old)",
            r"C:\Windows.old",
            13_314_521_088,
            48_213,
            Risk::Medium,
            false,
            true,
            "升级 Windows 时保留的旧系统备份，删除后无法回退到之前版本；需要管理员权限，默认不勾选。",
        ),
    ];
    DiskScan {
        items,
        notes: vec![
            "未以管理员身份运行：系统临时文件、Windows 更新残留与 Windows.old 可能需要管理员权限才能清理。"
                .to_string(),
            "仅清理勾选的缓存与临时文件，不会触碰系统关键目录与个人文档。".to_string(),
        ],
        free_bytes: Some(36_507_435_008),
        total_bytes: Some(255_420_137_472),
    }
}

pub(super) fn qa_disk_report() -> DiskCleanReport {
    DiskCleanReport {
        selected: 9,
        removed_items: 9,
        removed_files: 1_284,
        freed_bytes: 4_567_890_176,
        pending_reboot: vec![
            r"C:\Users\Demo\AppData\Local\Temp\~DF4A2B.tmp".to_string(),
            r"C:\Windows\Temp\cab_1234_0.cab".to_string(),
        ],
        failed: vec![(
            "传递优化缓存".to_string(),
            r"2 个目标失败，如 C:\Windows\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\cache\x.dat：删除失败: 拒绝访问（需要管理员权限）".to_string(),
        )],
        skipped_items: 0,
        finished_at: "2026-12-19 10:24:08".to_string(),
    }
}

pub(super) fn qa_space_drives() -> Vec<crate::space::DriveInfo> {
    vec![
        crate::space::DriveInfo {
            letter: "C:".to_string(),
            root: PathBuf::from(r"C:\"),
            label: "系统".to_string(),
            free: 36_507_435_008,
            total: 255_420_137_472,
        },
        crate::space::DriveInfo {
            letter: "D:".to_string(),
            root: PathBuf::from(r"D:\"),
            label: "数据".to_string(),
            free: 512_000_000_000,
            total: 1_000_204_886_016,
        },
    ]
}

pub(super) fn qa_space_scan() -> crate::space::DirScan {
    use crate::space::{DirScan, SpaceEntry};
    let entries = vec![
        SpaceEntry {
            name: "Users".to_string(),
            path: PathBuf::from(r"C:\Users"),
            size: 62_400_000_000,
            file_count: 184_230,
            is_dir: true,
            is_aggregate: false,
        },
        SpaceEntry {
            name: "Windows".to_string(),
            path: PathBuf::from(r"C:\Windows"),
            size: 41_800_000_000,
            file_count: 121_004,
            is_dir: true,
            is_aggregate: false,
        },
        SpaceEntry {
            name: "Program Files".to_string(),
            path: PathBuf::from(r"C:\Program Files"),
            size: 38_200_000_000,
            file_count: 42_118,
            is_dir: true,
            is_aggregate: false,
        },
        SpaceEntry {
            name: "Program Files (x86)".to_string(),
            path: PathBuf::from(r"C:\Program Files (x86)"),
            size: 12_600_000_000,
            file_count: 19_540,
            is_dir: true,
            is_aggregate: false,
        },
        SpaceEntry {
            name: "ProgramData".to_string(),
            path: PathBuf::from(r"C:\ProgramData"),
            size: 9_400_000_000,
            file_count: 8_930,
            is_dir: true,
            is_aggregate: false,
        },
        SpaceEntry {
            name: "pagefile.sys".to_string(),
            path: PathBuf::from(r"C:\pagefile.sys"),
            size: 8_589_934_592,
            file_count: 1,
            is_dir: false,
            is_aggregate: false,
        },
        SpaceEntry {
            name: "其他 6 项".to_string(),
            path: PathBuf::from(r"C:\"),
            size: 4_900_000_000,
            file_count: 2_304,
            is_dir: false,
            is_aggregate: true,
        },
    ];
    let total_size: u64 = entries.iter().map(|e| e.size).sum();
    let total_files: usize = entries.iter().map(|e| e.file_count).sum();
    DirScan {
        path: PathBuf::from(r"C:\"),
        total_size,
        total_files,
        entries,
        denied: 2,
    }
}

pub(super) fn qa_procs(app: &InstalledApp) -> Vec<ProcInfo> {
    let base = app.install_folder_name();
    let stem = if base.is_empty() {
        "app".to_string()
    } else {
        base.to_lowercase().replace(' ', "")
    };
    let exe = {
        let loc = app.install_location.trim().trim_matches('"');
        if loc.is_empty() {
            String::new()
        } else {
            format!(r"{loc}\{stem}.exe")
        }
    };
    let name = format!("{stem}.exe");
    vec![
        ProcInfo {
            pid: 18432,
            name: name.clone(),
            exe,
        },
        ProcInfo {
            pid: 22716,
            name: format!("{stem}_helper.exe"),
            exe: String::new(),
        },
    ]
}

pub(super) fn qa_quarantine_entries() -> Vec<QuarantineEntry> {
    let root = util::quarantine_root();
    vec![
        QuarantineEntry {
            dir: root.join("20261217-142530-Google Chrome"),
            app_name: "Google Chrome".to_string(),
            created_at: "2026-12-17 14:25:30".to_string(),
            item_count: 5,
            bytes: 138_412_032,
            manifest_ok: true,
        },
        QuarantineEntry {
            dir: root.join("20261215-091204-旧版示例软件"),
            app_name: "旧版示例软件".to_string(),
            created_at: "2026-12-15 09:12:04".to_string(),
            item_count: 3,
            bytes: 2_411_724,
            manifest_ok: false,
        },
    ]
}
