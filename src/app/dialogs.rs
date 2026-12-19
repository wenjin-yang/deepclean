//! 弹窗与对话框：隔离区管理、扫描结果弹窗、更新弹窗、卸载/清理确认、清理报告。

use super::*;

impl App {

    // -----------------------------------------------------------------------
    // 隔离区窗口
    // -----------------------------------------------------------------------

    pub(super) fn quarantine_window_ui(&mut self, ui: &mut egui::Ui) {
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
    pub(super) fn scan_popup_ui(&mut self, ctx: &egui::Context) {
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

    pub(super) fn update_dialog_ui(&mut self, ctx: &egui::Context) {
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


    pub(super) fn dialogs_ui(&mut self, ctx: &egui::Context) {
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
            Dialog::DiskClean { .. } => "disk_clean",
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
            Dialog::DiskClean { .. } => self.start_disk_clean(),
        }
    }


    pub(super) fn dialog_body(&mut self, ui: &mut egui::Ui, dialog: &Dialog) -> DialogOutcome {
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
            Dialog::DiskClean {
                items,
                files,
                bytes,
            } => {
                dialog_header(
                    ui,
                    Icon::Trash,
                    RED,
                    "确认清理 C 盘垃圾",
                    &format!(
                        "{} 项 · {} 个文件 · 约 {}",
                        items,
                        files,
                        util::format_size(*bytes)
                    ),
                );
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(bold(
                        format!(
                            "即将永久删除 {} 项垃圾（约 {}），不保留任何备份。",
                            items,
                            util::format_size(*bytes)
                        ),
                        13.5,
                        RED,
                    ))
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(8.0);
                bullet_list(
                    ui,
                    &[
                        "仅删除临时/缓存目录中的文件，不会触碰系统关键目录与个人文档；",
                        "正在使用中的文件会尝试安排到重启后删除，并在报告中标注；",
                        "Windows.old 删除后无法回退到之前的系统版本；",
                        "此操作不可恢复，请确认后再继续。",
                    ],
                    MUTED,
                );
                ui.add_space(6.0);
                inline_warning(
                    ui,
                    ORANGE,
                    "此操作不可恢复！被清理的临时文件、浏览器缓存与更新缓存将无法还原。",
                );
                ui.add_space(10.0);
                check_box(
                    ui,
                    &mut self.dialog_ack,
                    "我已知晓此操作不可恢复，仍要永久清理",
                );
                ui.add_space(16.0);
                dialog_footer(ui, |ui| {
                    if action_button(
                        ui,
                        Some(Icon::Trash),
                        "永久清理",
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

/// 对话框标题区：彩色图标块 + 标题 + 副标题。
pub(super) fn dialog_header(ui: &mut egui::Ui, icon: Icon, color: Color32, title: &str, subtitle: &str) {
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
pub(super) fn dialog_footer(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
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
pub(super) fn inline_warning(ui: &mut egui::Ui, color: Color32, text: &str) {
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
pub(super) fn bullet_list(ui: &mut egui::Ui, items: &[&str], color: Color32) {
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
pub(super) fn proc_block(ui: &mut egui::Ui, procs: &[ProcInfo], empty: &str, warn: &str) {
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

pub(super) fn proc_list(ui: &mut egui::Ui, procs: &[ProcInfo]) {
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
pub(super) fn render_report(ui: &mut egui::Ui, rep: &CleanReport) {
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

