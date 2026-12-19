//! 图形界面（egui / eframe 0.38）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Layout, Margin, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, UiBuilder, pos2, vec2,
};

use crate::clean;
use crate::diskclean::{self, DiskCleanReport, DiskScan};
use crate::icons;
use crate::log;
use crate::model::{
    CleanMode, CleanReport, CleanTarget, InstalledApp, Leftover, LeftoverKind, QuarantineEntry,
    RestoreReport, Risk,
};
use crate::scan::{self, ScanResult};
use crate::snapshot::{self, Snapshot};
use crate::space;
use crate::ui::{
    self, ACCENT, ACCENT_LIGHT, BG_MAIN, BG_MAIN_BOTTOM, BG_MAIN_TOP, BG_SIDEBAR,
    BG_SIDEBAR_BOTTOM, BG_SIDEBAR_TOP, BG_TOP, BG_TOP_HI, BORDER, BORDER_STRONG, ButtonKind, CARD,
    CARD_ALT, CARD_HOVER, CARD_SELECTED, CYAN, FAINT, GREEN, INPUT_BG, Icon, LogoTextures, MUTED,
    ORANGE, RED, SHADOW_CARD, SHADOW_FLOAT, SURFACE, TEXT, TEXT_SOFT, VIOLET, action_button, alpha,
    badge, badge_icon, bold, bold_font, check_box, draw_icon, kind_color, kind_icon, label_text,
    mix, paint_app_avatar, paint_hgradient, paint_icon_tile, paint_icon_tile_rect,
    paint_progress_bar, paint_top_highlight, paint_vgradient, risk_color, small_action_button,
    stat_tile, text_button, toggle_chip,
};
use crate::uninstall::{self, ProcInfo};
use crate::update::{self, Release};
use crate::{apps, quarantine, util, winutil};

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

pub fn run() -> Result<(), String> {
    let mut size = [1024.0_f32, 660.0];
    if let Ok(s) = std::env::var("DEEPCLEAN_QA_SIZE")
        && let Some((w, h)) = s.split_once('x')
        && let (Ok(w), Ok(h)) = (w.trim().parse::<f32>(), h.trim().parse::<f32>())
    {
        size = [w.max(960.0), h.max(620.0)];
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DeepClean - 深度卸载与残留清理")
            .with_app_id("deepclean")
            .with_inner_size(size)
            .with_min_inner_size([960.0, 620.0])
            .with_transparent(true)
            .with_icon(Arc::new(ui::app_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "DeepClean",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
    .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 后台事件
// ---------------------------------------------------------------------------

struct UninstallOutcome {
    app: InstalledApp,
    exit_code: i32,
    killed: usize,
    /// 卸载前捕获的系统快照，用于卸载后的对比
    baseline: Option<Snapshot>,
}

enum BgEvent {
    Log(String),
    UninstallDone(Result<UninstallOutcome, String>),
    ScanDone(String, ScanResult),
    CleanDone(InstalledApp, Result<CleanReport, String>),
    DiskScanDone(DiskScan),
    DiskCleanDone(DiskCleanReport),
    SpaceScanDone(u64, space::ScanOutcome),
    SpaceUpdate(u64, PathBuf, space::ScanUpdate),
    RestoreDone(PathBuf, RestoreReport),
    PurgeDone(PathBuf, Result<(), String>),
    /// 查询更新结果 + 是否用户手动触发
    UpdateChecked(Result<Option<Release>, String>, bool),
    UpdateDownloaded(Release, Result<PathBuf, String>),
    Fatal(String),
}

#[derive(Clone, Debug)]
enum JobKind {
    Uninstall,
    Scan,
    Clean,
    DiskScan,
    DiskClean,
    SpaceScan,
    Restore,
    Purge,
}

struct Job {
    kind: JobKind,
    label: String,
    started: Instant,
    skip: Arc<AtomicBool>,
    log: Vec<String>,
}

#[derive(Clone)]
#[allow(clippy::large_enum_variant)]
enum Dialog {
    Uninstall {
        app: InstalledApp,
        force: bool,
        procs: Vec<ProcInfo>,
    },
    Clean {
        mode: CleanMode,
        procs: Vec<ProcInfo>,
    },
    Restore {
        entry: QuarantineEntry,
    },
    Purge {
        entry: QuarantineEntry,
    },
    DiskClean {
        items: usize,
        files: usize,
        bytes: u64,
    },
}

#[derive(Default)]
struct DialogOutcome {
    confirm: bool,
    cancel: bool,
}

#[derive(Clone)]
struct Notice {
    text: String,
    error: bool,
}

/// 应用自身更新状态（顶栏按钮 + 更新详情弹窗共用）。
enum UpdateState {
    /// 尚未检查
    Idle,
    /// 正在查询 GitHub Releases
    Checking,
    /// 已是最新版本
    UpToDate,
    /// 发现新版本（尚未下载）
    Available(Release),
    /// 正在下载新版本
    Downloading(Release),
    /// 已下载完成，等待替换重启
    Ready(Release, PathBuf),
    /// 检查或下载失败
    Error(String),
}

impl Notice {
    fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: false,
        }
    }
    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: true,
        }
    }
}

fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "未知错误".to_string()
    }
}

// ---------------------------------------------------------------------------
// 应用状态
// ---------------------------------------------------------------------------

struct App {
    ctx: egui::Context,
    tx: Sender<BgEvent>,
    rx: Receiver<BgEvent>,
    logos: LogoTextures,
    icons: icons::IconCache,

    all_apps: Vec<InstalledApp>,
    search: String,
    show_system: bool,
    show_updates: bool,
    selected_id: Option<String>,
    /// 当前右侧面板展示的软件（卸载后即使从列表消失也保留用于扫描残留）
    current_app: Option<InstalledApp>,

    silent_uninstall: bool,
    auto_scan: bool,

    scan_app_id: Option<String>,
    items: Vec<Leftover>,
    notes: Vec<String>,
    scanned: bool,
    /// 扫描结束后自动弹出「残留扫描结果」窗口。
    scan_popup: bool,
    /// 残留分组展开状态，下标为 `LeftoverKind::group_order()`。
    group_open: [bool; 7],

    job: Option<Job>,
    dialog: Option<Dialog>,
    dialog_ack: bool,
    notice: Option<Notice>,
    last_report: Option<(String, CleanReport)>,

    status: String,

    show_quarantine: bool,
    quarantine: Vec<QuarantineEntry>,

    /// 是否展示「C 盘清理」页面（替代中间面板的软件详情/欢迎页）。
    show_disk_clean: bool,
    /// 最近一次 C 盘垃圾扫描结果。
    disk_scan: Option<DiskScan>,
    /// 最近一次 C 盘清理报告。
    disk_report: Option<DiskCleanReport>,

    /// 是否展示「磁盘空间」页面（独立功能，查看各磁盘与目录占用）。
    show_space: bool,
    /// 固定磁盘列表。
    drives: Vec<space::DriveInfo>,
    /// 当前选中的盘符（如 `C:`）。
    space_drive: Option<String>,
    /// 当前目录的空间分析结果。
    space_scan: Option<space::DirScan>,
    /// 已访问目录的扫描缓存。
    space_cache: HashMap<PathBuf, space::DirScan>,
    /// 正在后台分析的目录（None 表示当前无空间扫描任务）。
    space_scanning_path: Option<PathBuf>,
    /// 扫描进行中已完成的子项（用于渐进展示）。
    space_partial: Vec<space::SpaceEntry>,
    /// 扫描进度：(已扫描文件数, 字节数, 已处理目录数)。
    space_progress: (usize, u64, usize),
    /// 当前展示结果的扫描时间戳。
    space_stamp: Option<String>,
    /// 空间扫描任务序号（用于丢弃已取消/过期的任务事件）。
    space_job_seq: u64,

    /// 仅在设置 `DEEPCLEAN_QA_SHOT=<目录>` 时启用：自动切换状态并逐张截图，用于界面回归检查。
    qa: Option<QaRun>,
    qa_scroll: f32,

    /// 是否已给窗口应用 Mica/Acrylic 材质背景。
    backdrop_applied: bool,

    /// 应用自身更新状态。
    update: UpdateState,
    /// 是否正在展示更新详情弹窗。
    update_dialog: bool,
    /// 启动后的静默检查是否已发起。
    update_auto_checked: bool,
    /// 本次扫描是否为清理后的复查（用于提示复查结果）。
    verify_after_clean: bool,
}

struct QaRun {
    dir: PathBuf,
    stage: usize,
    frames: u32,
    requested: bool,
    saved: Arc<AtomicBool>,
}

struct QaScene {
    name: &'static str,
    kind: usize,
    scroll: f32,
}

const QA_SCENES: &[QaScene] = &[
    QaScene {
        name: "00_welcome",
        kind: 0,
        scroll: 0.0,
    },
    QaScene {
        name: "01_detail",
        kind: 1,
        scroll: 0.0,
    },
    QaScene {
        name: "02_scan_top",
        kind: 2,
        scroll: 0.0,
    },
    QaScene {
        name: "02b_scan_middle",
        kind: 2,
        scroll: 560.0,
    },
    QaScene {
        name: "02c_scan_bottom",
        kind: 2,
        scroll: 1450.0,
    },
    QaScene {
        name: "03_dialog_permanent",
        kind: 3,
        scroll: 0.0,
    },
    QaScene {
        name: "04_dialog_uninstall_force",
        kind: 4,
        scroll: 0.0,
    },
    QaScene {
        name: "05_quarantine",
        kind: 5,
        scroll: 0.0,
    },
    QaScene {
        name: "06_clean_report",
        kind: 6,
        scroll: 330.0,
    },
    QaScene {
        name: "08_scan_popup",
        kind: 8,
        scroll: 0.0,
    },
    QaScene {
        name: "07_dialog_restore",
        kind: 7,
        scroll: 0.0,
    },
    QaScene {
        name: "09_update_dialog",
        kind: 9,
        scroll: 0.0,
    },
    QaScene {
        name: "10_disk_clean",
        kind: 10,
        scroll: 0.0,
    },
    QaScene {
        name: "11_disk_clean_scrolled",
        kind: 10,
        scroll: 420.0,
    },
    QaScene {
        name: "12_disk_dialog",
        kind: 11,
        scroll: 0.0,
    },
    QaScene {
        name: "13_disk_report",
        kind: 12,
        scroll: 300.0,
    },
    QaScene {
        name: "14_space",
        kind: 13,
        scroll: 0.0,
    },
    QaScene {
        name: "15_space_scrolled",
        kind: 13,
        scroll: 430.0,
    },
];

mod dialogs;
mod qa;
mod views;
mod widgets;

use self::{dialogs::*, qa::*, widgets::*};

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::setup_fonts(&cc.egui_ctx);
        ui::setup_style(&cc.egui_ctx);
        let logos = ui::load_logo_textures(&cc.egui_ctx);

        let (tx, rx) = channel();
        let all_apps = apps::list();
        let quarantine = quarantine::list_entries();
        let status = "在左侧选择软件开始卸载或扫描残留。".to_string();
        log::write(&format!(
            "界面启动：{} 个软件，{} 个隔离备份",
            all_apps.len(),
            quarantine.len()
        ));
        // 上一次自我更新的结果（由更新脚本写入，重启后在这里提示）
        let notice = update::take_last_result().map(|r| {
            if r == "ok" {
                log::write("上次自动更新已成功应用");
                Notice::info(format!(
                    "已自动更新到 DeepClean v{}。",
                    update::current_version()
                ))
            } else {
                let msg = r.trim_start_matches("fail:").trim().to_string();
                log::write(&format!("上次自动更新失败: {msg}"));
                Notice::error(format!(
                    "上次自动更新未能完成：{msg}。可重新检查更新，或手动下载后覆盖程序文件。"
                ))
            }
        });
        Self {
            ctx: cc.egui_ctx.clone(),
            tx,
            rx,
            logos,
            icons: icons::IconCache::new(),
            all_apps,
            search: String::new(),
            show_system: false,
            show_updates: false,
            selected_id: None,
            current_app: None,
            silent_uninstall: false,
            auto_scan: true,
            scan_app_id: None,
            items: Vec::new(),
            notes: Vec::new(),
            scanned: false,
            scan_popup: false,
            group_open: [true; 7],
            job: None,
            dialog: None,
            dialog_ack: false,
            notice,
            last_report: None,
            status,
            show_quarantine: false,
            quarantine,
            show_disk_clean: false,
            disk_scan: None,
            disk_report: None,
            show_space: false,
            drives: Vec::new(),
            space_drive: None,
            space_scan: None,
            space_cache: HashMap::new(),
            space_scanning_path: None,
            space_partial: Vec::new(),
            space_progress: (0, 0, 0),
            space_stamp: None,
            space_job_seq: 0,
            qa: std::env::var_os("DEEPCLEAN_QA_SHOT").map(|d| QaRun {
                dir: PathBuf::from(d),
                stage: 0,
                frames: 0,
                requested: false,
                saved: Arc::new(AtomicBool::new(false)),
            }),
            qa_scroll: 0.0,
            backdrop_applied: false,
            update: UpdateState::Idle,
            update_dialog: false,
            update_auto_checked: false,
            verify_after_clean: false,
        }
    }

    // -----------------------------------------------------------------------
    // 后台任务
    // -----------------------------------------------------------------------

    fn spawn_job<F>(&mut self, kind: JobKind, label: String, f: F)
    where
        F: FnOnce(Sender<BgEvent>, egui::Context, Arc<AtomicBool>) -> BgEvent + Send + 'static,
    {
        let skip = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            kind,
            label,
            started: Instant::now(),
            skip: skip.clone(),
            log: Vec::new(),
        });
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let tx_inner = tx.clone();
            let ctx_inner = ctx.clone();
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                f(tx_inner, ctx_inner, skip)
            }));
            let ev = match res {
                Ok(ev) => ev,
                Err(p) => BgEvent::Fatal(format!("后台任务异常终止：{}", panic_message(&*p))),
            };
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    /// 后台查询 GitHub Releases（`manual` 为 true 时向用户反馈结果）。
    fn spawn_update_check(&mut self, manual: bool) {
        if matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading(_)
        ) {
            return;
        }
        self.update = UpdateState::Checking;
        if manual {
            log::write("开始检查更新（手动）");
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = update::check_latest();
            let _ = tx.send(BgEvent::UpdateChecked(res, manual));
            ctx.request_repaint();
        });
    }

    /// 后台下载新版本可执行文件。
    fn spawn_update_download(&mut self, rel: Release) {
        self.update = UpdateState::Downloading(rel.clone());
        log::write(&format!("开始下载新版本 {}", rel.tag));
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = update::download(&rel);
            let _ = tx.send(BgEvent::UpdateDownloaded(rel, res));
            ctx.request_repaint();
        });
    }

    fn refresh_apps(&mut self) {
        self.all_apps = apps::list();
        if let Some(cur) = &self.current_app
            && let Some(fresh) = self.all_apps.iter().find(|a| a.id == cur.id)
        {
            self.current_app = Some(fresh.clone());
        }
    }

    fn refresh_quarantine(&mut self) {
        self.quarantine = quarantine::list_entries();
    }

    fn on_refresh_clicked(&mut self) {
        self.refresh_apps();
        self.refresh_quarantine();
        if let Some(sel) = &self.selected_id
            && !self.all_apps.iter().any(|a| a.id == *sel)
        {
            self.selected_id = None;
        }
        self.notice = Some(Notice::info("已刷新软件列表。"));
    }

    fn start_scan(&mut self, app: InstalledApp) {
        self.start_scan_with_baseline(app, None);
    }

    fn start_scan_with_baseline(&mut self, app: InstalledApp, baseline: Option<Snapshot>) {
        self.scanned = false;
        self.scan_popup = false;
        self.items.clear();
        self.notes.clear();
        self.scan_app_id = Some(app.id.clone());
        let app_id = app.id.clone();
        log::write(&format!(
            "开始扫描残留: {}（{}，{}）",
            app.name,
            app.id,
            if baseline.is_some() {
                "带卸载前快照"
            } else {
                "无快照"
            }
        ));
        let label = format!("正在扫描「{}」的残留…", util::truncate(&app.name, 24));
        self.spawn_job(JobKind::Scan, label, move |_tx, _ctx, _skip| {
            let res = scan::scan_with_baseline(&app, baseline.as_ref());
            BgEvent::ScanDone(app_id, res)
        });
    }

    fn start_uninstall(
        &mut self,
        app: InstalledApp,
        procs: Vec<ProcInfo>,
        silent: bool,
        force: bool,
    ) {
        let Some(launch) = uninstall::build(&app, silent) else {
            if force {
                self.notice = Some(Notice::info(format!(
                    "「{}」未登记可用的卸载程序，已直接开始扫描残留。",
                    app.name
                )));
                self.start_scan(app);
            } else {
                self.notice = Some(Notice::error(
                    "该软件未登记卸载命令（UninstallString），无法调用官方卸载程序。".to_string(),
                ));
            }
            return;
        };
        self.items.clear();
        self.notes.clear();
        self.scanned = false;
        self.scan_popup = false;
        self.scan_app_id = None;
        self.last_report = None;
        let label = if force {
            format!("正在强制卸载「{}」…", util::truncate(&app.name, 24))
        } else {
            format!("正在卸载「{}」…", util::truncate(&app.name, 24))
        };
        let kind = JobKind::Uninstall;
        let app_name = app.name.clone();
        log::write(&format!(
            "开始卸载: {app_name}（force={force}，silent={silent}）"
        ));
        self.spawn_job(kind, label, move |tx, ctx, skip| {
            let killed = procs.len();
            let send = |m: String| {
                let _ = tx.send(BgEvent::Log(m));
                ctx.request_repaint();
            };
            if !procs.is_empty() {
                let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
                send(format!("正在结束 {} 个相关进程…", pids.len()));
                uninstall::kill_pids(&pids);
                std::thread::sleep(Duration::from_millis(900));
            }
            send("正在记录卸载前系统快照…".to_string());
            let baseline = snapshot::capture();
            let res = uninstall::launch_and_wait(&launch, &app, &skip, &mut |m| send(m));
            match res {
                Ok(exit_code) => BgEvent::UninstallDone(Ok(UninstallOutcome {
                    app,
                    exit_code,
                    killed,
                    baseline: Some(baseline),
                })),
                Err(e) => BgEvent::UninstallDone(Err(e)),
            }
        });
    }

    fn start_clean(&mut self, mode: CleanMode, procs: Vec<ProcInfo>) {
        let Some(app) = self.current_app.clone() else {
            return;
        };
        let items: Vec<Leftover> = self.items.iter().filter(|i| i.checked).cloned().collect();
        if items.is_empty() {
            self.notice = Some(Notice::error("请先勾选要清理的残留项。"));
            return;
        }
        let label = match mode {
            CleanMode::Quarantine => format!("正在隔离并清理 {} 项残留…", items.len()),
            CleanMode::Permanent => format!("正在永久删除 {} 项残留…", items.len()),
        };
        let kind = JobKind::Clean;
        self.spawn_job(kind, label, move |tx, ctx, _skip| {
            if !procs.is_empty() {
                let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
                let _ = tx.send(BgEvent::Log(format!("正在结束 {} 个相关进程…", pids.len())));
                ctx.request_repaint();
                uninstall::kill_pids(&pids);
                std::thread::sleep(Duration::from_millis(600));
            }
            let report = clean::clean(&app, &items, mode);
            BgEvent::CleanDone(app, Ok(report))
        });
    }

    fn start_restore(&mut self, dir: PathBuf) {
        let label = format!(
            "正在从隔离区还原 {}…",
            util::truncate(
                &util::sanitize_filename(
                    dir.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                        .as_str()
                ),
                30
            )
        );
        let kind = JobKind::Restore;
        self.spawn_job(kind, label, move |_tx, _ctx, _skip| {
            let rep = quarantine::restore(&dir);
            BgEvent::RestoreDone(dir, rep)
        });
    }

    fn start_purge(&mut self, dir: PathBuf) {
        let label = "正在永久删除隔离备份…".to_string();
        let kind = JobKind::Purge;
        self.spawn_job(kind, label, move |_tx, _ctx, _skip| {
            let res = quarantine::purge(&dir);
            BgEvent::PurgeDone(dir, res)
        });
    }

    fn start_disk_scan(&mut self) {
        if self.job.is_some() {
            return;
        }
        self.disk_report = None;
        let label = "正在扫描 C 盘垃圾文件…".to_string();
        self.spawn_job(JobKind::DiskScan, label, move |_tx, _ctx, _skip| {
            let res = diskclean::scan();
            BgEvent::DiskScanDone(res)
        });
    }

    fn request_disk_clean(&mut self) {
        if self.job.is_some() {
            return;
        }
        let Some(scan) = &self.disk_scan else {
            self.notice = Some(Notice::error("请先扫描 C 盘垃圾。"));
            return;
        };
        let checked: Vec<&diskclean::JunkItem> = scan.items.iter().filter(|i| i.checked).collect();
        if checked.is_empty() {
            self.notice = Some(Notice::error("请先勾选要清理的项目。"));
            return;
        }
        let items = checked.len();
        let files: usize = checked.iter().map(|i| i.file_count).sum();
        let bytes: u64 = checked.iter().map(|i| i.size).sum();
        self.dialog_ack = false;
        self.dialog = Some(Dialog::DiskClean {
            items,
            files,
            bytes,
        });
    }

    fn start_disk_clean(&mut self) {
        let Some(scan) = &self.disk_scan else {
            return;
        };
        let items: Vec<diskclean::JunkItem> =
            scan.items.iter().filter(|i| i.checked).cloned().collect();
        if items.is_empty() {
            return;
        }
        let label = format!("正在清理 {} 项 C 盘垃圾…", items.len());
        self.spawn_job(JobKind::DiskClean, label, move |_tx, _ctx, _skip| {
            let report = diskclean::clean(&items);
            BgEvent::DiskCleanDone(report)
        });
    }

    // -----------------------------------------------------------------------
    // 磁盘空间分析
    // -----------------------------------------------------------------------

    /// 刷新固定磁盘列表（容量信息）。
    pub(super) fn refresh_drives(&mut self) {
        self.drives = space::drives();
    }

    /// 打开独立的「磁盘空间」页面。
    pub(super) fn open_space(&mut self) {
        self.show_space = true;
        self.show_disk_clean = false;
        self.refresh_drives();
        if self.space_drive.is_none() {
            self.space_drive = self
                .drives
                .iter()
                .find(|d| d.letter == "C:")
                .or_else(|| self.drives.first())
                .map(|d| d.letter.clone());
        }
        let mut restored = false;
        if self.space_scan.is_none()
            && let Some(letter) = self.space_drive.clone()
            && let Some(cached) = space::load_cached(&letter)
        {
            self.space_stamp = Some(cached.saved_at);
            self.space_scan = Some(cached.scan);
            restored = true;
        }
        if self.job.is_none()
            && (self.space_scan.is_none() || restored)
            && let Some(root) = self.selected_drive_root()
        {
            self.start_space_scan(root);
        }
    }

    /// 当前选中磁盘的根路径。
    pub(super) fn selected_drive_root(&self) -> Option<PathBuf> {
        self.space_drive.as_ref().and_then(|letter| {
            self.drives
                .iter()
                .find(|d| &d.letter == letter)
                .map(|d| d.root.clone())
        })
    }

    /// 切换磁盘并分析其根目录。
    pub(super) fn select_drive(&mut self, letter: String, root: PathBuf) {
        self.space_drive = Some(letter.clone());
        self.space_stamp = None;
        self.space_scan = None;
        if let Some(cached) = space::load_cached(&letter) {
            self.space_stamp = Some(cached.saved_at);
            self.space_scan = Some(cached.scan);
        }
        self.start_space_scan(root);
    }

    /// 取消当前空间扫描任务（若存在），并递增序号使旧任务事件失效。
    pub(super) fn cancel_space_job(&mut self) {
        if let Some(job) = &self.job
            && matches!(job.kind, JobKind::SpaceScan)
        {
            job.skip
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.job = None;
        }
        self.space_job_seq = self.space_job_seq.wrapping_add(1);
        self.space_scanning_path = None;
        self.space_partial.clear();
        self.space_progress = (0, 0, 0);
    }

    /// 分析某个目录的空间占用（命中缓存则直接展示；否则后台扫描并实时上报进度）。
    pub(super) fn start_space_scan(&mut self, path: PathBuf) {
        if let Some(hit) = self.space_cache.get(&path).cloned() {
            // 命中缓存：取消仍在进行的空间扫描，立即展示缓存结果。
            if self
                .job
                .as_ref()
                .map(|j| matches!(j.kind, JobKind::SpaceScan))
                .unwrap_or(false)
            {
                self.cancel_space_job();
            }
            self.space_scan = Some(hit);
            self.space_stamp = Some(util::now_string());
            self.space_scanning_path = None;
            return;
        }
        if self.job.is_some() {
            if self
                .job
                .as_ref()
                .map(|j| matches!(j.kind, JobKind::SpaceScan))
                .unwrap_or(false)
            {
                self.cancel_space_job();
            } else {
                return;
            }
        }
        space::log_scan_start(&path);
        self.space_job_seq = self.space_job_seq.wrapping_add(1);
        let seq = self.space_job_seq;
        self.space_scanning_path = Some(path.clone());
        self.space_partial.clear();
        self.space_progress = (0, 0, 0);
        let label = format!(
            "正在分析 {} 的空间占用…",
            util::truncate(&path.display().to_string(), 48)
        );
        let p = path.clone();
        self.spawn_job(JobKind::SpaceScan, label, move |tx, ctx, skip| {
            let tx = std::sync::Mutex::new(tx);
            let notify = |u: space::ScanUpdate| {
                if let Ok(t) = tx.lock() {
                    let _ = t.send(BgEvent::SpaceUpdate(seq, p.clone(), u));
                }
                ctx.request_repaint();
            };
            let out = space::scan_dir_deep_with(&p, skip.as_ref(), &notify);
            BgEvent::SpaceScanDone(seq, out)
        });
    }

    /// 使某个目录的缓存失效（用于刷新当前目录）。
    pub(super) fn invalidate_space_dir(&mut self, dir: &Path) {
        self.space_cache.remove(dir);
        // 同时丢弃上一轮扫描生成的直接子目录预览，避免刷新时命中旧预览。
        self.space_cache
            .retain(|p, _| p.parent() != Some(dir));
    }

    // -----------------------------------------------------------------------
    // 事件处理
    // -----------------------------------------------------------------------

    fn process_events(&mut self) {
        let events: Vec<BgEvent> = self.rx.try_iter().collect();
        for ev in events {
            match ev {
                BgEvent::Log(msg) => {
                    if let Some(job) = &mut self.job {
                        job.log.push(msg);
                        if job.log.len() > 200 {
                            job.log.drain(..100);
                        }
                    }
                }
                BgEvent::Fatal(msg) => {
                    self.job = None;
                    self.status = msg.clone();
                    self.notice = Some(Notice::error(msg));
                }
                BgEvent::ScanDone(app_id, res) => {
                    self.job = None;
                    log::write(&format!(
                        "扫描结束: {} 项残留，{} 条提示",
                        res.items.len(),
                        res.notes.len()
                    ));
                    let is_current = self
                        .current_app
                        .as_ref()
                        .map(|a| a.id == app_id)
                        .unwrap_or(false);
                    if !is_current {
                        log::write(&format!("忽略过期的扫描结果: {app_id}"));
                        continue;
                    }
                    let total = res.items.len();
                    let checked = res.items.iter().filter(|i| i.checked).count();
                    let bytes: u64 = res.items.iter().filter(|i| i.checked).map(|i| i.size).sum();
                    let notes = res.notes.len();
                    self.items = res.items;
                    self.notes = res.notes;
                    self.scanned = true;
                    self.scan_popup = true;
                    self.scan_app_id = Some(app_id);
                    log::write("弹出残留扫描结果窗口");
                    self.status = format!(
                        "扫描完成：发现 {total} 项残留，默认勾选 {checked} 项（约 {}）{}",
                        util::format_size(bytes),
                        if notes > 0 {
                            format!("，{notes} 条提示")
                        } else {
                            String::new()
                        }
                    );
                    // 清理后的复查自检：把复查结论追加到状态与提示上。
                    if self.verify_after_clean {
                        self.verify_after_clean = false;
                        let verdict = if total == 0 {
                            "复查：未发现残留。".to_string()
                        } else {
                            format!(
                                "复查：仍有 {total} 项残留（默认勾选 {checked} 项），可能是待重启删除项或无法清理项。"
                            )
                        };
                        log::write(&verdict);
                        self.status = verdict.clone();
                        self.notice = Some(if total == 0 {
                            Notice::info(verdict)
                        } else {
                            Notice::error(verdict)
                        });
                    }
                }
                BgEvent::UninstallDone(res) => {
                    self.job = None;
                    match res {
                        Ok(out) => {
                            log::write(&format!(
                                "卸载流程结束: {} 退出码={} 结束进程数={}",
                                out.app.name, out.exit_code, out.killed
                            ));
                            self.refresh_apps();
                            let still = self.all_apps.iter().any(|a| a.id == out.app.id);
                            if still {
                                self.selected_id = Some(out.app.id.clone());
                                if let Some(fresh) =
                                    self.all_apps.iter().find(|a| a.id == out.app.id)
                                {
                                    self.current_app = Some(fresh.clone());
                                }
                            } else {
                                self.selected_id = None;
                                self.current_app = Some(out.app.clone());
                            }
                            self.last_report = None;
                            let base = format!(
                                "「{}」的卸载程序已结束（退出码 {}）",
                                out.app.name, out.exit_code
                            );
                            self.notice = Some(if still {
                                Notice::info(format!(
                                    "{base}，但该软件仍出现在已安装列表中（可能被取消、需要重启或卸载未完成）。"
                                ))
                            } else {
                                Notice::info(format!("{base}，已从已安装列表移除。"))
                            });
                            self.status = format!("{base}，准备扫描残留…");
                            if self.auto_scan {
                                if let Some(app) = self.current_app.clone() {
                                    self.start_scan_with_baseline(app, out.baseline);
                                }
                            } else {
                                self.scan_app_id = None;
                                self.scanned = false;
                                self.scan_popup = false;
                                self.items.clear();
                                self.notes.clear();
                            }
                        }
                        Err(e) => {
                            log::write(&format!("卸载失败: {e}"));
                            self.status = "卸载程序执行失败".to_string();
                            self.notice = Some(Notice::error(format!("卸载失败：{e}")));
                        }
                    }
                }
                BgEvent::CleanDone(app, res) => {
                    self.job = None;
                    match res {
                        Ok(report) => {
                            self.refresh_apps();
                            self.refresh_quarantine();
                            let mode_label = match report.mode {
                                Some(CleanMode::Quarantine) => "隔离备份",
                                Some(CleanMode::Permanent) => "永久删除",
                                None => "清理",
                            };
                            let summary = format!(
                                "清理完成（{}）：成功 {} 项，释放约 {}；失败 {} 项，待重启删除 {} 项。",
                                mode_label,
                                report.removed,
                                util::format_size(report.bytes),
                                report.failed.len(),
                                report.pending_reboot.len()
                            );
                            self.status = summary.clone();
                            if report.failed.is_empty() {
                                self.notice = Some(Notice::info(summary));
                            } else {
                                self.notice =
                                    Some(Notice::error(format!("{summary} 失败原因见清理报告。")));
                            }
                            self.last_report = Some((app.id.clone(), report));
                            if self
                                .current_app
                                .as_ref()
                                .map(|a| a.id == app.id)
                                .unwrap_or(false)
                            {
                                self.verify_after_clean = true;
                                self.start_scan(app);
                            }
                        }
                        Err(e) => {
                            log::write(&format!("清理失败: {e}"));
                            self.status = "清理失败".to_string();
                            self.notice = Some(Notice::error(format!("清理失败：{e}")));
                        }
                    }
                }
                BgEvent::DiskScanDone(res) => {
                    self.job = None;
                    let total = res.items.len();
                    let checked = res.items.iter().filter(|i| i.checked).count();
                    let bytes: u64 = res.items.iter().filter(|i| i.checked).map(|i| i.size).sum();
                    let sum = format!(
                        "C 盘清理扫描完成：发现 {total} 项垃圾，默认勾选 {checked} 项（约 {}）。",
                        util::format_size(bytes)
                    );
                    self.status = sum.clone();
                    self.disk_scan = Some(res);
                    self.notice = Some(Notice::info(sum));
                }
                BgEvent::DiskCleanDone(report) => {
                    self.job = None;
                    let summary = format!(
                        "C 盘清理完成：成功 {} 项，删除 {} 个文件，释放约 {}；待重启删除 {} 项，失败 {} 项。",
                        report.removed_items,
                        report.removed_files,
                        util::format_size(report.freed_bytes),
                        report.pending_reboot.len(),
                        report.failed.len()
                    );
                    self.status = summary.clone();
                    self.notice = Some(if report.failed.is_empty() {
                        Notice::info(summary)
                    } else {
                        Notice::error(format!("{summary} 失败原因见清理报告。"))
                    });
                    self.disk_report = Some(report);
                    // 清理后自动重新扫描，刷新剩余垃圾列表。
                    if self.job.is_none() {
                        let label = "正在重新扫描 C 盘垃圾文件…".to_string();
                        self.spawn_job(JobKind::DiskScan, label, move |_tx, _ctx, _skip| {
                            BgEvent::DiskScanDone(diskclean::scan())
                        });
                    }
                }
                BgEvent::SpaceUpdate(seq, path, upd) => {
                    if seq != self.space_job_seq {
                        continue;
                    }
                    if self.space_scanning_path.as_deref() != Some(path.as_path()) {
                        continue;
                    }
                    match upd {
                        space::ScanUpdate::TopDone(entry) => {
                            if let Some(pos) =
                                self.space_partial.iter().position(|x| x.path == entry.path)
                            {
                                self.space_partial[pos] = entry;
                            } else {
                                self.space_partial.push(entry);
                            }
                        }
                        space::ScanUpdate::Progress { files, bytes, dirs } => {
                            self.space_progress = (files, bytes, dirs);
                        }
                    }
                }
                BgEvent::SpaceScanDone(seq, outcome) => {
                    // 过期或已取消的任务（序号不匹配）：不改动当前界面与任务状态。
                    if seq != self.space_job_seq {
                        continue;
                    }
                    self.job = None;
                    self.space_scanning_path = None;
                    self.space_partial.clear();
                    self.space_progress = (0, 0, 0);
                    if outcome.cancelled {
                        continue;
                    }
                    // 子目录预览先写入缓存，点击进入时直接命中山缓存。
                    for pv in outcome.preview {
                        self.space_cache.insert(pv.path.clone(), pv);
                    }
                    let res = outcome.scan;
                    // 盘符根目录的扫描结果持久化，下次打开页面时可先展示缓存。
                    if let Some(letter) = space::drive_letter_of(&res.path) {
                        let root = PathBuf::from(format!("{letter}:\\"));
                        if res.path == root {
                            space::save_cached(&letter, &res);
                        }
                    }
                    self.space_cache.insert(res.path.clone(), res.clone());
                    self.space_stamp = Some(util::now_string());
                    let denied = res.denied;
                    let summary = format!(
                        "空间分析完成：{}，共 {} 个文件，占用 {}。",
                        res.path.display(),
                        res.total_files,
                        util::format_size(res.total_size)
                    );
                    self.status = summary;
                    self.space_scan = Some(res);
                    if denied > 0 {
                        log::write(&format!("空间分析: {denied} 个子项无权限读取"));
                    }
                }
                BgEvent::RestoreDone(dir, rep) => {
                    self.job = None;
                    self.refresh_quarantine();
                    self.refresh_apps();
                    let name = dir
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if rep.failed.is_empty() {
                        let msg = format!("已从隔离区还原 {name}：成功还原 {} 项。", rep.restored);
                        self.status = msg.clone();
                        self.notice = Some(Notice::info(msg));
                    } else {
                        let first = rep
                            .failed
                            .first()
                            .map(|(n, e)| format!("{n}：{e}"))
                            .unwrap_or_default();
                        let msg = format!(
                            "还原 {name}：成功 {} 项，失败 {} 项（{}）。",
                            rep.restored,
                            rep.failed.len(),
                            util::truncate(&first, 80)
                        );
                        self.status = msg.clone();
                        self.notice = Some(Notice::error(msg));
                    }
                }
                BgEvent::PurgeDone(_dir, res) => {
                    self.job = None;
                    self.refresh_quarantine();
                    match res {
                        Ok(()) => {
                            let msg = "隔离备份已永久删除。".to_string();
                            self.status = msg.clone();
                            self.notice = Some(Notice::info(msg));
                        }
                        Err(e) => {
                            self.status = "删除隔离备份失败".to_string();
                            self.notice = Some(Notice::error(format!("删除隔离备份失败：{e}")));
                        }
                    }
                }
                BgEvent::UpdateChecked(res, manual) => {
                    match res {
                        Ok(Some(rel)) => {
                            log::write(&format!("发现新版本: {}", rel.tag));
                            self.update = UpdateState::Available(rel.clone());
                            if manual {
                                self.notice = Some(Notice::info(format!(
                                    "发现新版本 {}，点击顶栏「更新 {}」查看详情。",
                                    rel.tag, rel.version
                                )));
                                self.update_dialog = true;
                            }
                        }
                        Ok(None) => {
                            self.update = UpdateState::UpToDate;
                            if manual {
                                log::write("检查更新：已是最新版本");
                                self.notice = Some(Notice::info(format!(
                                    "当前已是最新版本（v{}）。",
                                    update::current_version()
                                )));
                            }
                        }
                        Err(e) => {
                            log::write(&format!("检查更新失败: {e}"));
                            if manual {
                                self.update = UpdateState::Error(e.clone());
                                self.notice = Some(Notice::error(format!(
                                    "检查更新失败：{e}。可手动在浏览器打开 https://github.com/wenjin-yang/deepclean/releases 下载。"
                                )));
                            } else {
                                // 启动时的静默检查失败就不打扰用户了
                                self.update = UpdateState::Idle;
                            }
                        }
                    }
                }
                BgEvent::UpdateDownloaded(rel, res) => match res {
                    Ok(path) => {
                        log::write(&format!("新版本已下载: {}", path.display()));
                        let msg = format!(
                            "新版本 {} 已下载完成，点击顶栏「更新 {}」完成安装。",
                            rel.tag, rel.version
                        );
                        self.update = UpdateState::Ready(rel, path);
                        self.notice = Some(Notice::info(msg));
                    }
                    Err(e) => {
                        log::write(&format!("下载新版本失败: {e}"));
                        self.update = UpdateState::Available(rel);
                        self.notice = Some(Notice::error(format!("下载更新失败：{e}")));
                    }
                },
            }
        }
    }

    // -----------------------------------------------------------------------
    // 用户操作
    // -----------------------------------------------------------------------

    fn select_app(&mut self, app: InstalledApp) {
        let same = self
            .current_app
            .as_ref()
            .map(|a| a.id == app.id)
            .unwrap_or(false);
        self.selected_id = Some(app.id.clone());
        if same {
            self.current_app = Some(app);
            return;
        }
        self.current_app = Some(app);
        self.show_disk_clean = false;
        self.show_space = false;
        self.items.clear();
        self.notes.clear();
        self.scanned = false;
        self.scan_popup = false;
        self.scan_app_id = None;
        self.last_report = None;
    }

    fn request_uninstall(&mut self, force: bool) {
        log::write(&format!(
            "请求卸载: force={force} app={:?} job={:?} dialog={:?}",
            self.current_app.as_ref().map(|a| a.name.clone()),
            self.job.as_ref().map(|j| format!("{:?}", j.kind)),
            self.dialog.is_some()
        ));
        if self.job.is_some() {
            log::write("忽略卸载请求：仍有后台任务在执行");
            return;
        }
        let Some(app) = self.current_app.clone() else {
            return;
        };
        let launch = uninstall::build(&app, self.silent_uninstall);
        // 卸载程序被手动删掉（安装目录已不存在）时，注册表里的卸载命令就是死的：
        // 直接退化成扫描清理，而不是抛一个“找不到路径”的错。
        if let Some(l) = &launch
            && l.program_missing()
        {
            log::write(&format!("卸载程序不存在: {}", l.program));
            self.notice = Some(Notice::info(format!(
                "「{}」的卸载程序已不存在（{}），已改为直接扫描残留。",
                app.name, l.program
            )));
            self.start_scan(app);
            return;
        }
        if launch.is_none() {
            if force {
                self.notice = Some(Notice::info(format!(
                    "「{}」未登记可用的卸载程序，已直接开始扫描残留。",
                    app.name
                )));
                self.start_scan(app);
            } else {
                self.notice = Some(Notice::error(
                    "该软件未登记卸载命令（UninstallString），无法调用官方卸载程序；可点击「强制卸载」直接扫描并清理残留。",
                ));
            }
            return;
        }
        let procs = uninstall::related_processes(&app);
        log::write(&format!("打开卸载确认对话框: {}", app.name));
        self.dialog = Some(Dialog::Uninstall { app, force, procs });
    }

    fn request_clean(&mut self, mode: CleanMode) {
        if self.job.is_some() {
            return;
        }
        let count = self.items.iter().filter(|i| i.checked).count();
        if count == 0 {
            self.notice = Some(Notice::error("请先勾选要清理的残留项。"));
            return;
        }
        let procs = self
            .current_app
            .as_ref()
            .map(uninstall::related_processes)
            .unwrap_or_default();
        self.dialog_ack = mode == CleanMode::Quarantine;
        self.dialog = Some(Dialog::Clean { mode, procs });
    }

    // -----------------------------------------------------------------------
    // 界面回归截图（仅 DEEPCLEAN_QA_SHOT 环境变量启用）
    // -----------------------------------------------------------------------

    fn qa_tick(&mut self, ctx: &egui::Context) {
        let Some(mut qa) = self.qa.take() else {
            return;
        };
        ctx.request_repaint();
        if qa.stage >= QA_SCENES.len() {
            if qa.frames == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            qa.frames += 1;
            self.qa = Some(qa);
            return;
        }
        if qa.frames == 0 {
            let _ = std::fs::create_dir_all(&qa.dir);
            self.qa_prepare(QA_SCENES[qa.stage].kind);
            self.qa_scroll = QA_SCENES[qa.stage].scroll;
        }
        qa.frames += 1;
        if qa.frames == 12 && !qa.requested {
            qa.requested = true;
            let path = qa.dir.join(format!("{}.bmp", QA_SCENES[qa.stage].name));
            let saved = qa.saved.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                let _ = qa_write_bmp(&path, &img);
                saved.store(true, Ordering::SeqCst);
                ctx2.request_repaint();
            });
        }
        if qa.requested && qa.saved.load(Ordering::SeqCst) && qa.frames >= 16 {
            qa.stage += 1;
            qa.frames = 0;
            qa.requested = false;
            qa.saved.store(false, Ordering::SeqCst);
        }
        self.qa = Some(qa);
    }

    fn qa_pick_app(&self) -> Option<InstalledApp> {
        let want =
            std::env::var("DEEPCLEAN_QA_APP").unwrap_or_else(|_| "Google Chrome".to_string());
        let lw = want.to_lowercase();
        self.all_apps
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(&want))
            .or_else(|| {
                self.all_apps
                    .iter()
                    .find(|a| a.name.to_lowercase().contains(&lw))
            })
            .or_else(|| {
                self.all_apps.iter().find(|a| {
                    !a.system_component
                        && !a.is_update
                        && !a.install_location.trim().is_empty()
                        && a.estimated_size_kb > 0
                })
            })
            .or_else(|| self.all_apps.first())
            .cloned()
    }

    fn qa_reset(&mut self) {
        self.search.clear();
        self.show_system = false;
        self.show_updates = false;
        self.selected_id = None;
        self.current_app = None;
        self.items.clear();
        self.notes.clear();
        self.scanned = false;
        self.scan_popup = false;
        self.scan_app_id = None;
        self.last_report = None;
        self.notice = None;
        self.dialog = None;
        self.dialog_ack = false;
        self.show_quarantine = false;
        self.show_disk_clean = false;
        self.show_space = false;
        self.drives.clear();
        self.space_drive = None;
        self.space_scan = None;
        self.space_cache.clear();
        self.space_scanning_path = None;
        self.space_partial.clear();
        self.space_progress = (0, 0, 0);
        self.space_stamp = None;
        self.space_job_seq = 0;
        self.disk_scan = None;
        self.disk_report = None;
        self.group_open = [true; 7];
        self.qa_scroll = 0.0;
        self.update = UpdateState::Idle;
        self.update_dialog = false;
        self.status = "在左侧选择软件开始卸载或扫描残留。".to_string();
    }

    fn qa_prepare(&mut self, stage: usize) {
        match stage {
            0 => {
                self.qa_reset();
            }
            1 => {
                self.qa_reset();
                if let Some(app) = self.qa_pick_app() {
                    self.select_app(app);
                }
            }
            2 | 3 | 4 | 6 | 7 | 8 => {
                if stage == 2 || stage == 8 {
                    self.qa_reset();
                    if let Some(app) = self.qa_pick_app() {
                        self.select_app(app);
                    }
                }
                let Some(app) = self.current_app.clone() else {
                    return;
                };
                match stage {
                    2 => {
                        self.notice = Some(Notice::info("已刷新软件列表。"));
                        self.items = qa_items(&app);
                        self.notes = qa_notes();
                        self.scanned = true;
                        self.scan_app_id = Some(app.id.clone());
                        self.last_report = Some((app.id.clone(), qa_report()));
                        self.status = format!(
                            "扫描完成：发现 {} 项残留，默认勾选 {} 项（约 {}），2 条提示",
                            self.items.len(),
                            self.items.iter().filter(|i| i.checked).count(),
                            util::format_size(
                                self.items
                                    .iter()
                                    .filter(|i| i.checked)
                                    .map(|i| i.size)
                                    .sum()
                            )
                        );
                    }
                    3 => {
                        self.notice = None;
                        self.dialog_ack = false;
                        self.dialog = Some(Dialog::Clean {
                            mode: CleanMode::Permanent,
                            procs: qa_procs(&app),
                        });
                    }
                    4 => {
                        self.dialog_ack = false;
                        self.dialog = Some(Dialog::Uninstall {
                            app: app.clone(),
                            force: true,
                            procs: qa_procs(&app),
                        });
                    }
                    6 => {
                        self.notice = None;
                        self.dialog = None;
                        self.show_quarantine = false;
                        self.items.clear();
                        self.notes.clear();
                        self.scanned = true;
                        self.scan_app_id = Some(app.id.clone());
                        self.last_report = Some((app.id.clone(), qa_report()));
                        self.status = "清理完成（隔离备份）：成功 5 项，释放约 132 MB；失败 1 项，待重启删除 1 项。".to_string();
                    }
                    7 => {
                        self.dialog_ack = false;
                        self.dialog = Some(Dialog::Restore {
                            entry: qa_quarantine_entries()[0].clone(),
                        });
                    }
                    8 => {
                        self.notice = None;
                        self.items = qa_items(&app);
                        self.notes = qa_notes();
                        self.scanned = true;
                        self.scan_app_id = Some(app.id.clone());
                        self.last_report = Some((app.id.clone(), qa_report()));
                        self.scan_popup = true;
                    }
                    _ => {}
                }
            }
            5 => {
                self.notice = None;
                self.dialog = None;
                self.quarantine = qa_quarantine_entries();
                self.show_quarantine = true;
            }
            9 => {
                self.qa_reset();
                self.update = UpdateState::Available(qa_release());
                self.update_dialog = true;
            }
            10..=12 => {
                self.qa_reset();
                self.show_disk_clean = true;
                self.disk_scan = Some(qa_disk_scan());
                match stage {
                    11 => {
                        self.dialog_ack = false;
                        if let Some(scan) = &self.disk_scan {
                            let checked: Vec<&diskclean::JunkItem> =
                                scan.items.iter().filter(|i| i.checked).collect();
                            self.dialog = Some(Dialog::DiskClean {
                                items: checked.len(),
                                files: checked.iter().map(|i| i.file_count).sum(),
                                bytes: checked.iter().map(|i| i.size).sum(),
                            });
                        }
                    }
                    12 => {
                        self.disk_report = Some(qa_disk_report());
                        if let Some(scan) = &mut self.disk_scan {
                            for it in &mut scan.items {
                                it.checked = false;
                            }
                        }
                    }
                    _ => {}
                }
            }
            13..=14 => {
                self.qa_reset();
                self.show_space = true;
                self.drives = qa_space_drives();
                self.space_drive = Some("C:".to_string());
                self.space_scan = Some(qa_space_scan());
                self.space_stamp = Some("2026-12-19 10:24:08".to_string());
            }
            _ => {}
        }
    }
}

impl eframe::App for App {
    /// 窗口背景交给系统材质（Mica/Acrylic）绘制，自身只叠加半透明表面。
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if !self.backdrop_applied {
            self.backdrop_applied = true;
            if let Some(hwnd) = winutil::window_hwnd(frame) {
                winutil::apply_backdrop(hwnd);
            }
        }
        self.process_events();
        self.qa_tick(ui.ctx());

        // 启动后静默检查一次更新（QA 截图模式下不联网）
        if !self.update_auto_checked {
            self.update_auto_checked = true;
            if self.qa.is_none() {
                self.spawn_update_check(false);
            }
        }

        let win_rect = ui.max_rect();
        self.top_bar(ui);
        self.app_list_panel(ui);
        self.central_panel(ui);
        // 底部边界线：与顶栏分隔线呼应，避免内容区在窗口底部“截断”而没有收口。
        ui.painter().hline(
            win_rect.x_range(),
            win_rect.bottom() - 0.5,
            Stroke::new(1.0, BORDER_STRONG),
        );

        // 隔离区管理窗口
        let ctx = self.ctx.clone();
        if self.show_quarantine {
            let mut close = false;
            let win = egui::Window::new("quarantine_manager")
                .id(egui::Id::unique("deepclean_quarantine_window"))
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .default_size([820.0, 560.0])
                .min_width(660.0)
                .min_height(360.0)
                .default_pos(ctx.content_rect().center())
                .pivot(Align2::CENTER_CENTER)
                .frame(
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .stroke(Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(8.0)
                        .inner_margin(Margin::same(16))
                        .shadow(SHADOW_FLOAT),
                )
                .show(&ctx, |ui| {
                    ui.style_mut().interaction.selectable_labels = false;
                    // 自定义标题栏：图标 + 标题 / 说明 + 备份数 + 关闭按钮
                    ui.horizontal(|ui| {
                        ui::paint_glow(
                            ui.painter(),
                            ui.cursor().min + vec2(19.0, 19.0),
                            34.0,
                            CYAN,
                            0.20,
                        );
                        paint_icon_tile(ui, Icon::Archive, 38.0, CYAN);
                        ui.add_space(2.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(bold("隔离区管理", 17.0, TEXT));
                            ui.label(label_text("隔离备份 · 还原 · 永久删除", 11.0, MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui::icon_button(ui, Icon::Close, 30.0, MUTED, TEXT)
                                .on_hover_text("关闭")
                                .clicked()
                            {
                                close = true;
                            }
                            badge_icon(
                                ui,
                                &format!("{} 份备份", self.quarantine.len()),
                                CYAN,
                                Icon::Archive,
                            );
                        });
                    });
                    ui.add_space(12.0);
                    let (line, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    paint_hgradient(ui.painter(), line, alpha(CYAN, 110), alpha(BORDER, 30));
                    ui.add_space(12.0);
                    self.quarantine_window_ui(ui);
                });
            let _ = win;
            if close {
                self.show_quarantine = false;
            }
        }

        // 残留扫描结果弹窗（扫描结束后自动出现）
        self.scan_popup_ui(&ctx);

        // 确认对话框
        self.dialogs_ui(&ctx);

        // 应用自身更新弹窗
        self.update_dialog_ui(&ctx);

        if self.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
    }
}
