//! 图形界面（egui / eframe 0.38）。

use std::path::PathBuf;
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
use crate::icons;
use crate::log;
use crate::model::{
    CleanMode, CleanReport, CleanTarget, InstalledApp, Leftover, LeftoverKind, QuarantineEntry,
    RestoreReport, Risk,
};
use crate::scan::{self, ScanResult};
use crate::ui::{
    self, ACCENT, ACCENT_LIGHT, BG_MAIN, BG_MAIN_BOTTOM, BG_MAIN_TOP, BG_SIDEBAR,
    BG_SIDEBAR_BOTTOM, BG_SIDEBAR_TOP, BG_TOP, BG_TOP_HI, BORDER,
    BORDER_STRONG, ButtonKind, CARD, CARD_ALT, CARD_HOVER, CARD_SELECTED, CYAN, FAINT, GREEN,
    Icon, INPUT_BG, LogoTextures, MUTED, ORANGE, RED, SHADOW_CARD, SHADOW_FLOAT, SURFACE, TEXT,
    TEXT_SOFT, VIOLET,
    action_button, alpha, badge, badge_icon, bold, bold_font, check_box, draw_icon, kind_color,
    kind_icon, label_text, mix, paint_app_avatar, paint_hgradient, paint_icon_tile,
    paint_icon_tile_rect, paint_progress_bar, paint_top_highlight, paint_vgradient,
    risk_color, small_action_button, stat_tile, text_button, toggle_chip,
};
use crate::uninstall::{self, ProcInfo};
use crate::update::{self, Release};
use crate::{apps, quarantine, util, winutil};

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

pub fn run() -> Result<(), String> {
    let mut size = [1140.0_f32, 740.0];
    if let Ok(s) = std::env::var("DEEPCLEAN_QA_SIZE")
        && let Some((w, h)) = s.split_once('x')
            && let (Ok(w), Ok(h)) = (w.trim().parse::<f32>(), h.trim().parse::<f32>()) {
                size = [w.max(1040.0), h.max(680.0)];
            }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DeepClean - 深度卸载与残留清理")
            .with_app_id("deepclean")
            .with_inner_size(size)
            .with_min_inner_size([1040.0, 680.0])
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
}

enum BgEvent {
    Log(String),
    UninstallDone(Result<UninstallOutcome, String>),
    ScanDone(String, ScanResult),
    CleanDone(InstalledApp, Result<CleanReport, String>),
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
    QaScene { name: "00_welcome", kind: 0, scroll: 0.0 },
    QaScene { name: "01_detail", kind: 1, scroll: 0.0 },
    QaScene { name: "02_scan_top", kind: 2, scroll: 0.0 },
    QaScene { name: "02b_scan_middle", kind: 2, scroll: 560.0 },
    QaScene { name: "02c_scan_bottom", kind: 2, scroll: 1450.0 },
    QaScene { name: "03_dialog_permanent", kind: 3, scroll: 0.0 },
    QaScene { name: "04_dialog_uninstall_force", kind: 4, scroll: 0.0 },
    QaScene { name: "05_quarantine", kind: 5, scroll: 0.0 },
    QaScene { name: "06_clean_report", kind: 6, scroll: 330.0 },
    QaScene { name: "08_scan_popup", kind: 8, scroll: 0.0 },
    QaScene { name: "07_dialog_restore", kind: 7, scroll: 0.0 },
    QaScene { name: "09_update_dialog", kind: 9, scroll: 0.0 },
];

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
            && let Some(fresh) = self.all_apps.iter().find(|a| a.id == cur.id) {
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
            && !self.all_apps.iter().any(|a| a.id == *sel) {
                self.selected_id = None;
            }
        self.notice = Some(Notice::info("已刷新软件列表。"));
    }

    fn start_scan(&mut self, app: InstalledApp) {
        self.scanned = false; self.scan_popup = false;
        self.items.clear();
        self.notes.clear();
        self.scan_app_id = Some(app.id.clone());
        let app_id = app.id.clone();
        log::write(&format!("开始扫描残留: {}（{}）", app.name, app.id));
        let label = format!("正在扫描「{}」的残留…", util::truncate(&app.name, 24));
        self.spawn_job(JobKind::Scan, label, move |_tx, _ctx, _skip| {
            let res = scan::scan(&app);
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
        self.scanned = false; self.scan_popup = false;
        self.scan_app_id = None;
        self.last_report = None;
        let label = if force {
            format!("正在强制卸载「{}」…", util::truncate(&app.name, 24))
        } else {
            format!("正在卸载「{}」…", util::truncate(&app.name, 24))
        };
        let kind = JobKind::Uninstall;
        let app_name = app.name.clone();
        log::write(&format!("开始卸载: {app_name}（force={force}，silent={silent}）"));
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
            let res = uninstall::launch_and_wait(&launch, &app, &skip, &mut |m| send(m));
            match res {
                Ok(exit_code) => BgEvent::UninstallDone(Ok(UninstallOutcome {
                    app,
                    exit_code,
                    killed,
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
                                    self.start_scan(app);
                                }
                            } else {
                                self.scan_app_id = None;
                                self.scanned = false; self.scan_popup = false;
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
        self.items.clear();
        self.notes.clear();
        self.scanned = false; self.scan_popup = false;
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
        let want = std::env::var("DEEPCLEAN_QA_APP").unwrap_or_else(|_| "Google Chrome".to_string());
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
        self.scanned = false; self.scan_popup = false;
        self.scan_app_id = None;
        self.last_report = None;
        self.notice = None;
        self.dialog = None;
        self.dialog_ack = false;
        self.show_quarantine = false;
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
            _ => {}
        }
    }


    // -----------------------------------------------------------------------
    // 顶栏
    // -----------------------------------------------------------------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut refresh_clicked = false;
        let mut open_quarantine = false;
        let mut open_log = false;
        let mut update_clicked = false;
        egui::Panel::top("top_bar")
            .frame(egui::Frame::NONE.fill(BG_TOP))
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = false;
                let full = ui.max_rect();
                paint_vgradient(ui.painter(), full, BG_TOP_HI, BG_TOP);
                ui.painter().hline(
                    full.x_range(),
                    full.bottom() - 0.5,
                    Stroke::new(1.0, BORDER),
                );
                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(16, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // 品牌标志
                            let (logo_rect, _) =
                                ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                            ui.painter().image(
                                self.logos.small.id(),
                                logo_rect.shrink(1.0),
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.add_space(2.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(bold("DeepClean", 16.0, TEXT));
                                ui.label(label_text(
                                    format!(
                                        "深度卸载与残留清理 · v{}",
                                        env!("CARGO_PKG_VERSION")
                                    ),
                                    10.5,
                                    MUTED,
                                ));
                            });
                            ui.add_space(12.0);
                            let (div_rect, _) =
                                ui.allocate_exact_size(vec2(1.0, 26.0), Sense::hover());
                            ui.painter().rect_filled(div_rect, 0.5, BORDER);
                            ui.add_space(4.0);
                            badge_icon(
                                ui,
                                &format!("已安装 {}", self.all_apps.len()),
                                ACCENT,
                                Icon::Apps,
                            )
                            .on_hover_text("注册表中读取到的已安装软件条目总数（含被筛选隐藏的条目）");

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if winutil::is_admin() {
                                    badge_icon(ui, "管理员权限", GREEN, Icon::ShieldCheck)
                                        .on_hover_text("已具备完整清理权限");
                                } else {
                                    badge_icon(ui, "普通权限", ORANGE, Icon::Shield)
                                        .on_hover_text(
                                            "未以管理员身份运行：Program Files、HKLM 注册表、服务、计划任务等清理可能失败。",
                                        );
                                }
                                ui.add_space(4.0);
                                if action_button(
                                    ui,
                                    Some(Icon::Refresh),
                                    "刷新列表",
                                    ButtonKind::Neutral,
                                    true,
                                )
                                .on_hover_text("重新读取注册表中的已安装软件列表")
                                .clicked()
                                {
                                    refresh_clicked = true;
                                }
                                ui.add_space(2.0);
                                if small_action_button(
                                    ui,
                                    Some(Icon::Folder),
                                    "打开日志",
                                    ButtonKind::Ghost,
                                    true,
                                )
                                .on_hover_text(log::log_path().display().to_string())
                                .clicked()
                                {
                                    open_log = true;
                                }
                                ui.add_space(2.0);
                                if small_action_button(
                                    ui,
                                    Some(Icon::Archive),
                                    &format!("隔离区管理 ({})", self.quarantine.len()),
                                    ButtonKind::AccentTinted,
                                    true,
                                )
                                .on_hover_text("查看、还原或永久删除隔离备份")
                                    .clicked()
                                {
                                    open_quarantine = true;
                                }
                                ui.add_space(2.0);
                                match &self.update {
                                    UpdateState::Checking => {
                                        small_action_button(
                                            ui,
                                            Some(Icon::Download),
                                            "检查中…",
                                            ButtonKind::Ghost,
                                            false,
                                        )
                                        .on_hover_text("正在查询 GitHub 上的最新版本…");
                                    }
                                    UpdateState::Available(rel)
                                    | UpdateState::Downloading(rel)
                                    | UpdateState::Ready(rel, _) => {
                                        let label = if matches!(
                                            self.update,
                                            UpdateState::Ready(_, _)
                                        ) {
                                            format!("安装更新 {}", rel.version)
                                        } else {
                                            format!("更新 {}", rel.version)
                                        };
                                        if small_action_button(
                                            ui,
                                            Some(Icon::Download),
                                            &label,
                                            ButtonKind::AccentTinted,
                                            true,
                                        )
                                        .on_hover_text(format!(
                                            "发现新版本 {}，点击查看更新内容",
                                            rel.tag
                                        ))
                                        .clicked()
                                        {
                                            update_clicked = true;
                                        }
                                    }
                                    _ => {
                                        if small_action_button(
                                            ui,
                                            Some(Icon::Refresh),
                                            "检查更新",
                                            ButtonKind::Ghost,
                                            true,
                                        )
                                        .on_hover_text("检查 GitHub 上是否有更新的 DeepClean 版本")
                                        .clicked()
                                        {
                                            update_clicked = true;
                                        }
                                    }
                                }
                                ui.add_space(8.0);

                                // 状态区：占据剩余宽度，过长自动省略
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    if let Some(job) = &self.job {
                                        ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                                        ui.add_space(2.0);
                                        ui.add(
                                            egui::Label::new(label_text(
                                                &job.label,
                                                12.5,
                                                ACCENT_LIGHT,
                                            ))
                                            .truncate()
                                            .selectable(false),
                                        )
                                        .on_hover_text(&job.label);
                                        ui.label(label_text(
                                            format!(
                                                "已用时 {}",
                                                util::format_duration(job.started.elapsed())
                                            ),
                                            12.0,
                                            MUTED,
                                        ));
                                        if matches!(job.kind, JobKind::Uninstall)
                                            && !job.skip.load(Ordering::Relaxed)
                                            && small_action_button(
                                                ui,
                                                Some(Icon::Bolt),
                                                "不再等待",
                                                ButtonKind::Warning,
                                                true,
                                            )
                                            .on_hover_text(
                                                "卸载主程序已退出但仍在等待其后台子进程时，点击可立即停止等待并开始扫描残留",
                                            )
                                            .clicked()
                                        {
                                            job.skip.store(true, Ordering::Relaxed);
                                        }
                                    } else {
                                        let dot_color = if self.current_app.is_some() {
                                            GREEN
                                        } else {
                                            ACCENT
                                        };
                                        let (r, _) = ui.allocate_exact_size(
                                            vec2(12.0, 12.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().circle_filled(r.center(), 3.2, dot_color);
                                        ui.add_space(2.0);
                                        ui.add(
                                            egui::Label::new(label_text(
                                                self.status.clone(),
                                                12.3,
                                                TEXT_SOFT,
                                            ))
                                            .truncate()
                                            .selectable(false),
                                        )
                                        .on_hover_text(&self.status);
                                    }
                                });
                            });
                        });
                    });
            });
        if refresh_clicked {
            self.on_refresh_clicked();
        }
        if open_quarantine {
            self.show_quarantine = true;
            self.refresh_quarantine();
        }
        if open_log {
            let dir = log::log_path()
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(util::log_dir);
            let _ = std::fs::create_dir_all(&dir);
            util::open_folder(&dir);
        }
        if update_clicked {
            let has_release = matches!(
                self.update,
                UpdateState::Available(_) | UpdateState::Downloading(_) | UpdateState::Ready(_, _)
            );
            if has_release {
                self.update_dialog = true;
            } else {
                self.spawn_update_check(true);
            }
        }
    }

    // -----------------------------------------------------------------------
    // 左侧软件列表
    // -----------------------------------------------------------------------

    fn search_box(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let height = 36.0;
        let (rect, bg_resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let id = ui.scope_id().with("deepclean_search_input");
        let focused = ui.memory(|m| m.has_focus(id));
        let has_text = !self.search.is_empty();
        let clear_rect = Rect::from_center_size(
            pos2(rect.right() - 19.0, rect.center().y),
            vec2(22.0, 22.0),
        );
        let clear_resp = ui.interact(clear_rect, ui.scope_id().with("search_clear"), Sense::click());
        let clear_hovered = has_text && clear_resp.hovered();

        let painter = ui.painter().clone();
        painter.rect_filled(rect, 4.0, INPUT_BG);
        painter.rect_stroke(
            rect,
            4.0,
            Stroke::new(
                if focused { 2.0 } else { 1.0 },
                if focused {
                    ACCENT
                } else if bg_resp.hovered() {
                    BORDER_STRONG
                } else {
                    BORDER
                },
            ),
            StrokeKind::Inside,
        );
        draw_icon(
            &painter,
            pos2(rect.left() + 19.0, rect.center().y),
            15.0,
            Icon::Search,
            if focused { ACCENT_LIGHT } else { MUTED },
            1.7,
        );

        // 左侧留图标位，右侧在有清除按钮时留白；文字左对齐
        let text_rect = Rect::from_min_max(
            pos2(rect.left() + 34.0, rect.top()),
            pos2(
                rect.right() - if has_text { 34.0 } else { 10.0 },
                rect.bottom(),
            ),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt("search_edit")
                .max_rect(text_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.style_mut().interaction.selectable_labels = false;
        let resp = child.add(
            egui::TextEdit::singleline(&mut self.search)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(Margin::symmetric(0, 6))
                .hint_text(RichText::new("搜索名称 / 发布者 / 版本").size(13.0).color(FAINT))
                .font(FontId::proportional(13.3))
                .text_color(TEXT)
                .align(Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY),
        );

        if has_text {
            if clear_hovered {
                painter.circle_filled(clear_rect.center(), 11.0, alpha(Color32::WHITE, 20));
            }
            draw_icon(
                &painter,
                clear_rect.center(),
                12.5,
                Icon::Close,
                if clear_hovered { TEXT } else { MUTED },
                1.7,
            );
            if clear_resp.clicked() {
                self.search.clear();
                resp.request_focus();
            }
        }
        if bg_resp.clicked() && !clear_resp.clicked() {
            resp.request_focus();
        }
    }

    fn app_list_panel(&mut self, ui: &mut egui::Ui) {
        let q = self.search.trim().to_lowercase();
        let show_system = self.show_system;
        let show_updates = self.show_updates;
        let filtered: Vec<usize> = self
            .all_apps
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                (!a.system_component || show_system)
                    && (!a.is_update || show_updates)
                    && (q.is_empty()
                        || a.name.to_lowercase().contains(&q)
                        || a.publisher.to_lowercase().contains(&q)
                        || a.version.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        let system_count = self.all_apps.iter().filter(|a| a.system_component).count();
        let update_count = self.all_apps.iter().filter(|a| a.is_update).count();

        let mut clicked: Option<usize> = None;
        let mut clear_selection = false;

        egui::Panel::left("app_panel")
            .resizable(true)
            .default_size(470.0)
            .min_size(390.0)
            .max_size(620.0)
            .frame(egui::Frame::NONE.fill(BG_SIDEBAR))
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = false;
                let full = ui.max_rect();
                paint_vgradient(ui.painter(), full, BG_SIDEBAR_TOP, BG_SIDEBAR_BOTTOM);
                ui::paint_glow(
                    ui.painter(),
                    pos2(full.left() + 30.0, full.top() + 4.0),
                    220.0,
                    ACCENT,
                    0.10,
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(full.left(), full.top()), vec2(full.width(), 1.0)),
                    0.0,
                    alpha(Color32::WHITE, 14),
                );
                ui.painter().vline(
                    full.right() - 0.5,
                    full.y_range(),
                    Stroke::new(1.0, BORDER),
                );
                egui::Frame::NONE
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 12,
                        bottom: 10,
                    })
                    .show(ui, |ui| {
                        // 标题行
                        ui.horizontal(|ui| {
                            paint_icon_tile(ui, Icon::Apps, 30.0, ACCENT);
                            ui.add_space(2.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(bold("已安装软件", 15.5, TEXT));
                                ui.label(label_text(
                                    format!(
                                        "显示 {} / 共 {} 项",
                                        filtered.len(),
                                        self.all_apps.len()
                                    ),
                                    11.0,
                                    MUTED,
                                ));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.selected_id.is_some()
                                    && small_action_button(
                                        ui,
                                        Some(Icon::Close),
                                        "取消选择",
                                        ButtonKind::Ghost,
                                        true,
                                    )
                                    .on_hover_text("返回欢迎页并清空当前扫描状态")
                                    .clicked()
                                {
                                    clear_selection = true;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        // 搜索框
                        self.search_box(ui);
                        ui.add_space(8.0);
                        // 筛选标签
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            toggle_chip(
                                ui,
                                &mut self.show_system,
                                "系统组件",
                                system_count,
                                ACCENT,
                            )
                            .on_hover_text("默认隐藏标记为 SystemComponent 的系统组件；开启后显示");
                            toggle_chip(ui, &mut self.show_updates, "更新", update_count, ACCENT)
                                .on_hover_text("默认隐藏系统补丁/更新条目；开启后显示");
                        });
                        ui.add_space(8.0);
                        let (line_rect, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                        ui.painter().rect_filled(line_rect, 0.0, BORDER);
                        ui.add_space(6.0);

                        if filtered.is_empty() {
                            ui.add_space(46.0);
                            ui.vertical_centered(|ui| {
                                paint_icon_tile(ui, Icon::Search, 54.0, FAINT);
                                ui.add_space(12.0);
                                ui.label(bold(
                                    if self.all_apps.is_empty() {
                                        "未读取到已安装软件"
                                    } else {
                                        "没有符合筛选条件的软件"
                                    },
                                    15.0,
                                    TEXT_SOFT,
                                ));
                                ui.add_space(4.0);
                                let hint = if self.all_apps.is_empty() {
                                    "尝试点击右上角「刷新列表」重新读取注册表。".to_string()
                                } else if !self.show_system || !self.show_updates {
                                    "提示：可开启上方的「系统组件 / 更新」筛选项查看被隐藏的条目，或清空搜索关键词。".to_string()
                                } else {
                                    "没有匹配当前关键词的软件，试试更换关键词。".to_string()
                                };
                                ui.add(
                                    egui::Label::new(label_text(hint, 12.2, MUTED))
                                        .wrap()
                                        .selectable(false),
                                );
                            });
                            return;
                        }

                        let selected_id = self.selected_id.clone();
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .id_salt("app_list_scroll")
                            .show_rows(ui, 56.0, filtered.len(), |ui, range| {
                                for pos in range {
                                    let idx = filtered[pos];
                                    let app = &self.all_apps[idx];
                                    let selected = selected_id.as_deref() == Some(app.id.as_str());
                                    let icon = self.icons.get(ui.ctx(), app, 34.0);
                                    let resp =
                                        app_row(ui, pos, app, selected, icon.as_ref());
                                    if resp.clicked() {
                                        clicked = Some(idx);
                                    }
                                }
                            });
                    });
            });

        if clear_selection {
            self.selected_id = None;
            self.current_app = None;
            self.items.clear();
            self.notes.clear();
            self.scanned = false; self.scan_popup = false;
            self.scan_app_id = None;
            self.last_report = None;
        } else if let Some(idx) = clicked {
            let app = self.all_apps[idx].clone();
            self.select_app(app);
        }
    }

    // -----------------------------------------------------------------------
    // 右侧主面板
    // -----------------------------------------------------------------------

    fn central_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG_MAIN))
            .show(ui, |ui| {
                let full = ui.max_rect();
                let painter = ui.painter().with_clip_rect(full);
                // 纵向渐变底色 + 两处柔和的极光。
                paint_vgradient(&painter, full, BG_MAIN_TOP, BG_MAIN_BOTTOM);
                ui::paint_glow(
                    &painter,
                    pos2(full.right() - 70.0, full.top() + 20.0),
                    420.0,
                    ACCENT,
                    0.13,
                );
                ui::paint_glow(
                    &painter,
                    pos2(full.left() + 90.0, full.bottom() - 10.0),
                    360.0,
                    VIOLET,
                    0.10,
                );
                ui::paint_glow(
                    &painter,
                    pos2(full.center().x, full.top() + full.height() * 0.45),
                    320.0,
                    CYAN,
                    0.035,
                );

                let inner = Rect::from_min_max(
                    pos2(full.left() + 22.0, full.top() + 14.0),
                    pos2(full.right() - 14.0, full.bottom() - 10.0),
                );
                let mut cui = ui.new_child(
                    UiBuilder::new()
                        .id_salt("central_content")
                        .max_rect(inner)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                cui.style_mut().interaction.selectable_labels = false;

                if self.notice.is_some() {
                    self.notice_banner(&mut cui);
                    cui.add_space(10.0);
                }

                let Some(app) = self.current_app.clone() else {
                    self.welcome_ui(&mut cui);
                    return;
                };
                let mut scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt("detail_scroll");
                if self.qa.is_some() {
                    scroll = scroll.vertical_scroll_offset(self.qa_scroll);
                }
                scroll.show(&mut cui, |ui| {
                    self.app_details_ui(ui, &app);
                });
            });
    }

    fn notice_banner(&mut self, ui: &mut egui::Ui) {
        let Some(n) = self.notice.clone() else {
            return;
        };
        let (color, icon) = if n.error {
            (RED, Icon::Alert)
        } else {
            (ACCENT, Icon::Info)
        };
        let width = ui.available_width();
        let text_color = if n.error {
            mix(RED, Color32::WHITE, 0.55)
        } else {
            TEXT_SOFT
        };
        let text_w = (width - 16.0 * 2.0 - 22.0 - 10.0 - 36.0).max(80.0);
        let galley = ui::layout_wrapped(
            ui.painter(),
            &n.text,
            FontId::proportional(12.8),
            text_color,
            text_w,
        );
        let content_h = galley.size().y.max(22.0);
        let height = content_h + 9.0 * 2.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let close_rect = Rect::from_center_size(
            pos2(rect.right() - 16.0 - 10.0, rect.center().y),
            vec2(22.0, 22.0),
        );
        let close_resp = ui.interact(close_rect, ui.scope_id().with("notice_close"), Sense::click());
        let p = ui.painter();
        if n.error {
            p.add(
                egui::epaint::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: alpha(RED, 32),
                }
                .as_shape(rect, 12.0),
            );
        }
        p.rect_filled(
            rect,
            12.0,
            if n.error {
                Color32::from_rgba_unmultiplied(64, 38, 38, 210)
            } else {
                Color32::from_rgba_unmultiplied(34, 50, 66, 210)
            },
        );
        p.rect_stroke(
            rect,
            12.0,
            Stroke::new(1.0, alpha(color, 105)),
            StrokeKind::Inside,
        );
        paint_top_highlight(p, rect, 12.0, 18);
        // 左侧强调条
        let bar = Rect::from_min_size(
            pos2(rect.left() + 6.0, rect.top() + 9.0),
            vec2(3.0, (rect.height() - 18.0).max(6.0)),
        );
        paint_vgradient(p, bar, color, color);
        draw_icon(
            p,
            pos2(rect.left() + 16.0 + 9.0, rect.center().y),
            17.0,
            icon,
            color,
            1.8,
        );
        let gy = rect.center().y - galley.size().y * 0.5;
        p.galley(pos2(rect.left() + 16.0 + 22.0 + 18.0, gy), galley, text_color);
        if close_resp.hovered() {
            p.circle_filled(close_rect.center(), 11.0, alpha(Color32::WHITE, 18));
        }
        draw_icon(
            p,
            close_rect.center(),
            12.0,
            Icon::Close,
            if close_resp.hovered() { TEXT } else { MUTED },
            1.7,
        );
        if close_resp.clicked() {
            self.notice = None;
        }
    }

    fn welcome_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt("welcome_scroll")
            .show(ui, |ui| {
                let avail = ui.available_width();
                ui.add_space(6.0);

                // 品牌 Hero（紧凑排版，确保整页在一屏内展示完）
                let (logo_rect, _) = ui.allocate_exact_size(vec2(avail, 72.0), Sense::hover());
                let center = logo_rect.center();
                {
                    let p = ui.painter();
                    p.image(
                        self.logos.large.id(),
                        Rect::from_center_size(center, vec2(56.0, 56.0)),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // 双色标题 Deep + Clean
                let (title_rect, _) =
                    ui.allocate_exact_size(vec2(avail, 36.0), Sense::hover());
                {
                    let p = ui.painter();
                    let g1 = p.layout_no_wrap(
                        "Deep".to_owned(),
                        bold_font(27.0),
                        Color32::PLACEHOLDER,
                    );
                    let g2 = p.layout_no_wrap(
                        "Clean".to_owned(),
                        bold_font(27.0),
                        Color32::PLACEHOLDER,
                    );
                    let total_w = g1.size().x + g2.size().x;
                    let x0 = title_rect.center().x - total_w * 0.5;
                    let y0 = title_rect.center().y - g1.size().y * 0.5;
                    p.galley(pos2(x0, y0), g1, TEXT);
                    p.galley(pos2(x0 + total_w - g2.size().x, y0), g2, TEXT);
                }
                // 副标题
                let (tag_rect, _) =
                    ui.allocate_exact_size(vec2(avail, 20.0), Sense::hover());
                {
                    let p = ui.painter();
                    let tag = p.layout_no_wrap(
                        "深度卸载 · 残留扫描 · 隔离备份 · 一键还原".to_owned(),
                        FontId::proportional(13.0),
                        Color32::PLACEHOLDER,
                    );
                    p.galley(
                        pos2(
                            tag_rect.center().x - tag.size().x * 0.5,
                            tag_rect.center().y - tag.size().y * 0.5,
                        ),
                        tag,
                        MUTED,
                    );
                }
                ui.add_space(4.0);
                ui.vertical_centered(|ui| {
                    let badges: [(&str, Color32, Icon); 3] = [
                        ("官方卸载", ACCENT, Icon::Bolt),
                        ("只读扫描", ACCENT, Icon::Radar),
                        ("隔离可还原", ACCENT, Icon::ShieldCheck),
                    ];
                    let gap = 8.0;
                    let widths: Vec<f32> = badges
                        .iter()
                        .map(|(text, _, _)| {
                            let g = ui.painter().layout_no_wrap(
                                (*text).to_owned(),
                                bold_font(10.8),
                                Color32::PLACEHOLDER,
                            );
                            g.size().x + 11.0 + 4.0 + 14.0
                        })
                        .collect();
                    let total: f32 =
                        widths.iter().sum::<f32>() + gap * (badges.len() as f32 - 1.0);
                    ui.allocate_ui_with_layout(
                        vec2(total, 22.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (text, color, icon) in badges {
                                badge_icon(ui, text, color, icon);
                            }
                        },
                    );
                });
                ui.add_space(14.0);

                // 2×2 步骤卡片
                let steps: [(&str, &str, Icon, Color32); 4] = [
                    (
                        "选择软件",
                        "在左侧列表点击软件，右侧显示发布者、版本、安装目录与卸载命令。",
                        Icon::Apps,
                        ACCENT,
                    ),
                    (
                        "运行卸载",
                        "点击「卸载软件」调用官方卸载程序；「强制卸载」先结束相关进程，无法卸载时转为扫描。",
                        Icon::Bolt,
                        ACCENT,
                    ),
                    (
                        "扫描残留",
                        "扫描文件、快捷方式、注册表、服务、计划任务、临时文件等残留。",
                        Icon::Radar,
                        ACCENT,
                    ),
                    (
                        "确认清理",
                        "默认只勾选低风险项；隔离清理可随时还原，永久删除不可恢复。",
                        Icon::ShieldCheck,
                        ACCENT,
                    ),
                ];
                // 2×2 步骤卡片 + 安全机制横条：统一网格宽度，随窗口缩放始终左右对齐
                let gap = 12.0;
                let grid_w = ui.available_width().min(840.0);
                let grid_x = ui.cursor().min.x + ((ui.available_width() - grid_w) * 0.5).max(0.0);
                let card_w = ((grid_w - gap) * 0.5).max(60.0);
                let pad = 12.0;
                let desc_w = (card_w - pad * 2.0).max(60.0);
                let desc_h = steps
                    .iter()
                    .map(|s| {
                        ui::layout_wrapped(
                            ui.painter(),
                            s.1,
                            FontId::proportional(12.0),
                            MUTED,
                            desc_w,
                        )
                        .size()
                        .y
                    })
                    .fold(0.0f32, f32::max);
                let card_h = pad + 32.0 + 10.0 + desc_h + pad;
                let (grid_rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), card_h * 2.0 + gap),
                    Sense::hover(),
                );
                for i in 0..4 {
                    let col = i % 2;
                    let row = i / 2;
                    let x = grid_x + col as f32 * (card_w + gap);
                    let y = grid_rect.top() + row as f32 * (card_h + gap);
                    let rect = Rect::from_min_size(pos2(x, y), vec2(card_w, card_h));
                    step_card(
                        ui,
                        rect,
                        &format!("0{}", i + 1),
                        steps[i].0,
                        steps[i].1,
                        steps[i].2,
                        steps[i].3,
                    );
                }
                ui.add_space(12.0);

                // 安全机制横条（与上方网格同宽对齐，详情在悬停提示中）
                {
                    let pad_x = 14.0;
                    let pad_y = 10.0;
                    let text_w = (grid_w - pad_x * 2.0 - 32.0 - 12.0).max(60.0);
                    let title_g = ui.painter().layout_no_wrap(
                        "安全机制".to_owned(),
                        bold_font(13.2),
                        GREEN,
                    );
                    let desc_g = ui::layout_wrapped(
                        ui.painter(),
                        "系统关键路径与注册表容器始终受保护；隔离区备份可逐项还原，被占用的文件安排重启后删除。",
                        FontId::proportional(11.8),
                        MUTED,
                        text_w,
                    );
                    let text_h = title_g.size().y + 3.0 + desc_g.size().y;
                    let bar_h = text_h.max(32.0) + pad_y * 2.0;
                    let (bar_area, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), bar_h),
                        Sense::hover(),
                    );
                    let rect = Rect::from_min_size(
                        pos2(grid_x, bar_area.top()),
                        vec2(grid_w, bar_h),
                    );
                    let resp = ui.interact(
                        rect,
                        ui.scope_id().with("welcome_safety_bar"),
                        Sense::hover(),
                    );
                    let p = ui.painter();
                    p.rect_filled(rect, 6.0, CARD_ALT);
                    p.rect_stroke(
                        rect,
                        6.0,
                        Stroke::new(1.0, BORDER),
                        StrokeKind::Inside,
                    );
                    let tile_rect = Rect::from_min_size(
                        pos2(rect.left() + pad_x, rect.center().y - 16.0),
                        vec2(32.0, 32.0),
                    );
                    paint_icon_tile_rect(p, tile_rect, Icon::ShieldCheck, GREEN);
                    let tx = tile_rect.right() + 12.0;
                    let ty = rect.center().y - text_h * 0.5;
                    p.galley(pos2(tx, ty), title_g.clone(), GREEN);
                    p.galley(pos2(tx, ty + title_g.size().y + 3.0), desc_g, MUTED);
                    resp.on_hover_text(
                        "系统关键路径（Windows、System32、Program Files 根目录、Desktop 等）与关键注册表容器（SOFTWARE、Classes、Run 键本身等）始终受保护，不会被删除。\n隔离区位于 %LOCALAPPDATA%\\DeepClean\\Quarantine，每个备份附带 manifest.json 清单，可逐项还原；被占用的文件会安排在下次重启后删除，并在清理报告中标注。",
                    );
                }
                ui.add_space(8.0);
            });
    }

    fn app_details_ui(&mut self, ui: &mut egui::Ui, app: &InstalledApp) {
        let busy = self.job.is_some();
        let still_listed = self.all_apps.iter().any(|a| a.id == app.id);

        // ----- Hero 卡片 -----
        let hero_icon = self.icons.get(ui.ctx(), app, 64.0);
        let hero_resp = egui::Frame::NONE
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(8.0)
            .inner_margin(Margin::same(16))
            .shadow(SHADOW_CARD)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    if let Some(tex) = &hero_icon {
                        ui.painter().image(
                            tex.id(),
                            rect.shrink(2.0),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        paint_app_avatar(ui.painter(), rect, &app.name, true);
                    }
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.add(
                            egui::Label::new(bold(app.name.clone(), 22.5, TEXT))
                                .wrap()
                                .selectable(false),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                            if app.is_msi {
                                badge(ui, "MSI", ACCENT);
                            }
                            if app.system_component {
                                badge_icon(ui, "系统组件", MUTED, Icon::Gear);
                            }
                            if app.is_update {
                                badge_icon(ui, "更新", MUTED, Icon::Refresh);
                            }
                            if still_listed {
                                badge_icon(ui, "在已安装列表中", GREEN, Icon::CheckCircle);
                            } else {
                                badge_icon(ui, "已从安装列表移除", ORANGE, Icon::Alert);
                            }
                        });
                    });
                });
            });
        paint_top_highlight(
            ui.painter(),
            hero_resp.response.rect,
            16.0,
            30,
        );
        ui.add_space(12.0);

        // ----- 统计小卡片 -----
        let gap = 10.0;
        let tile_w = ((ui.available_width() - gap * 3.0) / 4.0).max(96.0);
        let publisher = if app.publisher.trim().is_empty() {
            "-".to_string()
        } else {
            app.publisher.clone()
        };
        let version = if app.version.trim().is_empty() {
            "-".to_string()
        } else {
            app.version.clone()
        };
        let size_text = app.size_text();
        let date_text = if app.install_date.trim().is_empty() {
            "-".to_string()
        } else {
            format_install_date(&app.install_date)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            stat_tile(ui, tile_w, Icon::Building, VIOLET, "发布者", &publisher)
                .on_hover_text(if app.publisher.trim().is_empty() {
                    "未登记发布者".to_string()
                } else {
                    app.publisher.clone()
                });
            stat_tile(ui, tile_w, Icon::Tag, CYAN, "版本", &version)
                .on_hover_text(format!("版本：{version}"));
            stat_tile(ui, tile_w, Icon::Box, ORANGE, "占用空间", &size_text)
                .on_hover_text("来自注册表 EstimatedSize，可能与实际占用略有出入");
            stat_tile(ui, tile_w, Icon::Calendar, GREEN, "安装日期", &date_text)
                .on_hover_text(if app.install_date.trim().is_empty() {
                    "未登记安装日期".to_string()
                } else {
                    format!("原始值：{}", app.install_date)
                });
        });
        ui.add_space(12.0);

        // ----- 操作栏 -----
        let mut do_uninstall = false;
        let mut do_force = false;
        let mut do_scan = false;
        let action_resp = egui::Frame::NONE
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(6.0)
            .inner_margin(Margin::symmetric(14, 11))
            .shadow(SHADOW_CARD)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if action_button(ui, Some(Icon::Trash), "卸载软件", ButtonKind::Primary, !busy)
                        .on_hover_text("调用软件自带的官方卸载程序；完成后按设置自动扫描残留")
                        .clicked()
                    {
                        do_uninstall = true;
                    }
                    if action_button(ui, Some(Icon::Bolt), "强制卸载", ButtonKind::Warning, !busy)
                        .on_hover_text(
                            "先结束相关进程再运行官方卸载程序；若未登记卸载程序或无法卸载，则直接扫描残留",
                        )
                        .clicked()
                    {
                        do_force = true;
                    }
                    if action_button(ui, Some(Icon::Radar), "仅扫描残留", ButtonKind::Neutral, !busy)
                        .on_hover_text(
                            "不运行卸载程序，只读扫描该软件目前在系统中的残留，不修改任何内容",
                        )
                        .clicked()
                    {
                        do_scan = true;
                    }
                    let (sep_rect, _) =
                        ui.allocate_exact_size(vec2(1.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(sep_rect, 0.5, BORDER);
                    ui.add_enabled_ui(!busy, |ui| {
                        check_box(ui, &mut self.silent_uninstall, "静默卸载").on_hover_text(
                            "优先使用 QuietUninstallString；MSI 使用 msiexec /qn。部分卸载程序不支持静默参数。",
                        );
                        check_box(ui, &mut self.auto_scan, "卸载后自动扫描");
                    });
                });
            });
        paint_top_highlight(ui.painter(), action_resp.response.rect, 14.0, 20);
        if do_uninstall {
            self.request_uninstall(false);
            return;
        }
        if do_force {
            self.request_uninstall(true);
            return;
        }
        if do_scan {
            let a = app.clone();
            self.start_scan(a);
            return;
        }
        ui.add_space(12.0);

        // ----- 安装信息卡片 -----
        let info_resp = egui::Frame::NONE
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(6.0)
            .inner_margin(Margin::same(16))
            .shadow(SHADOW_CARD)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_header(
                    ui,
                    Icon::Info,
                    ACCENT,
                    "安装信息",
                    Some("来自注册表 Uninstall 项"),
                );
                ui.add_space(10.0);
                let loc = app.install_location.trim().trim_matches('"');
                let loc_exists = !loc.is_empty() && std::path::Path::new(loc).exists();
                if info_code_row(
                    ui,
                    "安装目录",
                    if loc.is_empty() { None } else { Some(loc) },
                    TEXT_SOFT,
                    if loc_exists {
                        Some(("打开", Icon::Folder))
                    } else {
                        None
                    },
                ) {
                    util::open_folder(std::path::Path::new(loc));
                }
                ui.add_space(8.0);
                let uninstall_str = app.uninstall_string.trim();
                info_code_row(
                    ui,
                    "卸载命令",
                    if uninstall_str.is_empty() {
                        None
                    } else {
                        Some(app.uninstall_string.as_str())
                    },
                    TEXT_SOFT,
                    None,
                );
                ui.add_space(8.0);
                if !app.quiet_uninstall_string.trim().is_empty() {
                    info_code_row(
                        ui,
                        "静默卸载",
                        Some(app.quiet_uninstall_string.as_str()),
                        TEXT_SOFT,
                        None,
                    );
                    ui.add_space(8.0);
                }
                let key = app.uninstall_key_full();
                info_code_row(ui, "注册表项", Some(key.as_str()), FAINT, None);
            });
        paint_top_highlight(ui.painter(), info_resp.response.rect, 14.0, 20);
        ui.add_space(14.0);

        // ----- 残留扫描 -----
        self.scan_section_ui(ui, app, true);
    }

    fn scan_section_ui(&mut self, ui: &mut egui::Ui, app: &InstalledApp, show_header: bool) {
        if show_header {
            section_header(
                ui,
                Icon::Radar,
                CYAN,
                "残留扫描",
                Some("只读扫描 · 不会修改任何内容"),
            );
            ui.add_space(10.0);
        }

        // 后台任务进行中的提示
        if let Some(job) = &self.job {
            let progress = match &job.kind {
                JobKind::Scan | JobKind::Clean => {
                    Some((job.label.clone(), job.log.last().cloned()))
                }
                JobKind::Uninstall => Some((
                    "正在等待卸载程序结束，完成后将自动扫描残留…".to_string(),
                    job.log.last().cloned(),
                )),
                _ => None,
            };
            if let Some((label, last)) = progress {
                egui::Frame::NONE
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, alpha(ACCENT, 95)))
                    .corner_radius(6.0)
                    .inner_margin(Margin::symmetric(16, 14))
                    .shadow(SHADOW_CARD)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui::paint_glow(
                                ui.painter(),
                                ui.cursor().min + vec2(9.0, 9.0),
                                26.0,
                                ACCENT,
                                0.22,
                            );
                            ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.label(bold(label, 13.5, ACCENT_LIGHT));
                                if let Some(l) = last {
                                    ui.add(
                                        egui::Label::new(label_text(l, 11.5, MUTED))
                                            .wrap()
                                            .selectable(false),
                                    );
                                }
                            });
                        });
                    });
                return;
            }
        }

        let has_result_for_app =
            self.scanned && self.scan_app_id.as_deref() == Some(app.id.as_str());
        if !has_result_for_app {
            let empty_resp = egui::Frame::NONE
                .fill(CARD_ALT)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::same(16))
                .shadow(SHADOW_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui::paint_glow(
                            ui.painter(),
                            ui.cursor().min + vec2(20.0, 20.0),
                            34.0,
                            CYAN,
                            0.18,
                        );
                        paint_icon_tile(ui, Icon::Radar, 40.0, CYAN);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(bold("尚未扫描该软件的残留", 14.0, TEXT));
                            ui.add(
                                egui::Label::new(label_text(
                                    "建议先点击「卸载软件」运行官方卸载程序，卸载完成后会自动扫描残留。也可以点击「仅扫描残留」以只读方式查看当前系统中与它相关的文件、注册表、服务和计划任务。",
                                    12.8,
                                    MUTED,
                                ))
                                .wrap()
                                .selectable(false),
                            );
                        });
                    });
                });
            paint_top_highlight(ui.painter(), empty_resp.response.rect, 14.0, 18);
            ui.add_space(16.0);
            return;
        }

        let total = self.items.len();
        let checked_count = self.items.iter().filter(|i| i.checked).count();
        let checked_bytes: u64 = self
            .items
            .iter()
            .filter(|i| i.checked)
            .map(|i| i.size)
            .sum();
        let all_bytes: u64 = self.items.iter().map(|i| i.size).sum();
        let busy = self.job.is_some();

        // 未发现残留
        if total == 0 {
            let ok_resp = egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, alpha(GREEN, 95)))
                .corner_radius(6.0)
                .inner_margin(Margin::same(16))
                .shadow(SHADOW_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui::paint_glow(
                            ui.painter(),
                            ui.cursor().min + vec2(21.0, 21.0),
                            36.0,
                            GREEN,
                            0.20,
                        );
                        paint_icon_tile(ui, Icon::CheckCircle, 42.0, GREEN);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(bold("未发现残留", 14.5, GREEN));
                            ui.add(
                                egui::Label::new(label_text(
                                    "扫描没有发现该软件遗留的文件、注册表项、服务或计划任务。系统可能已清理干净。",
                                    12.8,
                                    TEXT_SOFT,
                                ))
                                .wrap()
                                .selectable(false),
                            );
                        });
                    });
                });
            paint_top_highlight(ui.painter(), ok_resp.response.rect, 14.0, 22);
            ui.add_space(10.0);
            if small_action_button(ui, Some(Icon::Refresh), "重新扫描", ButtonKind::Neutral, !busy)
                .clicked()
            {
                let a = app.clone();
                self.start_scan(a);
            }
            ui.add_space(6.0);
            let report = self
                .last_report
                .as_ref()
                .filter(|(id, _)| id == &app.id)
                .map(|(_, r)| r.clone());
            if let Some(rep) = &report {
                render_report(ui, rep);
            }
            ui.add_space(16.0);
            return;
        }

        // ----- 概览卡片 -----
        let mut do_quarantine = false;
        let mut do_permanent = false;
        let mut do_rescan = false;
        let mut select_all = false;
        let mut select_none = false;
        let mut select_low = false;
        let overview_resp = egui::Frame::NONE
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(6.0)
            .inner_margin(Margin::same(16))
            .shadow(SHADOW_CARD)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if show_header {
                    ui.horizontal(|ui| {
                        ui::paint_glow(
                            ui.painter(),
                            ui.cursor().min + vec2(19.0, 19.0),
                            32.0,
                            CYAN,
                            0.18,
                        );
                        paint_icon_tile(ui, Icon::Radar, 38.0, CYAN);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                                ui.label(bold(format!("发现 {total} 项残留"), 15.5, TEXT));
                                badge_icon(ui, &format!("已选 {checked_count} 项"), GREEN, Icon::Check);
                                badge_icon(
                                    ui,
                                    &format!("已选约 {}", util::format_size(checked_bytes)),
                                    ACCENT,
                                    Icon::Box,
                                );
                                badge(ui, &format!("总计 {}", util::format_size(all_bytes)), MUTED);
                            });
                            ui.label(label_text(
                                "默认勾选低风险精确匹配项；中高风险项请逐项确认后再勾选。",
                                11.8,
                                MUTED,
                            ));
                        });
                    });
                    ui.add_space(10.0);
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                        badge_icon(ui, &format!("已选 {checked_count} 项"), GREEN, Icon::Check);
                        badge_icon(
                            ui,
                            &format!("已选约 {}", util::format_size(checked_bytes)),
                            ACCENT,
                            Icon::Box,
                        );
                        badge(ui, &format!("总计 {}", util::format_size(all_bytes)), MUTED);
                    });
                    ui.add_space(6.0);
                    ui.label(label_text(
                        "默认勾选低风险精确匹配项；中高风险项请逐项确认后再勾选。",
                        11.8,
                        MUTED,
                    ));
                    ui.add_space(8.0);
                }
                // 已选比例条
                let ratio = if all_bytes > 0 {
                    checked_bytes as f32 / all_bytes as f32
                } else {
                    checked_count as f32 / total.max(1) as f32
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let pct_w = 44.0;
                    let bar_w = (ui.available_width() - pct_w).max(60.0);
                    let (bar_rect, bar_resp) =
                        ui.allocate_exact_size(vec2(bar_w, 8.0), Sense::hover());
                    paint_progress_bar(
                        ui.painter(),
                        bar_rect,
                        ratio,
                        CARD_ALT,
                        ACCENT,
                    );
                    bar_resp.on_hover_text("已选残留占全部残留的空间比例");
                    ui.add(
                        egui::Label::new(bold(
                            format!("{:.0}%", ratio.clamp(0.0, 1.0) * 100.0),
                            11.8,
                            ACCENT_LIGHT,
                        ))
                        .selectable(false),
                    );
                });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if action_button(
                        ui,
                        Some(Icon::ShieldCheck),
                        &format!("隔离并清理 ({checked_count})"),
                        ButtonKind::Success,
                        checked_count > 0 && !busy,
                    )
                    .on_hover_text("先备份到隔离区再从原位置移除，之后可在「隔离区管理」中还原")
                    .clicked()
                    {
                        do_quarantine = true;
                    }
                    if action_button(
                        ui,
                        Some(Icon::Trash),
                        &format!("永久删除 ({checked_count})"),
                        ButtonKind::TintedDanger,
                        checked_count > 0 && !busy,
                    )
                    .on_hover_text("直接永久删除所选残留，不保留备份，不可恢复")
                    .clicked()
                    {
                        do_permanent = true;
                    }
                    if action_button(ui, Some(Icon::Refresh), "重新扫描", ButtonKind::Neutral, !busy)
                        .clicked()
                    {
                        do_rescan = true;
                    }
                    let (sep_rect, _) =
                        ui.allocate_exact_size(vec2(1.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(sep_rect, 0.5, BORDER);
                    if text_button(ui, "全选", ACCENT_LIGHT).clicked() {
                        select_all = true;
                    }
                    if text_button(ui, "全不选", MUTED).clicked() {
                        select_none = true;
                    }
                    if text_button(ui, "仅低风险", ACCENT_LIGHT)
                        .on_hover_text("只勾选低风险（精确匹配）的项目，取消勾选中高风险项目")
                        .clicked()
                    {
                        select_low = true;
                    }
                });
            });
        paint_top_highlight(ui.painter(), overview_resp.response.rect, 14.0, 22);
        if select_all {
            for it in &mut self.items {
                it.checked = true;
            }
        }
        if select_none {
            for it in &mut self.items {
                it.checked = false;
            }
        }
        if select_low {
            for it in &mut self.items {
                it.checked = it.risk == Risk::Low;
            }
        }
        if do_quarantine {
            self.request_clean(CleanMode::Quarantine);
            return;
        }
        if do_permanent {
            self.request_clean(CleanMode::Permanent);
            return;
        }
        if do_rescan {
            let a = app.clone();
            self.start_scan(a);
            return;
        }
        ui.add_space(10.0);

        // 说明/提示
        if !self.notes.is_empty() {
            let notes = self.notes.clone();
            let notes_resp = egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, alpha(ORANGE, 75)))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (i, n) in notes.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                            draw_icon(ui.painter(), r.center(), 14.0, Icon::Info, ORANGE, 1.6);
                            ui.add(
                                egui::Label::new(label_text(
                                    n,
                                    12.0,
                                    mix(ORANGE, Color32::WHITE, 0.28),
                                ))
                                .wrap()
                                .selectable(false),
                            );
                        });
                        if i + 1 < notes.len() {
                            ui.add_space(2.0);
                        }
                    }
                });
            paint_top_highlight(ui.painter(), notes_resp.response.rect, 12.0, 16);
            ui.add_space(10.0);
        }

        // 分组列表
        let kinds = [
            LeftoverKind::Directory,
            LeftoverKind::File,
            LeftoverKind::Shortcut,
            LeftoverKind::RegistryKey,
            LeftoverKind::RegistryValue,
            LeftoverKind::Service,
            LeftoverKind::Task,
        ];
        let mut toggled_group: Option<usize> = None;
        for kind in kinds {
            let indices: Vec<usize> = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| it.kind == kind)
                .map(|(i, _)| i)
                .collect();
            if indices.is_empty() {
                continue;
            }
            let gi = kind.group_order() as usize;
            let open = self.group_open[gi];
            let color = kind_color(kind);
            let group_checked = indices.iter().filter(|&&i| self.items[i].checked).count();
            let group_bytes: u64 = indices.iter().map(|&i| self.items[i].size).sum();

            // 分组标题（整行可点击展开 / 收起）
            let full_w = ui.available_width();
            let (hrect, hresp) = ui.allocate_exact_size(vec2(full_w, 46.0), Sense::click());
            let hovered = hresp.hovered();
            let hover_t = ui
                .ctx()
                .animate_bool_with_time(hresp.id.with("group_hover"), hovered, 0.12);
            {
                let p = ui.painter();
                let fill = if open {
                    mix(CARD, CARD_HOVER, hover_t * 0.7)
                } else {
                    mix(CARD, CARD_HOVER, hover_t)
                };
                let border = if open || hover_t > 0.05 {
                    mix(BORDER, BORDER_STRONG, 0.4 + 0.6 * hover_t)
                } else {
                    BORDER
                };
                p.rect_filled(hrect, 12.0, fill);
                p.rect_stroke(
                    hrect,
                    12.0,
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
                paint_top_highlight(p, hrect, 12.0, if open { 24 } else { 14 });
                if open {
                    let bar = Rect::from_min_size(
                        pos2(hrect.left() + 5.5, hrect.top() + 12.0),
                        vec2(3.0, hrect.height() - 24.0),
                    );
                    paint_vgradient(p, bar, mix(color, Color32::WHITE, 0.30), color);
                }
                let cy = hrect.center().y;
                draw_icon(
                    p,
                    pos2(hrect.left() + 19.0, cy),
                    15.0,
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    if open || hovered { TEXT } else { MUTED },
                    1.8,
                );
                let tile = Rect::from_min_size(pos2(hrect.left() + 35.0, cy - 12.0), vec2(24.0, 24.0));
                if open {
                    ui::paint_glow(p, tile.center(), 18.0, color, 0.22);
                }
                paint_icon_tile_rect(p, tile, kind_icon(kind), color);
                let title_g = p.layout_no_wrap(
                    kind.label().to_owned(),
                    bold_font(13.3),
                    Color32::PLACEHOLDER,
                );
                p.galley(
                    pos2(tile.right() + 9.0, cy - title_g.size().y * 0.5),
                    title_g,
                    if open { TEXT } else { mix(TEXT_SOFT, TEXT, hover_t) },
                );
                let right_text = format!(
                    "{group_checked}/{} 已选  ·  {}",
                    indices.len(),
                    util::format_size(group_bytes)
                );
                let rg = p.layout_no_wrap(
                    right_text,
                    FontId::proportional(11.8),
                    Color32::PLACEHOLDER,
                );
                p.galley(
                    pos2(hrect.right() - 14.0 - rg.size().x, cy - rg.size().y * 0.5),
                    rg,
                    if group_checked > 0 {
                        mix(GREEN, Color32::WHITE, 0.18)
                    } else {
                        MUTED
                    },
                );
            }
            if hresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                toggled_group = Some(gi);
            }
            if open {
                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(CARD_ALT)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for &i in &indices {
                            leftover_row(ui, &mut self.items[i]);
                        }
                    });
            }
            ui.add_space(10.0);
        }
        if let Some(gi) = toggled_group {
            self.group_open[gi] = !self.group_open[gi];
        }

        // 清理报告
        let report = self
            .last_report
            .as_ref()
            .filter(|(id, _)| id == &app.id)
            .map(|(_, r)| r.clone());
        if let Some(rep) = &report {
            render_report(ui, rep);
        }
        ui.add_space(16.0);
    }

    // -----------------------------------------------------------------------
    // 隔离区窗口
    // -----------------------------------------------------------------------

    fn quarantine_window_ui(&mut self, ui: &mut egui::Ui) {
        ui.style_mut().interaction.selectable_labels = false;
        let root = util::quarantine_root();
        let head_resp = egui::Frame::NONE
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(6.0)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    paint_icon_tile(ui, Icon::Archive, 34.0, ACCENT);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(bold("隔离备份目录", 12.5, TEXT_SOFT));
                        ui.add(
                            egui::Label::new(
                                RichText::new(root.display().to_string())
                                    .font(FontId::monospace(11.8))
                                    .color(MUTED),
                            )
                            .wrap()
                            .selectable(false),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_action_button(
                            ui,
                            Some(Icon::Folder),
                            "打开目录",
                            ButtonKind::Neutral,
                            true,
                        )
                        .clicked()
                        {
                            let _ = std::fs::create_dir_all(&root);
                            util::open_folder(&root);
                        }
                        if small_action_button(
                            ui,
                            Some(Icon::Refresh),
                            "刷新",
                            ButtonKind::AccentTinted,
                            true,
                        )
                        .clicked()
                        {
                            self.refresh_quarantine();
                        }
                    });
                });
            });
        paint_top_highlight(ui.painter(), head_resp.response.rect, 12.0, 18);
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(label_text(
                "每次隔离清理会创建一个独立备份目录，包含 manifest.json 清单、文件副本、注册表 .reg 导出与计划任务 XML 备份。还原时按清单逐项放回原位置；全部成功后会移除该备份。",
                12.0,
                MUTED,
            ))
            .wrap()
            .selectable(false),
        );
        ui.add_space(10.0);

        if self.quarantine.is_empty() {
            ui.add_space(36.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                ui::paint_glow(ui.painter(), r.center(), 48.0, CYAN, 0.16);
                paint_icon_tile_rect(ui.painter(), r, Icon::Archive, FAINT);
                ui.add_space(12.0);
                ui.label(bold("隔离区为空", 16.0, TEXT_SOFT));
                ui.add_space(4.0);
                ui.label(label_text(
                    "使用「隔离并清理」后，备份会出现在这里，可随时还原。",
                    12.3,
                    MUTED,
                ));
            });
            ui.add_space(20.0);
            return;
        }

        let entries = self.quarantine.clone();
        let busy = self.job.is_some();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt("quarantine_scroll")
            .show(ui, |ui| {
                for e in &entries {
                    let tone = if e.manifest_ok { ACCENT } else { ORANGE };
                    let card = egui::Frame::NONE
                        .fill(CARD)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(6.0)
                        .inner_margin(Margin::same(14))
                        .shadow(SHADOW_CARD)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                paint_icon_tile(
                                    ui,
                                    Icon::Archive,
                                    38.0,
                                    tone,
                                );
                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(7.0, 5.0);
                                        ui.add(
                                            egui::Label::new(bold(e.app_name.clone(), 15.0, TEXT))
                                                .wrap()
                                                .selectable(false),
                                        );
                                        if e.manifest_ok {
                                            badge_icon(ui, "可还原", GREEN, Icon::CheckCircle);
                                        } else {
                                            badge_icon(ui, "清单缺失", RED, Icon::Alert).on_hover_text(
                                                "备份目录缺少或损坏了 manifest.json，无法自动还原",
                                            );
                                        }
                                        badge_icon(
                                            ui,
                                            &format!(
                                                "{} 项 · {}",
                                                e.item_count,
                                                util::format_size(e.bytes)
                                            ),
                                            ACCENT,
                                            Icon::Box,
                                        );
                                    });
                                    if !e.created_at.is_empty() {
                                        ui.label(label_text(
                                            format!("备份时间 {}", e.created_at),
                                            11.6,
                                            MUTED,
                                        ));
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(e.dir.display().to_string())
                                                .font(FontId::monospace(11.3))
                                                .color(FAINT),
                                        )
                                        .wrap()
                                        .selectable(false),
                                    );
                                });
                            });
                            ui.add_space(10.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                if small_action_button(
                                    ui,
                                    Some(Icon::Restore),
                                    "还原",
                                    ButtonKind::AccentTinted,
                                    e.manifest_ok && !busy,
                                )
                                .on_hover_text("把备份中的文件、注册表、服务、计划任务放回原位置")
                                .clicked()
                                {
                                    self.dialog = Some(Dialog::Restore { entry: e.clone() });
                                }
                                if small_action_button(
                                    ui,
                                    Some(Icon::Trash),
                                    "永久删除",
                                    ButtonKind::TintedDanger,
                                    !busy,
                                )
                                .on_hover_text("永久删除该隔离备份，不可恢复")
                                .clicked()
                                {
                                    self.dialog = Some(Dialog::Purge { entry: e.clone() });
                                }
                                if small_action_button(
                                    ui,
                                    Some(Icon::Folder),
                                    "打开目录",
                                    ButtonKind::Ghost,
                                    true,
                                )
                                .clicked()
                                {
                                    util::open_folder(&e.dir);
                                }
                            });
                        });
                    let _ = card;
                    ui.add_space(10.0);
                }
            });
    }

    // -----------------------------------------------------------------------
    // 残留扫描结果弹窗
    // -----------------------------------------------------------------------

    /// 扫描结束后自动弹出的结果窗口：不再需要用户向下滚动到页面底部查看残留。
    fn scan_popup_ui(&mut self, ctx: &egui::Context) {
        if !self.scan_popup {
            return;
        }
        let Some(app) = self.current_app.clone() else {
            self.scan_popup = false;
            return;
        };

        // 用 egui 自带的 Modal（遮罩与内容同层）：
        // 之前用 Area + Window 两个 Foreground 层，只要点到遮罩，遮罩就会被提到窗口上面，
        // 之后窗口里的按钮就再也点不动（第二次卸载“卡住”的根因）。
        let screen = ctx.content_rect();
        let max_h = (screen.height() * 0.84).max(340.0);
        let count = self.items.len();
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("deepclean_scan_popup"))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, 150))
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(18))
                    .shadow(SHADOW_FLOAT),
            )
            .show(ctx, |ui| {
                ui.set_width(760.0);
                ui.set_max_width(760.0);
                ui.style_mut().interaction.selectable_labels = false;
                let content_top = ui.cursor().min.y;
                ui.horizontal(|ui| {
                    paint_icon_tile(ui, Icon::Radar, 34.0, ACCENT);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(bold(
                            if count == 0 {
                                "残留扫描结果 · 未发现残留".to_string()
                            } else {
                                format!("残留扫描结果 · 发现 {count} 项")
                            },
                            16.0,
                            TEXT,
                        ));
                        ui.label(label_text(app.name.clone(), 11.2, MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui::icon_button(ui, Icon::Close, 30.0, MUTED, TEXT)
                            .on_hover_text("关闭（Esc）")
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);
                let (line, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(line, 0.0, BORDER);
                ui.add_space(10.0);
                let used_h = ui.cursor().min.y - content_top;
                let scroll_h = (max_h - used_h - 24.0).max(200.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .id_salt("scan_popup_scroll")
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.scan_section_ui(ui, &app, false);
                    });
            });
        let dismissed = modal.should_close();
        if close || dismissed || self.dialog.is_some() {
            self.scan_popup = false;
            log::write(&format!(
                "关闭残留扫描窗口（close={close} dismissed={dismissed} dialog={}）",
                self.dialog.is_some()
            ));
        }
    }

    // -----------------------------------------------------------------------
    // 确认对话框
    // -----------------------------------------------------------------------

    fn update_dialog_ui(&mut self, ctx: &egui::Context) {
        if !self.update_dialog {
            return;
        }
        enum Action {
            None,
            Close,
            Download(Release),
            Apply(PathBuf),
        }
        let mut action = Action::None;
        let modal = egui::Modal::new(egui::Id::unique("deepclean_update_dialog"))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, 150))
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(20))
                    .shadow(SHADOW_FLOAT),
            )
            .show(ctx, |ui| {
                ui.set_min_width(520.0);
                ui.set_max_width(520.0);
                ui.style_mut().interaction.selectable_labels = false;
                let (rel, ready, downloading) = match &self.update {
                    UpdateState::Available(rel) => (rel.clone(), None, false),
                    UpdateState::Downloading(rel) => (rel.clone(), None, true),
                    UpdateState::Ready(rel, path) => (rel.clone(), Some(path.clone()), false),
                    UpdateState::Error(msg) => {
                        dialog_header(ui, Icon::Alert, RED, "更新失败", "无法完成更新");
                        ui.add_space(12.0);
                        inline_warning(ui, RED, msg);
                        ui.add_space(16.0);
                        dialog_footer(ui, |ui| {
                            if action_button(ui, None, "关闭", ButtonKind::Neutral, true).clicked()
                            {
                                action = Action::Close;
                            }
                        });
                        return;
                    }
                    _ => {
                        action = Action::Close;
                        return;
                    }
                };

                dialog_header(
                    ui,
                    Icon::Download,
                    ACCENT,
                    "发现新版本",
                    &format!(
                        "v{} → v{}",
                        update::current_version(),
                        rel.version
                    ),
                );
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    badge_icon(ui, &format!("最新版本 {}", rel.tag), ACCENT, Icon::Tag);
                    if rel.size > 0 {
                        badge_icon(
                            ui,
                            &format!("安装包 {}", util::format_size(rel.size)),
                            CYAN,
                            Icon::Box,
                        );
                    }
                    if !rel.published_at.is_empty() {
                        let date = rel.published_at.get(..10).unwrap_or(&rel.published_at);
                        badge_icon(ui, &format!("发布于 {date}"), MUTED, Icon::Clock);
                    }
                });
                ui.add_space(10.0);

                // 更新说明（Markdown 原文简化展示）
                let body = rel.body.trim();
                if !body.is_empty() {
                    ui.label(bold("更新说明", 13.5, TEXT));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("deepclean_update_notes")
                        .max_height(180.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for line in body.lines() {
                                let t = line.trim_end();
                                if t.trim().is_empty() {
                                    ui.add_space(4.0);
                                } else if let Some(h) = t.strip_prefix('#') {
                                    ui.label(bold(h.trim_start_matches('#').trim(), 13.0, TEXT));
                                } else if let Some(b) = t
                                    .trim_start()
                                    .strip_prefix("- ")
                                    .or_else(|| t.trim_start().strip_prefix("* "))
                                {
                                    ui.add(
                                        egui::Label::new(label_text(
                                            format!("·  {}", b.trim()),
                                            12.3,
                                            TEXT_SOFT,
                                        ))
                                        .wrap()
                                        .selectable(false),
                                    );
                                } else {
                                    ui.add(
                                        egui::Label::new(label_text(t.trim(), 12.3, TEXT_SOFT))
                                            .wrap()
                                            .selectable(false),
                                    );
                                }
                            }
                        });
                    ui.add_space(8.0);
                }

                if downloading {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                        ui.add_space(2.0);
                        ui.label(label_text("正在下载新版本…", 12.5, ACCENT_LIGHT));
                    });
                } else if ready.is_some() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                        draw_icon(ui.painter(), r.center(), 15.0, Icon::CheckCircle, GREEN, 1.7);
                        ui.add(
                            egui::Label::new(label_text(
                                "下载完成：点击「立即重启并更新」将自动替换当前程序并重新启动。",
                                12.3,
                                TEXT_SOFT,
                            ))
                            .wrap()
                            .selectable(false),
                        );
                    });
                } else {
                    ui.label(label_text(
                        "点击「下载并更新」后将下载新版本，并在重启时自动替换当前程序。",
                        12.3,
                        MUTED,
                    ));
                }

                ui.add_space(16.0);
                dialog_footer(ui, |ui| {
                    if let Some(path) = &ready {
                        if action_button(
                            ui,
                            Some(Icon::Download),
                            "立即重启并更新",
                            ButtonKind::Primary,
                            true,
                        )
                        .clicked()
                        {
                            action = Action::Apply(path.clone());
                        }
                    } else if downloading {
                        if action_button(ui, None, "后台下载", ButtonKind::Neutral, true).clicked() {
                            action = Action::Close;
                        }
                    } else if action_button(
                        ui,
                        Some(Icon::Download),
                        "下载并更新",
                        ButtonKind::Primary,
                        true,
                    )
                    .clicked()
                    {
                        action = Action::Download(rel.clone());
                    }
                    if !matches!(action, Action::Apply(_)) && !downloading
                        && action_button(ui, None, "稍后", ButtonKind::Neutral, true).clicked()
                    {
                        action = Action::Close;
                    }
                });
            });
        let dismissed = modal.should_close();
        if dismissed || matches!(action, Action::Close) {
            self.update_dialog = false;
        }
        match action {
            Action::Download(rel) => self.spawn_update_download(rel),
            Action::Apply(path) => match update::apply_and_restart(&path) {
                Ok(()) => {
                    log::write("启动自我更新脚本，即将退出并重新启动");
                    self.update_dialog = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(e) => {
                    log::write(&format!("启动自我更新失败: {e}"));
                    self.notice = Some(Notice::error(format!("无法开始更新：{e}")));
                }
            },
            _ => {}
        }
    }

    fn dialogs_ui(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };

        let dialog_key = match &dialog {
            Dialog::Uninstall { force: false, .. } => "uninstall",
            Dialog::Uninstall { force: true, .. } => "uninstall_force",
            Dialog::Clean {
                mode: CleanMode::Quarantine,
                ..
            } => "clean_quarantine",
            Dialog::Clean {
                mode: CleanMode::Permanent,
                ..
            } => "clean_permanent",
            Dialog::Restore { .. } => "restore",
            Dialog::Purge { .. } => "purge",
        };
        // 同扫描弹窗：遮罩与内容必须在同一层，否则点到遮罩后遮罩会跑到窗口上面，
        // 对话框就再也点不动了。
        let modal = egui::Modal::new(egui::Id::unique(("deepclean_dialog", dialog_key)))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, 150))
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(8.0)
                    .inner_margin(Margin::same(20))
                    .shadow(SHADOW_FLOAT),
            )
            .show(ctx, |ui| {
                ui.set_min_width(476.0);
                ui.set_max_width(476.0);
                ui.style_mut().interaction.selectable_labels = false;
                self.dialog_body(ui, &dialog)
            });
        let dismissed = modal.should_close();
        let outcome = modal.inner;
        if dismissed && !outcome.confirm {
            log::write("对话框：点空白处或 Esc 取消");
            self.dialog = None;
            return;
        }
        if outcome.cancel || !outcome.confirm {
            if outcome.cancel {
                log::write("对话框：用户取消");
                self.dialog = None;
            }
            return;
        }
        self.dialog = None;
        log::write("对话框：用户确认");
        match dialog {
            Dialog::Uninstall { app, force, procs } => {
                let silent = self.silent_uninstall;
                let launch = uninstall::build(&app, silent);
                let dead = launch.as_ref().is_some_and(|l| l.program_missing());
                if dead {
                    let prog = launch.as_ref().map(|l| l.program.clone()).unwrap_or_default();
                    log::write(&format!("卸载程序不存在: {prog}"));
                    self.notice = Some(Notice::info(format!(
                        "「{}」的卸载程序已不存在（{prog}），已改为直接扫描残留。",
                        app.name
                    )));
                    self.start_scan(app);
                } else if launch.is_none() && force {
                    self.notice = Some(Notice::info(format!(
                        "「{}」未登记可用的卸载程序，已直接开始扫描残留。",
                        app.name
                    )));
                    self.start_scan(app);
                } else {
                    self.start_uninstall(app, procs, silent, force);
                }
            }
            Dialog::Clean { mode, procs } => self.start_clean(mode, procs),
            Dialog::Restore { entry } => self.start_restore(entry.dir),
            Dialog::Purge { entry } => self.start_purge(entry.dir),
        }
    }

    fn dialog_body(&mut self, ui: &mut egui::Ui, dialog: &Dialog) -> DialogOutcome {
        let mut out = DialogOutcome::default();
        match dialog {
            Dialog::Uninstall { app, force, procs } => {
                let launch = uninstall::build(app, self.silent_uninstall);
                let (accent, icon, title) = if *force {
                    (ORANGE, Icon::Bolt, "确认强制卸载")
                } else {
                    (ACCENT, Icon::Trash, "确认卸载")
                };
                dialog_header(ui, icon, accent, title, &app.name);
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(label_text(
                        format!("即将运行「{}」的官方卸载程序：", app.name),
                        13.0,
                        TEXT_SOFT,
                    ))
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(6.0);
                match &launch {
                    Some(l) => {
                        code_block(ui, None, &l.display(), TEXT, 12.0);
                        if l.program_missing() {
                            ui.add_space(8.0);
                            inline_warning(
                                ui,
                                ORANGE,
                                "卸载程序已不存在（可能安装目录已被删除）：确认后将跳过卸载，直接扫描并清理残留。",
                            );
                        }
                    }
                    None => inline_warning(
                        ui,
                        ORANGE,
                        "未找到可用的卸载程序（UninstallString 为空）。",
                    ),
                }
                ui.add_space(10.0);
                check_box(ui, &mut self.silent_uninstall, "静默卸载（不显示卸载界面）")
                    .on_hover_text(
                        "优先使用 QuietUninstallString；MSI 使用 msiexec /qn。部分卸载程序不支持静默参数，可能仍会弹出界面或需要手动点击。",
                    );
                ui.add_space(2.0);
                check_box(ui, &mut self.auto_scan, "卸载程序结束后自动扫描残留");
                ui.add_space(10.0);
                proc_block(
                    ui,
                    procs,
                    "未检测到相关进程正在运行。",
                    "检测到 {} 个相关进程正在运行，继续后将先结束它们：",
                );
                if *force && launch.is_none() {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(label_text(
                            "没有可用的卸载程序：确认后将跳过卸载，直接扫描并清理残留。",
                            12.3,
                            ORANGE,
                        ))
                        .wrap()
                        .selectable(false),
                    );
                } else if *force {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(label_text(
                            "强制卸载：先结束上述相关进程再运行官方卸载程序；若卸载程序无法启动，将提示失败，之后可手动点击「仅扫描残留」。",
                            11.8,
                            MUTED,
                        ))
                        .wrap()
                        .selectable(false),
                    );
                }
                ui.add_space(16.0);
                let (confirm_text, confirm_icon, confirm_kind) = if launch.is_none() {
                    ("直接扫描残留", Icon::Radar, ButtonKind::Primary)
                } else if *force {
                    ("结束进程并强制卸载", Icon::Bolt, ButtonKind::Warning)
                } else {
                    ("开始卸载", Icon::Trash, ButtonKind::Primary)
                };
                dialog_footer(ui, |ui| {
                    if action_button(ui, Some(confirm_icon), confirm_text, confirm_kind, true)
                        .clicked()
                    {
                        out.confirm = true;
                    }
                    if action_button(ui, None, "取消", ButtonKind::Neutral, true).clicked() {
                        out.cancel = true;
                    }
                });
            }
            Dialog::Clean { mode, procs } => {
                let checked: Vec<&Leftover> = self.items.iter().filter(|i| i.checked).collect();
                let count = checked.len();
                let bytes: u64 = checked.iter().map(|i| i.size).sum();
                match mode {
                    CleanMode::Quarantine => {
                        dialog_header(
                            ui,
                            Icon::ShieldCheck,
                            GREEN,
                            "确认隔离并清理",
                            &format!("共 {count} 项残留，约 {}", util::format_size(bytes)),
                        );
                        ui.add_space(12.0);
                        ui.add(
                            egui::Label::new(bold(
                                format!(
                                    "即将清理 {count} 项残留（约 {}）。",
                                    util::format_size(bytes)
                                ),
                                13.5,
                                TEXT,
                            ))
                            .wrap()
                            .selectable(false),
                        );
                        ui.add_space(8.0);
                        bullet_list(
                            ui,
                            &[
                                "所有项目会先备份到隔离区，确认备份成功后才从原位置移除；",
                                "清理后可在「隔离区管理」中逐项还原；",
                                "被占用的文件会安排在下次重启后删除，并在报告中标注；",
                                "受保护的系统关键位置会被自动拒绝。",
                            ],
                            MUTED,
                        );
                        ui.add_space(10.0);
                        proc_block(
                            ui,
                            procs,
                            "未检测到该软件的相关进程正在运行。",
                            "检测到 {} 个相关进程正在运行，继续后将先结束它们再清理：",
                        );
                        ui.add_space(16.0);
                        dialog_footer(ui, |ui| {
                            if action_button(
                                ui,
                                Some(Icon::ShieldCheck),
                                "隔离并清理",
                                ButtonKind::Success,
                                true,
                            )
                            .clicked()
                            {
                                out.confirm = true;
                            }
                            if action_button(ui, None, "取消", ButtonKind::Neutral, true).clicked() {
                                out.cancel = true;
                            }
                        });
                    }
                    CleanMode::Permanent => {
                        dialog_header(
                            ui,
                            Icon::Trash,
                            RED,
                            "确认永久删除",
                            &format!("共 {count} 项残留，约 {}", util::format_size(bytes)),
                        );
                        ui.add_space(12.0);
                        ui.add(
                            egui::Label::new(bold(
                                format!(
                                    "即将永久删除 {count} 项残留（约 {}），不保留任何备份。",
                                    util::format_size(bytes)
                                ),
                                13.5,
                                RED,
                            ))
                            .wrap()
                            .selectable(false),
                        );
                        ui.add_space(8.0);
                        inline_warning(
                            ui,
                            ORANGE,
                            "此操作不可恢复！被删除的文件、注册表项/值、服务与计划任务将无法还原。如果不确定，请取消并改用「隔离并清理」。",
                        );
                        ui.add_space(10.0);
                        check_box(
                            ui,
                            &mut self.dialog_ack,
                            "我已知晓此操作不可恢复，仍要永久删除",
                        );
                        ui.add_space(10.0);
                        proc_block(
                            ui,
                            procs,
                            "未检测到该软件的相关进程正在运行。",
                            "检测到 {} 个相关进程正在运行，继续后将先结束它们再清理：",
                        );
                        ui.add_space(16.0);
                        dialog_footer(ui, |ui| {
                            if action_button(
                                ui,
                                Some(Icon::Trash),
                                "永久删除",
                                ButtonKind::Danger,
                                self.dialog_ack,
                            )
                            .clicked()
                            {
                                out.confirm = true;
                            }
                            if action_button(ui, None, "取消", ButtonKind::Neutral, true).clicked() {
                                out.cancel = true;
                            }
                        });
                    }
                }
            }
            Dialog::Restore { entry } => {
                dialog_header(ui, Icon::Restore, ACCENT, "确认还原", &entry.app_name);
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(bold(
                        format!("确定要把「{}」的隔离备份还原到原位置吗？", entry.app_name),
                        13.5,
                        TEXT,
                    ))
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    badge_icon(ui, &format!("{} 项", entry.item_count), ACCENT, Icon::Box);
                    badge_icon(
                        ui,
                        &format!("约 {}", util::format_size(entry.bytes)),
                        CYAN,
                        Icon::Archive,
                    );
                    badge_icon(
                        ui,
                        &format!(
                            "备份时间 {}",
                            if entry.created_at.is_empty() {
                                "-"
                            } else {
                                entry.created_at.as_str()
                            }
                        ),
                        MUTED,
                        Icon::Clock,
                    );
                });
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(label_text(
                        "还原会把隔离区里的文件/文件夹、注册表项与值、服务、计划任务放回原位置；已存在的同名文件会被覆盖。若全部还原成功，该隔离备份会被自动移除；失败的项目会保留在隔离区中。",
                        12.3,
                        MUTED,
                    ))
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(16.0);
                dialog_footer(ui, |ui| {
                    if action_button(ui, Some(Icon::Restore), "还原", ButtonKind::Primary, true)
                        .clicked()
                    {
                        out.confirm = true;
                    }
                    if action_button(ui, None, "取消", ButtonKind::Neutral, true).clicked() {
                        out.cancel = true;
                    }
                });
            }
            Dialog::Purge { entry } => {
                dialog_header(ui, Icon::Trash, RED, "确认永久删除隔离备份", &entry.app_name);
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(bold(
                        format!("确定要永久删除「{}」的隔离备份吗？", entry.app_name),
                        13.5,
                        TEXT,
                    ))
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    badge_icon(ui, &format!("{} 项", entry.item_count), ACCENT, Icon::Box);
                    badge_icon(
                        ui,
                        &format!("约 {}", util::format_size(entry.bytes)),
                        CYAN,
                        Icon::Archive,
                    );
                    badge_icon(
                        ui,
                        &format!(
                            "备份时间 {}",
                            if entry.created_at.is_empty() {
                                "-"
                            } else {
                                entry.created_at.as_str()
                            }
                        ),
                        MUTED,
                        Icon::Clock,
                    );
                });
                ui.add_space(8.0);
                inline_warning(
                    ui,
                    ORANGE,
                    "删除后将无法再还原这些文件、注册表项、服务与计划任务。",
                );
                ui.add_space(16.0);
                dialog_footer(ui, |ui| {
                    if action_button(ui, Some(Icon::Trash), "永久删除", ButtonKind::Danger, true)
                        .clicked()
                    {
                        out.confirm = true;
                    }
                    if action_button(ui, None, "取消", ButtonKind::Neutral, true).clicked() {
                        out.cancel = true;
                    }
                });
            }
        }
        out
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
                            ui.label(label_text(
                                "隔离备份 · 还原 · 永久删除",
                                11.0,
                                MUTED,
                            ));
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
                    paint_hgradient(
                        ui.painter(),
                        line,
                        alpha(CYAN, 110),
                        alpha(BORDER, 30),
                    );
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

// ---------------------------------------------------------------------------
// 界面小组件与自绘行
// ---------------------------------------------------------------------------

/// 软件列表中的单行：图标 + 名称/发布者·版本 + 右侧大小。
fn app_row(
    ui: &mut egui::Ui,
    row_idx: usize,
    app: &InstalledApp,
    selected: bool,
    icon: Option<&egui::TextureHandle>,
) -> Response {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 56.0), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(("app_row", row_idx)), Sense::click());
    let hovered = resp.hovered();
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("row_hover"), hovered, 0.12);
    let radius = 4.0;
    let (fill, border) = if selected {
        (CARD_SELECTED, alpha(ACCENT, 120))
    } else {
        (
            alpha(Color32::WHITE, (7.0 * hover_t) as u8),
            alpha(Color32::WHITE, (14.0 * hover_t) as u8),
        )
    };
    let p = ui.painter();
    if fill.a() > 0 {
        p.rect_filled(rect, radius, fill);
    }
    if border.a() > 0 {
        p.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    if selected {
        let bar = Rect::from_min_size(
            pos2(rect.left() + 3.0, rect.top() + 12.0),
            vec2(3.0, rect.height() - 24.0),
        );
        p.rect_filled(bar, 1.5, ACCENT);
    }

    let avatar_rect = Rect::from_min_size(
        pos2(rect.left() + 15.0, rect.center().y - 17.0),
        vec2(34.0, 34.0),
    );
    if let Some(tex) = icon {
        p.image(
            tex.id(),
            avatar_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        paint_app_avatar(p, avatar_rect, &app.name, selected);
    }

    // 右侧大小
    let size_text = app.size_text();
    let size_color = if size_text == "-" {
        FAINT
    } else if selected {
        ACCENT_LIGHT
    } else {
        TEXT_SOFT
    };
    let size_galley = p.layout_no_wrap(size_text.clone(), bold_font(12.0), Color32::PLACEHOLDER);
    let size_center = pos2(
        rect.right() - 14.0 - size_galley.size().x * 0.5,
        rect.center().y,
    );
    let size_pos = pos2(
        size_center.x - size_galley.size().x * 0.5,
        size_center.y - size_galley.size().y * 0.5,
    );
    p.galley(size_pos, size_galley, size_color);

    // 文本列
    let text_left = avatar_rect.right() + 11.0;
    let text_right = rect.right() - 14.0 - 82.0;
    let max_w = (text_right - text_left).max(40.0);
    let flagged = app.system_component || app.is_update;
    let name_color = if selected {
        Color32::WHITE
    } else if flagged {
        mix(TEXT, MUTED, 0.45)
    } else {
        TEXT
    };
    let name_galley = ui::layout_truncated(p, &app.name, bold_font(13.4), name_color, max_w);
    let mut sub = String::new();
    if !app.publisher.trim().is_empty() {
        sub.push_str(app.publisher.trim());
    }
    if !app.version.trim().is_empty() {
        if !sub.is_empty() {
            sub.push_str(" · ");
        }
        sub.push_str(app.version.trim());
    }
    if sub.is_empty() {
        sub.push_str("未知发布者");
    }
    let sub_galley = ui::layout_truncated(
        p,
        &sub,
        FontId::proportional(11.5),
        if selected { TEXT_SOFT } else { MUTED },
        max_w,
    );
    let name_h = name_galley.size().y;
    let sub_h = sub_galley.size().y;
    let y0 = rect.center().y - (name_h + 3.0 + sub_h) * 0.5;
    p.galley(pos2(text_left, y0), name_galley, name_color);
    p.galley(pos2(text_left, y0 + name_h + 3.0), sub_galley, if selected { TEXT_SOFT } else { MUTED });

    let mut tip = app.name.to_string();
    if flagged {
        let mut flags = Vec::new();
        if app.system_component {
            flags.push("系统组件");
        }
        if app.is_update {
            flags.push("更新");
        }
        tip.push_str(&format!("\n标记：{}", flags.join(" / ")));
    }
    tip.push_str(&format!(
        "\n发布者：{}    版本：{}\n占用空间：{}",
        if app.publisher.trim().is_empty() { "-" } else { app.publisher.trim() },
        if app.version.trim().is_empty() { "-" } else { app.version.trim() },
        app.size_text()
    ));
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// 欢迎页的步骤卡片（按精确矩形自绘，保证 2×2 网格与下方横条左右对齐）。
fn step_card(
    ui: &mut egui::Ui,
    rect: Rect,
    num: &str,
    title: &str,
    desc: &str,
    icon: Icon,
    color: Color32,
) {
    let p = ui.painter();
    p.rect_filled(rect, 6.0, CARD);
    p.rect_stroke(rect, 6.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let pad = 12.0;
    let tile = 32.0;
    let tile_rect = Rect::from_min_size(
        pos2(rect.left() + pad, rect.top() + pad),
        vec2(tile, tile),
    );
    paint_icon_tile_rect(p, tile_rect, icon, color);
    let text_left = tile_rect.right() + 10.0;
    let num_g = p.layout_no_wrap(num.to_owned(), bold_font(11.0), color);
    let title_g = p.layout_no_wrap(title.to_owned(), bold_font(14.5), TEXT);
    let badge_rect = Rect::from_min_size(
        pos2(text_left, tile_rect.top() + 1.0),
        vec2(num_g.size().x + 14.0, 21.0),
    );
    p.rect_filled(badge_rect, 4.0, alpha(color, 20));
    p.rect_stroke(
        badge_rect,
        4.0,
        Stroke::new(1.0, alpha(color, 62)),
        StrokeKind::Inside,
    );
    p.galley(
        pos2(
            badge_rect.center().x - num_g.size().x * 0.5,
            badge_rect.center().y - num_g.size().y * 0.5,
        ),
        num_g,
        color,
    );
    let title_pos = pos2(badge_rect.right() + 8.0, tile_rect.top() + 2.0);
    p.galley(title_pos, title_g.clone(), TEXT);
    let sub = match icon {
        Icon::Apps => "从左侧列表开始",
        Icon::Bolt => "官方卸载 / 强制卸载",
        Icon::Radar => "卸载后自动扫描",
        _ => "隔离可还原 · 永久删除需确认",
    };
    let sub_g = p.layout_no_wrap(sub.to_owned(), FontId::proportional(11.3), FAINT);
    p.galley(
        pos2(text_left, title_pos.y + title_g.size().y + 4.0),
        sub_g,
        FAINT,
    );
    let desc_w = (rect.width() - pad * 2.0).max(60.0);
    let desc_g = ui::layout_wrapped(p, desc, FontId::proportional(12.0), MUTED, desc_w);
    p.galley(
        pos2(rect.left() + pad, rect.top() + pad + tile + 10.0),
        desc_g,
        MUTED,
    );
}

/// 卡片标题：图标块 + 标题 + 可选说明。
fn section_header(ui: &mut egui::Ui, icon: Icon, color: Color32, title: &str, hint: Option<&str>) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        ui::paint_glow(ui.painter(), rect.center(), 24.0, color, 0.14);
        paint_icon_tile_rect(ui.painter(), rect, icon, color);
        ui.label(bold(title, 15.0, TEXT));
        if let Some(h) = hint {
            ui.label(label_text(h, 11.5, FAINT));
        }
        // 向右延伸的细分隔线。
        let remain = ui.available_width();
        if remain > 24.0 {
            let (line, _) = ui.allocate_exact_size(vec2(remain - 2.0, 1.0), Sense::hover());
            paint_hgradient(
                ui.painter(),
                line,
                BORDER,
                BORDER,
            );
        }
    });
}

/// 代码样式的值块（路径、命令行、注册表项等）。
fn code_block(ui: &mut egui::Ui, width: Option<f32>, text: &str, color: Color32, size: f32) {
    let w = width.unwrap_or_else(|| ui.available_width().max(40.0));
    egui::Frame::NONE
        .fill(INPUT_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width((w - 22.0).max(20.0));
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .font(FontId::monospace(size))
                        .color(color),
                )
                .wrap()
                .selectable(true),
            )
            .on_hover_text(text);
        });
}

/// 安装信息的一行：左侧标签 + 右侧代码值块（可选操作按钮）。返回是否点击了操作按钮。
fn info_code_row(
    ui: &mut egui::Ui,
    label: &str,
    value: Option<&str>,
    value_color: Color32,
    action: Option<(&str, Icon)>,
) -> bool {
    let mut clicked = false;
    let full_w = ui.available_width();
    let label_w = 76.0;
    let gap = 10.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            vec2(label_w, 32.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(label_text(label, 12.3, MUTED));
            },
        );
        ui.vertical(|ui| {
            ui.set_width((full_w - label_w - gap).max(60.0));
            match value {
                None => {
                    ui.add_space(6.0);
                    ui.label(label_text("未登记", 12.3, FAINT));
                }
                Some(v) => {
                    if let Some((act_label, icon)) = action {
                        let row_w = ui.available_width();
                        let btn_w = 62.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            code_block(
                                ui,
                                Some((row_w - btn_w - 6.0).max(60.0)),
                                v,
                                value_color,
                                12.0,
                            );
                            if small_action_button(
                                ui,
                                Some(icon),
                                act_label,
                                ButtonKind::Neutral,
                                true,
                            )
                            .clicked()
                            {
                                clicked = true;
                            }
                        });
                    } else {
                        code_block(ui, None, v, value_color, 12.0);
                    }
                }
            }
        });
    });
    clicked
}

/// 残留列表中的单条项目。
fn leftover_row(ui: &mut egui::Ui, it: &mut Leftover) {
    let full_w = ui.available_width();
    let risk = risk_color(it.risk);
    let checked = it.checked;
    let size_w = 64.0;
    let row = egui::Frame::NONE
        .fill(if checked {
            CARD_SELECTED
        } else {
            CARD_ALT
        })
        .stroke(Stroke::new(
            1.0,
            if checked {
                mix(alpha(ACCENT, 84), risk, 0.25)
            } else {
                BORDER
            },
        ))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((full_w - 20.0).max(40.0));
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                check_box(ui, &mut it.checked, "");
                let mid_w = (ui.available_width() - size_w - 8.0).max(60.0);
                ui.allocate_ui_with_layout(
                    vec2(mid_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            badge(ui, it.risk.label(), risk).on_hover_text(
                                "低风险：名称/路径精确匹配，默认勾选；中高风险：仅名称或弱匹配，请确认后再勾选。",
                            );
                            let text_color = if it.checked {
                                TEXT
                            } else {
                                MUTED
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&it.display)
                                        .font(FontId::monospace(12.2))
                                        .color(text_color),
                                )
                                .wrap()
                                .selectable(false),
                            );
                        });
                        if !it.note.is_empty() {
                            ui.add(
                                egui::Label::new(label_text(&it.note, 11.4, MUTED))
                                    .wrap()
                                    .selectable(false),
                            );
                        }
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(size_w, 20.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if it.size > 0 {
                            ui.label(label_text(util::format_size(it.size), 11.8, MUTED));
                        }
                    },
                );
            });
        });
    let row_rect = row.response.rect;
    let hover_t = ui.ctx().animate_bool_with_time(
        row.response.id.with("leftover_hover"),
        row.response.hovered(),
        0.12,
    );
    let p = ui.painter();
    if hover_t > 0.01 {
        p.rect_stroke(
            row_rect,
            10.0,
            Stroke::new(
                1.0,
                alpha(
                    BORDER_STRONG,
                    (150.0 * hover_t) as u8,
                ),
            ),
            StrokeKind::Inside,
        );
    }
    if checked {
        let bar = Rect::from_min_max(
            pos2(row_rect.left() + 4.5, row_rect.top() + 10.0),
            pos2(row_rect.left() + 7.0, row_rect.bottom() - 10.0),
        );
        p.rect_filled(bar, 1.25, mix(risk, Color32::WHITE, 0.15));
    }
}

/// 把注册表日期（YYYYMMDD）格式化为 YYYY-MM-DD。
fn format_install_date(raw: &str) -> String {
    let t = raw.trim();
    if t.len() == 8 && t.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}", &t[0..4], &t[4..6], &t[6..8])
    } else {
        t.to_string()
    }
}

/// 对话框标题区：彩色图标块 + 标题 + 副标题。
fn dialog_header(ui: &mut egui::Ui, icon: Icon, color: Color32, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
        ui::paint_glow(ui.painter(), rect.center(), 36.0, color, 0.20);
        paint_icon_tile_rect(ui.painter(), rect, icon, color);
        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(bold(title, 18.0, TEXT));
            ui.add(
                egui::Label::new(label_text(subtitle, 12.0, MUTED))
                    .wrap()
                    .selectable(false),
            );
        });
    });
}

/// 对话框底部按钮（右对齐：确认在右，取消在左）。
fn dialog_footer(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    paint_hgradient(
        ui.painter(),
        line,
        alpha(BORDER, 40),
        BORDER_STRONG,
    );
    ui.add_space(12.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        add(ui);
    });
}

/// 对话框内的警告条。
fn inline_warning(ui: &mut egui::Ui, color: Color32, text: &str) {
    egui::Frame::NONE
        .fill(CARD_ALT)
        .stroke(Stroke::new(1.0, alpha(color, 84)))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                draw_icon(ui.painter(), r.center(), 15.0, Icon::Alert, color, 1.7);
                ui.add(
                    egui::Label::new(label_text(
                        text,
                        12.3,
                        mix(color, Color32::WHITE, 0.35),
                    ))
                    .wrap()
                    .selectable(false),
                );
            });
        });
}

/// 对话框内的圆点列表。
fn bullet_list(ui: &mut egui::Ui, items: &[&str], color: Color32) {
    for it in items {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 2.0, FAINT);
            ui.add(
                egui::Label::new(label_text(*it, 12.3, color))
                    .wrap()
                    .selectable(false),
            );
        });
        ui.add_space(1.0);
    }
}

/// 对话框内的相关进程说明与列表。
fn proc_block(ui: &mut egui::Ui, procs: &[ProcInfo], empty: &str, warn: &str) {
    if procs.is_empty() {
        ui.label(label_text(empty, 12.3, MUTED));
    } else {
        ui.add(
            egui::Label::new(label_text(
                warn.replace("{}", &procs.len().to_string()),
                12.3,
                ORANGE,
            ))
            .wrap()
            .selectable(false),
        );
        ui.add_space(4.0);
        proc_list(ui, procs);
    }
}

fn proc_list(ui: &mut egui::Ui, procs: &[ProcInfo]) {
    let lines: Vec<String> = procs
        .iter()
        .take(6)
        .map(|p| {
            if p.exe.is_empty() {
                format!("• {}（PID {}）", p.name, p.pid)
            } else {
                format!("• {}（PID {}）  {}", p.name, p.pid, p.exe)
            }
        })
        .collect();
    let more = procs.len().saturating_sub(6);
    egui::Frame::NONE
        .fill(INPUT_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for l in &lines {
                ui.add(
                    egui::Label::new(
                        RichText::new(l)
                            .font(FontId::monospace(11.5))
                            .color(TEXT_SOFT),
                    )
                    .wrap()
                    .selectable(false),
                );
            }
            if more > 0 {
                ui.label(label_text(format!("… 以及另外 {more} 个进程"), 11.3, MUTED));
            }
        });
}

/// 清理报告卡片。
fn render_report(ui: &mut egui::Ui, rep: &CleanReport) {
    let ok = rep.failed.is_empty();
    let color = if ok { GREEN } else { ORANGE };
    let title = if ok {
        "清理报告"
    } else {
        "清理报告（部分失败）"
    };
    let rep_resp = egui::Frame::NONE
        .fill(CARD_ALT)
        .stroke(Stroke::new(1.0, alpha(color, 92)))
        .corner_radius(6.0)
        .inner_margin(Margin::same(16))
        .shadow(SHADOW_CARD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui::paint_glow(
                    ui.painter(),
                    ui.cursor().min + vec2(18.0, 18.0),
                    30.0,
                    color,
                    0.20,
                );
                paint_icon_tile(
                    ui,
                    if ok { Icon::CheckCircle } else { Icon::Alert },
                    36.0,
                    color,
                );
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                        ui.label(bold(title, 14.5, color));
                        if let Some(m) = rep.mode {
                            match m {
                                CleanMode::Quarantine => {
                                    badge_icon(ui, "隔离备份 · 可还原", GREEN, Icon::ShieldCheck);
                                }
                                CleanMode::Permanent => {
                                    badge_icon(ui, "永久删除", RED, Icon::Trash);
                                }
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                        badge_icon(ui, &format!("成功 {} 项", rep.removed), GREEN, Icon::Check);
                        badge_icon(
                            ui,
                            &format!("释放约 {}", util::format_size(rep.bytes)),
                            ACCENT,
                            Icon::Box,
                        );
                        if !rep.failed.is_empty() {
                            badge_icon(
                                ui,
                                &format!("失败 {} 项", rep.failed.len()),
                                RED,
                                Icon::Close,
                            );
                        }
                        if !rep.pending_reboot.is_empty() {
                            badge_icon(
                                ui,
                                &format!("待重启删除 {} 项", rep.pending_reboot.len()),
                                ORANGE,
                                Icon::Clock,
                            );
                        }
                    });
                });
            });
            if let Some(dir) = &rep.quarantine_dir {
                ui.add_space(10.0);
                let full_w = ui.available_width();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    code_block(
                        ui,
                        Some((full_w - 68.0).max(80.0)),
                        &dir.display().to_string(),
                        TEXT_SOFT,
                        11.5,
                    );
                    if small_action_button(ui, Some(Icon::Folder), "打开", ButtonKind::Neutral, true)
                        .clicked()
                    {
                        util::open_folder(dir);
                    }
                });
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(label_text(
                        "隔离备份位置 · 可在顶栏打开「隔离区管理」一键还原。",
                        11.5,
                        MUTED,
                    ))
                    .wrap()
                    .selectable(false),
                );
            }
            if !rep.pending_reboot.is_empty() {
                ui.add_space(10.0);
                ui.label(bold("以下项目被占用，已安排在重启后删除：", 12.3, ORANGE));
                ui.add_space(3.0);
                for p in &rep.pending_reboot {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("• {p}"))
                                .font(FontId::monospace(11.8))
                                .color(TEXT_SOFT),
                        )
                        .wrap()
                        .selectable(false),
                    );
                }
            }
            if !rep.failed.is_empty() {
                ui.add_space(10.0);
                ui.label(bold("失败项目：", 12.3, RED));
                ui.add_space(3.0);
                for (name, err) in &rep.failed {
                    ui.add(
                        egui::Label::new(label_text(
                            format!("• {name} — {err}"),
                            11.8,
                            mix(RED, Color32::WHITE, 0.35),
                        ))
                        .wrap()
                        .selectable(false),
                    );
                }
            }
        });
    paint_top_highlight(ui.painter(), rep_resp.response.rect, 14.0, 22);
}

// ---------------------------------------------------------------------------
// QA 截图辅助（仅在 DEEPCLEAN_QA_SHOT 启用时使用）
// ---------------------------------------------------------------------------

fn qa_write_bmp(path: &std::path::Path, img: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = img.size();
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

fn qa_items(app: &InstalledApp) -> Vec<Leftover> {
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
              checked: bool| Leftover {
        kind,
        target: CleanTarget::Path(PathBuf::from(display)),
        display: display.to_string(),
        note: note.to_string(),
        size,
        risk,
        checked,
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

fn qa_release() -> Release {
    Release {
        tag: "v0.1.1".to_string(),
        version: "0.1.1".to_string(),
        body: "## 修复\n- 修复了某些情况下扫描结果重复统计的问题\n- 并行了卸载后残留扫描的速度\n\n## 新增\n- 新增应用内自动更新\n- 新增管理员权限自绘对话框".to_string(),
        published_at: "2026-01-08T10:12:00Z".to_string(),
        url: "https://example.com/deepclean-v0.1.1.exe".to_string(),
        size: 9_650_000,
    }
}

fn qa_notes() -> Vec<String> {
    vec![
        "部分残留路径位于其他用户目录或受系统保护的位置，本次扫描未包含或无法读取。".to_string(),
        "注册表扫描仅覆盖常见的卸载、启动、App Paths 等位置，其他位置可能仍有零星记录。".to_string(),
    ]
}

fn qa_report() -> CleanReport {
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

fn qa_procs(app: &InstalledApp) -> Vec<ProcInfo> {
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

fn qa_quarantine_entries() -> Vec<QuarantineEntry> {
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
