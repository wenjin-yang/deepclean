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
    let mk = |kind: LeftoverKind,
              display: &str,
              note: &str,
              size: u64,
              risk: Risk,
              checked: bool| {
        let bases: Vec<MatchBasis> = if note.contains("安装目录") || note.contains("指向") {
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
            &format!(r"C:\Users\Demo\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\{folder}.lnk"),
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
        "注册表扫描仅覆盖常见的卸载、启动、App Paths 等位置，其他位置可能仍有零星记录。".to_string(),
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
