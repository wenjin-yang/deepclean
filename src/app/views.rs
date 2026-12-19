//! 主界面各页面：顶栏、搜索框、软件列表、详情页、欢迎页、扫描区。

use super::*;

impl App {
    // -----------------------------------------------------------------------
    // 顶栏
    // -----------------------------------------------------------------------

    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut refresh_clicked = false;
        let mut open_quarantine = false;
        let mut open_disk_clean = false;
        let mut open_space = false;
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
                                if small_action_button(
                                    ui,
                                    Some(Icon::Box),
                                    "磁盘空间",
                                    ButtonKind::AccentTinted,
                                    true,
                                )
                                .on_hover_text("查看各个磁盘的容量与目录占用分布（只读分析）")
                                .clicked()
                                {
                                    open_space = true;
                                }
                                ui.add_space(2.0);
                                if small_action_button(
                                    ui,
                                    Some(Icon::Sparkles),
                                    "磁盘清理",
                                    ButtonKind::AccentTinted,
                                    true,
                                )
                                .on_hover_text("扫描并清理 C 盘临时文件、浏览器缓存与 Windows 更新残留")
                                    .clicked()
                                {
                                    open_disk_clean = true;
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
        if open_space {
            self.open_space();
        }
        if open_disk_clean {
            self.show_disk_clean = true;
            if self.disk_scan.is_none() && self.job.is_none() {
                self.start_disk_scan();
            }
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

    pub(super) fn search_box(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let height = 36.0;
        let (rect, bg_resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let id = ui.scope_id().with("deepclean_search_input");
        let focused = ui.memory(|m| m.has_focus(id));
        let has_text = !self.search.is_empty();
        let clear_rect =
            Rect::from_center_size(pos2(rect.right() - 19.0, rect.center().y), vec2(22.0, 22.0));
        let clear_resp = ui.interact(
            clear_rect,
            ui.scope_id().with("search_clear"),
            Sense::click(),
        );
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
                .hint_text(
                    RichText::new("搜索名称 / 发布者 / 版本")
                        .size(13.0)
                        .color(FAINT),
                )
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

    pub(super) fn app_list_panel(&mut self, ui: &mut egui::Ui) {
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
            self.scanned = false;
            self.scan_popup = false;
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

    pub(super) fn central_panel(&mut self, ui: &mut egui::Ui) {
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

                if self.show_space {
                    let mut scroll = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .id_salt("space_scroll");
                    if self.qa.is_some() {
                        scroll = scroll.vertical_scroll_offset(self.qa_scroll);
                    }
                    scroll.show(&mut cui, |ui| {
                        self.space_ui(ui);
                    });
                    return;
                }

                let Some(app) = self.current_app.clone() else {
                    if self.show_disk_clean {
                        let mut scroll = egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .id_salt("disk_scroll");
                        if self.qa.is_some() {
                            scroll = scroll.vertical_scroll_offset(self.qa_scroll);
                        }
                        scroll.show(&mut cui, |ui| {
                            self.disk_clean_ui(ui);
                        });
                    } else {
                        self.welcome_ui(&mut cui);
                    }
                    return;
                };
                if self.show_disk_clean {
                    let mut scroll = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .id_salt("disk_scroll");
                    if self.qa.is_some() {
                        scroll = scroll.vertical_scroll_offset(self.qa_scroll);
                    }
                    scroll.show(&mut cui, |ui| {
                        self.disk_clean_ui(ui);
                    });
                    return;
                }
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

    pub(super) fn notice_banner(&mut self, ui: &mut egui::Ui) {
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
        let close_resp = ui.interact(
            close_rect,
            ui.scope_id().with("notice_close"),
            Sense::click(),
        );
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
        p.galley(
            pos2(rect.left() + 16.0 + 22.0 + 18.0, gy),
            galley,
            text_color,
        );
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

    pub(super) fn welcome_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt("welcome_scroll")
            .show(ui, |ui| {
                let avail = ui.available_width();
                ui.add_space(6.0);

                // 品牌 Hero（紧凑排版，确保整页在一屏内展示完）
                let (logo_rect, _) = ui.allocate_exact_size(vec2(avail, 62.0), Sense::hover());
                let center = logo_rect.center();
                {
                    let p = ui.painter();
                    p.image(
                        self.logos.large.id(),
                        Rect::from_center_size(center, vec2(50.0, 50.0)),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // 双色标题 Deep + Clean
                let (title_rect, _) =
                    ui.allocate_exact_size(vec2(avail, 32.0), Sense::hover());
                {
                    let p = ui.painter();
                    let g1 = p.layout_no_wrap(
                        "Deep".to_owned(),
                        bold_font(25.0),
                        Color32::PLACEHOLDER,
                    );
                    let g2 = p.layout_no_wrap(
                        "Clean".to_owned(),
                        bold_font(25.0),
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
                    ui.allocate_exact_size(vec2(avail, 18.0), Sense::hover());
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
                ui.add_space(2.0);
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
                ui.add_space(10.0);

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
                let gap = 10.0;
                let grid_w = ui.available_width().min(840.0);
                let grid_x = ui.cursor().min.x + ((ui.available_width() - grid_w) * 0.5).max(0.0);
                let card_w = ((grid_w - gap) * 0.5).max(60.0);
                let pad = 10.0;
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
                for (i, (title, desc, icon, color)) in steps.iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let x = grid_x + col as f32 * (card_w + gap);
                    let y = grid_rect.top() + row as f32 * (card_h + gap);
                    let rect = Rect::from_min_size(pos2(x, y), vec2(card_w, card_h));
                    step_card(ui, rect, &format!("0{}", i + 1), title, desc, *icon, *color);
                }
                ui.add_space(8.0);

                // 安全机制横条（与上方网格同宽对齐，详情在悬停提示中）
                {
                    let pad_x = 14.0;
                    let pad_y = 8.0;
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
                ui.add_space(4.0);

                // 快捷入口：C 盘清理 + 磁盘空间（并排两张卡片，与上方网格同宽）
                {
                    let card_h = 46.0;
                    let entry_gap = 10.0;
                    let entry_w = ((grid_w - entry_gap) * 0.5).max(120.0);
                    let (area, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), card_h),
                        Sense::hover(),
                    );
                    let left = Rect::from_min_size(pos2(grid_x, area.top()), vec2(entry_w, card_h));
                    let right = Rect::from_min_size(
                        pos2(left.right() + entry_gap, area.top()),
                        vec2(entry_w, card_h),
                    );
                    if quick_entry(
                        ui,
                        left,
                        ui.scope_id().with("welcome_disk_clean_entry"),
                        Icon::Sparkles,
                        CYAN,
                        "C 盘清理",
                        "清理临时文件、浏览器缓存与更新残留",
                        "只读扫描 · 每类可单独勾选 · 清理前二次确认",
                    ) {
                        self.show_disk_clean = true;
                        if self.disk_scan.is_none() && self.job.is_none() {
                            self.start_disk_scan();
                        }
                    }
                    if quick_entry(
                        ui,
                        right,
                        ui.scope_id().with("welcome_space_entry"),
                        Icon::Box,
                        ACCENT,
                        "磁盘空间",
                        "查看各个磁盘容量与目录占用分布",
                        "只读分析 · 矩形树图展示 · 点击目录进入下一级",
                    ) {
                        self.open_space();
                    }
                    ui.add_space(4.0);
                }
            });
    }

    pub(super) fn app_details_ui(&mut self, ui: &mut egui::Ui, app: &InstalledApp) {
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
        paint_top_highlight(ui.painter(), hero_resp.response.rect, 16.0, 30);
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
            stat_tile(ui, tile_w, Icon::Building, VIOLET, "发布者", &publisher).on_hover_text(
                if app.publisher.trim().is_empty() {
                    "未登记发布者".to_string()
                } else {
                    app.publisher.clone()
                },
            );
            stat_tile(ui, tile_w, Icon::Tag, CYAN, "版本", &version)
                .on_hover_text(format!("版本：{version}"));
            stat_tile(ui, tile_w, Icon::Box, ORANGE, "占用空间", &size_text)
                .on_hover_text("来自注册表 EstimatedSize，可能与实际占用略有出入");
            stat_tile(ui, tile_w, Icon::Calendar, GREEN, "安装日期", &date_text).on_hover_text(
                if app.install_date.trim().is_empty() {
                    "未登记安装日期".to_string()
                } else {
                    format!("原始值：{}", app.install_date)
                },
            );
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

    pub(super) fn scan_section_ui(
        &mut self,
        ui: &mut egui::Ui,
        app: &InstalledApp,
        show_header: bool,
    ) {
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
            if small_action_button(
                ui,
                Some(Icon::Refresh),
                "重新扫描",
                ButtonKind::Neutral,
                !busy,
            )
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
                                badge_icon(
                                    ui,
                                    &format!("已选 {checked_count} 项"),
                                    GREEN,
                                    Icon::Check,
                                );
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
                    paint_progress_bar(ui.painter(), bar_rect, ratio, CARD_ALT, ACCENT);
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
                    if action_button(
                        ui,
                        Some(Icon::Refresh),
                        "重新扫描",
                        ButtonKind::Neutral,
                        !busy,
                    )
                    .clicked()
                    {
                        do_rescan = true;
                    }
                    let (sep_rect, _) = ui.allocate_exact_size(vec2(1.0, 22.0), Sense::hover());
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
            let hover_t =
                ui.ctx()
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
                p.rect_stroke(hrect, 12.0, Stroke::new(1.0, border), StrokeKind::Inside);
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
                let tile =
                    Rect::from_min_size(pos2(hrect.left() + 35.0, cy - 12.0), vec2(24.0, 24.0));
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
                    if open {
                        TEXT
                    } else {
                        mix(TEXT_SOFT, TEXT, hover_t)
                    },
                );
                let right_text = format!(
                    "{group_checked}/{} 已选  ·  {}",
                    indices.len(),
                    util::format_size(group_bytes)
                );
                let rg =
                    p.layout_no_wrap(right_text, FontId::proportional(11.8), Color32::PLACEHOLDER);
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
    // C 盘清理页
    // -----------------------------------------------------------------------

    pub(super) fn disk_clean_ui(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        let mut do_scan = false;
        let mut do_clean = false;
        let mut do_close = false;
        let mut select_all = false;
        let mut select_none = false;

        // 标题行
        ui.horizontal(|ui| {
            paint_icon_tile(ui, Icon::Sparkles, 38.0, CYAN);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(bold("C 盘清理", 20.0, TEXT));
                ui.label(label_text(
                    "只读扫描系统垃圾、浏览器缓存与 Windows 更新残留 · 清理前二次确认",
                    11.8,
                    MUTED,
                ));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if small_action_button(ui, Some(Icon::Close), "关闭", ButtonKind::Ghost, true)
                    .on_hover_text("返回软件卸载界面")
                    .clicked()
                {
                    do_close = true;
                }
            });
        });
        ui.add_space(12.0);

        // C 盘空间概览
        let mut disk_space: Option<(u64, u64)> = None;
        if let Some(scan) = &self.disk_scan {
            if let (Some(free), Some(total)) = (scan.free_bytes, scan.total_bytes) {
                disk_space = Some((free, total));
            }
        } else if let Some((free, total)) = util::disk_space(std::path::Path::new("C:\\")) {
            disk_space = Some((free, total));
        }
        if let Some((free, total)) = disk_space {
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::same(14))
                .shadow(SHADOW_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                        badge_icon(
                            ui,
                            &format!("C 盘可用 {}", util::format_size(free)),
                            ACCENT,
                            Icon::Box,
                        );
                        badge(ui, &format!("总容量 {}", util::format_size(total)), MUTED);
                        let used = total.saturating_sub(free);
                        let pct = if total > 0 {
                            used as f64 / total as f64 * 100.0
                        } else {
                            0.0
                        };
                        badge(
                            ui,
                            &format!("已使用 {pct:.0}%"),
                            if pct >= 90.0 {
                                RED
                            } else if pct >= 75.0 {
                                ORANGE
                            } else {
                                MUTED
                            },
                        );
                    });
                    ui.add_space(8.0);
                    let ratio = if total > 0 {
                        (total.saturating_sub(free) as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (bar_rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                    let bar_color = if ratio >= 0.9 {
                        RED
                    } else if ratio >= 0.75 {
                        ORANGE
                    } else {
                        ACCENT
                    };
                    paint_progress_bar(ui.painter(), bar_rect, ratio, CARD_ALT, bar_color);
                });
            ui.add_space(10.0);
        }

        // 磁盘任务进度
        let disk_job: Option<(String, Option<String>)> =
            self.job.as_ref().and_then(|job| match job.kind {
                JobKind::DiskScan | JobKind::DiskClean => {
                    Some((job.label.clone(), job.log.last().cloned()))
                }
                _ => None,
            });
        if let Some((label, last)) = disk_job {
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, alpha(ACCENT, 95)))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(16, 14))
                .shadow(SHADOW_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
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
            ui.add_space(10.0);
        }

        // 尚未扫描
        let has_scan = self.disk_scan.is_some();
        if !has_scan {
            if !busy {
                egui::Frame::NONE
                    .fill(CARD_ALT)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(16))
                    .shadow(SHADOW_CARD)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            paint_icon_tile(ui, Icon::Sparkles, 40.0, CYAN);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(bold("尚未扫描 C 盘垃圾", 14.0, TEXT));
                                ui.add(
                                    egui::Label::new(label_text(
                                        "扫描用户/系统临时文件、崩溃转储、错误报告、预读取与缩略图缓存、浏览器缓存，以及 Windows 更新下载缓存、传递优化缓存与 Windows.old。扫描过程只读，不会修改任何内容。",
                                        12.6,
                                        MUTED,
                                    ))
                                    .wrap()
                                    .selectable(false),
                                );
                            });
                        });
                        ui.add_space(12.0);
                        if action_button(
                            ui,
                            Some(Icon::Search),
                            "开始扫描 C 盘",
                            ButtonKind::Primary,
                            !busy,
                        )
                        .clicked()
                        {
                            do_scan = true;
                        }
                    });
            }
            if do_scan {
                self.start_disk_scan();
            }
            if do_close {
                self.show_disk_clean = false;
            }
            return;
        }

        // 已扫描：概览
        let Some(scan) = self.disk_scan.as_ref() else {
            return;
        };
        let total_items = scan.items.len();
        let checked_count = scan.items.iter().filter(|i| i.checked).count();
        let checked_bytes: u64 = scan
            .items
            .iter()
            .filter(|i| i.checked)
            .map(|i| i.size)
            .sum();
        let checked_files: usize = scan
            .items
            .iter()
            .filter(|i| i.checked)
            .map(|i| i.file_count)
            .sum();
        let all_bytes: u64 = scan.items.iter().map(|i| i.size).sum();
        let notes = scan.notes.clone();

        if total_items == 0 {
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, alpha(GREEN, 95)))
                .corner_radius(6.0)
                .inner_margin(Margin::same(16))
                .shadow(SHADOW_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        paint_icon_tile(ui, Icon::CheckCircle, 42.0, GREEN);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(bold("C 盘很干净", 14.5, GREEN));
                            ui.add(
                                egui::Label::new(label_text(
                                    "没有发现可清理的临时文件、浏览器缓存或更新残留。",
                                    12.8,
                                    TEXT_SOFT,
                                ))
                                .wrap()
                                .selectable(false),
                            );
                        });
                    });
                });
            ui.add_space(10.0);
            if small_action_button(
                ui,
                Some(Icon::Refresh),
                "重新扫描",
                ButtonKind::Neutral,
                !busy,
            )
            .clicked()
            {
                do_scan = true;
            }
        } else {
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::same(16))
                .shadow(SHADOW_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                        ui.label(bold(format!("发现 {total_items} 类垃圾"), 15.5, TEXT));
                        badge_icon(
                            ui,
                            &format!("已选 {checked_count} 项"),
                            GREEN,
                            Icon::Check,
                        );
                        badge_icon(
                            ui,
                            &format!("已选约 {}", util::format_size(checked_bytes)),
                            ACCENT,
                            Icon::Box,
                        );
                        badge(
                            ui,
                            &format!("总计约 {}", util::format_size(all_bytes)),
                            MUTED,
                        );
                    });
                    ui.label(label_text(
                        format!(
                            "已选 {} 个文件；默认勾选低风险且具备权限的项目，中风险项请确认后再勾选。",
                            checked_files
                        ),
                        11.8,
                        MUTED,
                    ));
                    ui.add_space(8.0);
                    let ratio = if all_bytes > 0 {
                        checked_bytes as f32 / all_bytes as f32
                    } else {
                        0.0
                    };
                    let (bar_rect, bar_resp) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 8.0),
                        Sense::hover(),
                    );
                    paint_progress_bar(ui.painter(), bar_rect, ratio, CARD_ALT, ACCENT);
                    bar_resp.on_hover_text("已选垃圾占全部可清理空间的比例");
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        if action_button(
                            ui,
                            Some(Icon::Trash),
                            &format!("清理选中项 ({checked_count})"),
                            ButtonKind::TintedDanger,
                            checked_count > 0 && !busy,
                        )
                        .on_hover_text("永久删除所选垃圾（不保留备份），清理前需二次确认")
                        .clicked()
                        {
                            do_clean = true;
                        }
                        if action_button(
                            ui,
                            Some(Icon::Refresh),
                            "重新扫描",
                            ButtonKind::Neutral,
                            !busy,
                        )
                        .clicked()
                        {
                            do_scan = true;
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
                    });
                });
            ui.add_space(10.0);
        }

        if select_all && let Some(scan) = &mut self.disk_scan {
            for it in &mut scan.items {
                it.checked = true;
            }
        }
        if select_none && let Some(scan) = &mut self.disk_scan {
            for it in &mut scan.items {
                it.checked = false;
            }
        }

        // 空间分布矩阵已移入独立的「磁盘空间」页面。

        // 清理报告
        if let Some(rep) = self.disk_report.clone() {
            render_disk_report(ui, &rep);
            ui.add_space(10.0);
        }

        // 扫描提示
        if !notes.is_empty() {
            egui::Frame::NONE
                .fill(CARD_ALT)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for n in &notes {
                        ui.add(
                            egui::Label::new(label_text(format!("· {n}"), 11.4, MUTED))
                                .wrap()
                                .selectable(false),
                        );
                    }
                });
            ui.add_space(10.0);
        }

        // 分类列表
        let admin = winutil::is_admin();
        for cat in diskclean::JunkCategory::ALL {
            let mut indices: Vec<usize> = Vec::new();
            if let Some(scan) = &self.disk_scan {
                for (i, it) in scan.items.iter().enumerate() {
                    if it.category == cat {
                        indices.push(i);
                    }
                }
            }
            if indices.is_empty() {
                continue;
            }
            let (icon, color) = match cat {
                diskclean::JunkCategory::SystemTemp => (Icon::Trash, ACCENT),
                diskclean::JunkCategory::BrowserCache => (Icon::Apps, CYAN),
                diskclean::JunkCategory::WindowsUpdate => (Icon::Download, VIOLET),
            };
            section_header(ui, icon, color, cat.label(), Some(cat.hint()));
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for i in &indices {
                        if let Some(scan) = &mut self.disk_scan {
                            let _ = admin;
                            junk_row(ui, &mut scan.items[*i]);
                        }
                    }
                });
            ui.add_space(12.0);
        }
        ui.add_space(4.0);

        if do_clean {
            self.request_disk_clean();
        }
        if do_scan {
            self.start_disk_scan();
        }
        if do_close {
            self.show_disk_clean = false;
        }
    }
    pub(super) fn space_ui(&mut self, ui: &mut egui::Ui) {
        let mut do_close = false;
        let mut do_refresh = false;
        let mut pick_drive: Option<(String, PathBuf)> = None;
        let mut nav_to: Option<PathBuf> = None;
        let busy_space = self
            .job
            .as_ref()
            .map(|j| matches!(j.kind, JobKind::SpaceScan))
            .unwrap_or(false);

        // ----- 标题行 -----
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    paint_icon_tile(ui, Icon::Box, 34.0, CYAN);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(bold("磁盘空间", 18.0, TEXT));
                        ui.label(label_text(
                            "只读分析 · 查看各个磁盘的容量与目录占用分布",
                            12.0,
                            MUTED,
                        ));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if action_button(ui, Some(Icon::Close), "关闭", ButtonKind::Neutral, true)
                            .clicked()
                        {
                            do_close = true;
                        }
                        ui.add_space(2.0);
                        let refresh_enabled = self.job.is_none()
                            || self
                                .job
                                .as_ref()
                                .map(|j| matches!(j.kind, JobKind::SpaceScan))
                                .unwrap_or(false);
                        if action_button(
                            ui,
                            Some(Icon::Refresh),
                            "刷新当前",
                            ButtonKind::Neutral,
                            refresh_enabled,
                        )
                        .on_hover_text("重新统计当前所在目录的占用（不清空其他已缓存目录）")
                        .clicked()
                        {
                            do_refresh = true;
                        }
                    });
                });
            });
        ui.add_space(6.0);

        // ----- 磁盘卡片列表 -----
        let drives = self.drives.clone();
        if drives.is_empty() {
            egui::Frame::NONE
                .fill(CARD_ALT)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(label_text("未检测到可用的本地固定磁盘。", 12.0, MUTED));
                });
        } else {
            let gap = 10.0;
            let cols = if drives.len() == 1 { 1 } else { 2 };
            let tile_w = if cols == 1 {
                ui.available_width()
            } else {
                ((ui.available_width() - gap) * 0.5).max(180.0)
            };
            let tile_h = 78.0;
            let rows = drives.len().div_ceil(cols);
            let (area, _) = ui.allocate_exact_size(
                vec2(
                    ui.available_width(),
                    tile_h * rows as f32 + gap * (rows as f32 - 1.0),
                ),
                Sense::hover(),
            );
            for (i, d) in drives.iter().enumerate() {
                let col = i % cols;
                let row = i / cols;
                let rect = Rect::from_min_size(
                    pos2(
                        area.left() + col as f32 * (tile_w + gap),
                        area.top() + row as f32 * (tile_h + gap),
                    ),
                    vec2(tile_w, tile_h),
                );
                let selected = self.space_drive.as_deref() == Some(d.letter.as_str());
                let resp = ui.interact(rect, ui.scope_id().with(("drive_card", i)), Sense::click());
                let hovered = resp.hovered();
                let p = ui.painter();
                p.rect_filled(
                    rect,
                    6.0,
                    if selected || hovered {
                        CARD_HOVER
                    } else {
                        CARD
                    },
                );
                p.rect_stroke(
                    rect,
                    6.0,
                    Stroke::new(
                        1.0,
                        if selected {
                            alpha(ACCENT, 180)
                        } else if hovered {
                            alpha(ACCENT, 110)
                        } else {
                            BORDER
                        },
                    ),
                    StrokeKind::Inside,
                );
                let inner = rect.shrink2(vec2(12.0, 10.0));
                let label = if d.label.trim().is_empty() {
                    "本地磁盘"
                } else {
                    d.label.trim()
                };
                p.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    format!("{}  {}", d.letter, label),
                    bold_font(13.5),
                    TEXT,
                );
                p.text(
                    inner.right_top(),
                    Align2::RIGHT_TOP,
                    format!("可用 {}", util::format_size(d.free)),
                    FontId::proportional(11.4),
                    ACCENT_LIGHT,
                );
                // 使用率进度条
                let ratio = if d.total > 0 {
                    (d.used() as f32 / d.total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let bar = Rect::from_min_size(
                    pos2(inner.left(), inner.top() + 27.0),
                    vec2(inner.width(), 6.0),
                );
                p.rect_filled(bar, 3.0, INPUT_BG);
                let bar_color = if ratio >= 0.9 {
                    RED
                } else if ratio >= 0.75 {
                    ORANGE
                } else {
                    ACCENT
                };
                if ratio > 0.0 {
                    let fill = Rect::from_min_size(
                        bar.min,
                        vec2((bar.width() * ratio).max(2.0), bar.height()),
                    );
                    p.rect_filled(fill, 3.0, bar_color);
                }
                p.text(
                    pos2(inner.left(), inner.bottom()),
                    Align2::LEFT_BOTTOM,
                    format!(
                        "已用 {} / 共 {}",
                        util::format_size(d.used()),
                        util::format_size(d.total)
                    ),
                    FontId::proportional(10.8),
                    MUTED,
                );
                p.text(
                    pos2(inner.right(), inner.bottom()),
                    Align2::RIGHT_BOTTOM,
                    format!("{:.0}%", ratio * 100.0),
                    bold_font(11.2),
                    bar_color,
                );
                let tip = format!(
                    "{} · 已用 {} / 共 {}\n剩余 {}（已用 {:.1}%）\n点击查看此磁盘的目录占用",
                    d.letter,
                    util::format_size(d.used()),
                    util::format_size(d.total),
                    util::format_size(d.free),
                    ratio * 100.0
                );
                if resp.on_hover_text(tip).clicked() {
                    pick_drive = Some((d.letter.clone(), d.root.clone()));
                }
            }
            ui.add_space(10.0);
        }

        // ----- 当前目录面包屑 -----
        let cur_path = self
            .space_scan
            .as_ref()
            .map(|s| s.path.clone())
            .or_else(|| self.selected_drive_root());
        if let Some(cur) = cur_path {
            let parts = space::breadcrumb_parts(&cur);
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        let mut crumb: Option<PathBuf> = None;
                        let last_idx = parts.len().saturating_sub(1);
                        for (i, (name, path)) in parts.iter().enumerate() {
                            if i > 0 {
                                ui.label(label_text("›", 12.0, FAINT));
                            }
                            let is_last = i == last_idx;
                            let color = if is_last { TEXT } else { ACCENT_LIGHT };
                            if text_button(ui, name, color).clicked() && !is_last {
                                crumb = Some(path.clone());
                            }
                        }
                        if let Some(p) = crumb {
                            nav_to = Some(p);
                        }
                        let parent = cur.parent().filter(|p| *p != cur).map(|p| p.to_path_buf());
                        if let Some(parent) = parent {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if text_button(ui, "↑ 上一级", ACCENT_LIGHT).clicked() {
                                    nav_to = Some(parent);
                                }
                            });
                        }
                    });
                });
            ui.add_space(10.0);
        }

        // ----- 扫描状态 / 当前目录结果 -----
        if busy_space {
            let (pf, pb, pd) = self.space_progress;
            let scanning = self.space_scanning_path.clone().unwrap_or_default();
            let showing_cached = self.space_scan.is_some();
            let cached_note = if showing_cached {
                match &self.space_stamp {
                    Some(st) => format!("（下方先展示上次结果 {st}）"),
                    None => "（下方先展示上次结果）".to_string(),
                }
            } else {
                "（完成的目录会逐步出现）".to_string()
            };
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(15.0).color(ACCENT));
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(label_text(
                                format!(
                                    "正在{} {} …",
                                    if showing_cached { "刷新" } else { "统计" },
                                    util::truncate(&scanning.display().to_string(), 46)
                                ),
                                12.2,
                                TEXT_SOFT,
                            ));
                            let detail = if pf > 0 {
                                format!(
                                    "已扫描 {} 个文件 · {} · {} 个目录{}",
                                    pf,
                                    util::format_size(pb),
                                    pd,
                                    if showing_cached {
                                        cached_note.as_str()
                                    } else {
                                        "（完成的目录会逐步出现）"
                                    }
                                )
                            } else {
                                "准备中…".to_string()
                            };
                            ui.label(label_text(detail, 11.2, MUTED));
                        });
                    });
                });
            ui.add_space(10.0);
        }
        // 扫描进行中且尚未有完整结果时，用已完成的子项拼出占位结果渐进展示。
        let mut display_scan = self.space_scan.clone();
        if busy_space && self.space_scan.is_none() && !self.space_partial.is_empty() {
            let mut entries = self.space_partial.clone();
            entries.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
            let total_size = entries.iter().map(|e| e.size).sum();
            let total_files = entries.iter().map(|e| e.file_count).sum();
            display_scan = Some(space::DirScan {
                path: self.space_scanning_path.clone().unwrap_or_default(),
                total_size,
                total_files,
                entries,
                denied: 0,
            });
        }
        if let Some(scan) = display_scan {
            // 概览行
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
                        ui.label(label_text(
                            format!("当前目录共 {} 个文件", scan.total_files),
                            11.6,
                            TEXT_SOFT,
                        ));
                        ui.label(label_text(
                            format!("占用 {}", util::format_size(scan.total_size)),
                            11.6,
                            ACCENT_LIGHT,
                        ));
                        ui.label(label_text(
                            format!("{} 个子项", scan.entries.len()),
                            11.6,
                            MUTED,
                        ));
                        if scan.denied > 0 {
                            ui.label(label_text(
                                format!("{} 个子项无权限读取", scan.denied),
                                11.6,
                                MUTED,
                            ));
                        }
                    });
                });
            ui.add_space(10.0);

            // 矩形树图
            if !scan.entries.is_empty() {
                let mut clicked_tile: Option<usize> = None;
                egui::Frame::NONE
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(6.0)
                    .inner_margin(Margin::same(12))
                    .shadow(SHADOW_CARD)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(bold("占用分布", 13.0, TEXT));
                            ui.label(label_text(
                                "面积与占用空间成正比 · 点击目录方块进入下一级",
                                11.2,
                                MUTED,
                            ));
                        });
                        ui.add_space(8.0);
                        clicked_tile = space_treemap_ui(ui, &scan);
                    });
                if let Some(idx) = clicked_tile
                    && let Some(e) = scan.entries.get(idx)
                    && e.is_dir
                    && !e.is_aggregate
                {
                    nav_to = Some(e.path.clone());
                }
                ui.add_space(12.0);

                // 占用排行列表
                section_header(
                    ui,
                    Icon::Box,
                    CYAN,
                    "占用排行",
                    Some("按占用空间排序 · 点击目录行进入下一级"),
                );
                ui.add_space(8.0);
                egui::Frame::NONE
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(6.0)
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        space_list_header(ui);
                        let mut row_click: Option<PathBuf> = None;
                        let last = scan.entries.len().saturating_sub(1);
                        for (idx, e) in scan.entries.iter().enumerate() {
                            if space_entry_row(ui, idx, e, scan.total_size, idx == last) {
                                row_click = Some(e.path.clone());
                            }
                        }
                        if let Some(p) = row_click {
                            nav_to = Some(p);
                        }
                    });
                ui.add_space(10.0);
            }

            // 说明
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 4.0);
                ui.label(label_text(
                    "只读分析：不会修改、移动或删除任何文件。",
                    11.2,
                    MUTED,
                ));
                ui.label(label_text(
                    "符号链接 / 联接点不计入，避免重复统计。",
                    11.2,
                    MUTED,
                ));
            });
            ui.add_space(4.0);
        } else if !busy_space {
            egui::Frame::NONE
                .fill(CARD_ALT)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(label_text("选择上方磁盘查看目录占用分布。", 12.0, MUTED));
                });
        }

        if do_close {
            self.show_space = false;
        }
        if do_refresh {
            self.refresh_drives();
            // 只刷新当前所在目录：让其自身与旧子目录预览缓存失效，不清空其他目录缓存。
            let cur = self
                .space_scan
                .as_ref()
                .map(|s| s.path.clone())
                .or_else(|| self.space_scanning_path.clone())
                .or_else(|| self.selected_drive_root());
            if let Some(cur) = cur {
                self.invalidate_space_dir(&cur);
                self.start_space_scan(cur);
            }
        }
        if let Some((letter, root)) = pick_drive {
            self.select_drive(letter, root);
        }
        if let Some(p) = nav_to {
            self.space_scan = None;
            self.start_space_scan(p);
        }
    }
}

/// 欢迎页快捷入口卡片（整卡可点），返回是否被点击。
#[allow(clippy::too_many_arguments)]
fn quick_entry(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    color: Color32,
    title: &str,
    desc: &str,
    tip: &str,
) -> bool {
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    p.rect_filled(rect, 6.0, if hovered { CARD_HOVER } else { CARD });
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, if hovered { alpha(color, 150) } else { BORDER }),
        StrokeKind::Inside,
    );
    let tile_rect = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.center().y - 14.0),
        vec2(28.0, 28.0),
    );
    paint_icon_tile_rect(p, tile_rect, icon, color);
    let tx = tile_rect.right() + 10.0;
    let text_w = (rect.right() - 12.0 - tx - 46.0).max(40.0);
    p.galley(
        pos2(tx, rect.center().y - 17.0),
        p.layout_no_wrap(title.to_owned(), bold_font(12.6), TEXT),
        TEXT,
    );
    let budget = ((text_w / 11.0).max(4.0)) as usize;
    p.galley(
        pos2(tx, rect.center().y + 1.0),
        p.layout_no_wrap(
            util::truncate(desc, budget),
            FontId::proportional(11.0),
            Color32::PLACEHOLDER,
        ),
        MUTED,
    );
    let act = p.layout_no_wrap(
        "打开 →".to_owned(),
        bold_font(11.8),
        if hovered { ACCENT_LIGHT } else { color },
    );
    p.galley(
        pos2(
            rect.right() - 12.0 - act.size().x,
            rect.center().y - act.size().y * 0.5,
        ),
        act,
        color,
    );
    resp.on_hover_text(tip).clicked()
}

/// C 盘清理报告卡片。
fn render_disk_report(ui: &mut egui::Ui, rep: &DiskCleanReport) {
    let border = if rep.failed.is_empty() {
        alpha(GREEN, 95)
    } else {
        alpha(ORANGE, 95)
    };
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(6.0)
        .inner_margin(Margin::same(14))
        .shadow(SHADOW_CARD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                paint_icon_tile(ui, Icon::CheckCircle, 34.0, GREEN);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(bold("C 盘清理报告", 14.5, TEXT));
                    ui.label(label_text(
                        format!("完成时间：{} · 已选 {} 项", rep.finished_at, rep.selected),
                        11.2,
                        FAINT,
                    ));
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                badge_icon(
                    ui,
                    &format!("成功 {} 项", rep.removed_items),
                    GREEN,
                    Icon::Check,
                );
                badge_icon(
                    ui,
                    &format!("删除 {} 个文件", rep.removed_files),
                    ACCENT,
                    Icon::FileText,
                );
                badge_icon(
                    ui,
                    &format!("释放约 {}", util::format_size(rep.freed_bytes)),
                    ACCENT,
                    Icon::Box,
                );
                if !rep.pending_reboot.is_empty() {
                    badge_icon(
                        ui,
                        &format!("待重启删除 {} 项", rep.pending_reboot.len()),
                        ORANGE,
                        Icon::Clock,
                    );
                }
                if !rep.failed.is_empty() {
                    badge_icon(
                        ui,
                        &format!("失败 {} 项", rep.failed.len()),
                        RED,
                        Icon::Alert,
                    );
                }
            });
            if !rep.pending_reboot.is_empty() {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(label_text(
                        "以下项目被占用，已安排到下次重启后删除：",
                        11.4,
                        ORANGE,
                    ))
                    .wrap()
                    .selectable(false),
                );
                for p in rep.pending_reboot.iter().take(4) {
                    ui.add(
                        egui::Label::new(
                            RichText::new(p).font(FontId::monospace(11.0)).color(MUTED),
                        )
                        .wrap()
                        .selectable(false),
                    );
                }
                if rep.pending_reboot.len() > 4 {
                    ui.label(label_text(
                        format!("… 等 {} 项", rep.pending_reboot.len()),
                        11.0,
                        FAINT,
                    ));
                }
            }
            if !rep.failed.is_empty() {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(label_text("以下项目未能清理：", 11.4, ORANGE))
                        .wrap()
                        .selectable(false),
                );
                for (name, err) in rep.failed.iter().take(4) {
                    ui.add(
                        egui::Label::new(label_text(
                            format!("{name}：{}", util::truncate(err, 160)),
                            11.2,
                            MUTED,
                        ))
                        .wrap()
                        .selectable(false),
                    );
                }
                if rep.failed.len() > 4 {
                    ui.label(label_text(
                        format!("… 等 {} 项", rep.failed.len()),
                        11.0,
                        FAINT,
                    ));
                }
            }
        });
}

/// 空间条目配色（轮换类别色；聚合项用中性灰色）。
fn space_entry_color(idx: usize, e: &space::SpaceEntry) -> Color32 {
    const PALETTE: [Color32; 6] = [ACCENT, CYAN, VIOLET, GREEN, ORANGE, ACCENT_LIGHT];
    if e.is_aggregate {
        MUTED
    } else {
        PALETTE[idx % PALETTE.len()]
    }
}

/// 矩形树图布局：面积与权重（占用空间）成正比，返回每个条目的矩形。
fn treemap_layout(area: Rect, entries: &[(usize, f64)]) -> Vec<(usize, Rect)> {
    fn rec(rect: Rect, items: &[(usize, f64)], out: &mut Vec<(usize, Rect)>) {
        if items.is_empty() {
            return;
        }
        if items.len() == 1 {
            out.push((items[0].0, rect));
            return;
        }
        if rect.width() < 2.0 || rect.height() < 2.0 {
            for it in items {
                out.push((it.0, rect));
            }
            return;
        }
        let total: f64 = items.iter().map(|i| i.1).sum::<f64>().max(f64::EPSILON);
        // 找一个使前半部分权重接近一半的分割点（每边至少保留 1 项）
        let mut acc = 0.0;
        let mut split = 1usize;
        for (i, it) in items.iter().enumerate() {
            acc += it.1;
            if i + 1 >= items.len() {
                break;
            }
            if acc >= total * 0.5 {
                split = i + 1;
                break;
            }
        }
        let split = split.clamp(1, items.len() - 1);
        let left_w: f64 = items[..split].iter().map(|i| i.1).sum();
        let frac = (left_w / total).clamp(0.03, 0.97) as f32;
        let (a, b) = if rect.width() >= rect.height() {
            let x = rect.left() + rect.width() * frac;
            (
                Rect::from_min_max(rect.min, pos2(x, rect.bottom())),
                Rect::from_min_max(pos2(x, rect.top()), rect.max),
            )
        } else {
            let y = rect.top() + rect.height() * frac;
            (
                Rect::from_min_max(rect.min, pos2(rect.right(), y)),
                Rect::from_min_max(pos2(rect.left(), y), rect.max),
            )
        };
        rec(a, &items[..split], out);
        rec(b, &items[split..], out);
    }

    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = Vec::new();
    rec(area, &sorted, &mut out);
    out
}

/// 占用排行列表的表头行。
fn space_list_header(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    p.text(
        pos2(rect.left() + 66.0, y),
        Align2::LEFT_CENTER,
        "条目",
        FontId::proportional(10.8),
        FAINT,
    );
    p.text(
        pos2(rect.right() - 30.0, y),
        Align2::RIGHT_CENTER,
        "占用空间 · 占比",
        FontId::proportional(10.8),
        FAINT,
    );
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, alpha(TEXT, 16)),
    );
}

/// 占用排行列表行（目录可点击进入下一级），返回是否被点击。
/// 布局参考 Argus 列表风格：序号 + 图标底块 + 名称/副标题 + 右侧大小与占比 + 底部比例条。
fn space_entry_row(
    ui: &mut egui::Ui,
    idx: usize,
    e: &space::SpaceEntry,
    total: u64,
    last: bool,
) -> bool {
    let width = ui.available_width();
    let row_h = 50.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
    let clickable = e.is_dir && !e.is_aggregate;
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("space_row", idx)),
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = resp.hovered() && clickable;
    let share = if total > 0 {
        e.size as f64 / total as f64
    } else {
        0.0
    };
    let p = ui.painter();
    if hovered {
        p.rect_filled(rect.shrink2(vec2(0.0, 2.0)), 5.0, CARD_HOVER);
    }

    // 序号
    let rank = if e.is_aggregate {
        "--".to_string()
    } else {
        format!("{:02}", idx + 1)
    };
    p.text(
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::CENTER_CENTER,
        rank,
        FontId::monospace(10.8),
        if idx < 3 && !e.is_aggregate {
            ACCENT_LIGHT
        } else {
            FAINT
        },
    );

    // 图标底块（中性深灰底 + 细描边，目录用强调蓝图标）
    let tile = Rect::from_min_size(
        pos2(rect.left() + 26.0, rect.center().y - 14.0),
        vec2(28.0, 28.0),
    );
    let (tile_fill, tile_stroke, icon_color) = if e.is_aggregate {
        (CARD_ALT, BORDER, MUTED)
    } else if e.is_dir {
        (alpha(ACCENT, 22), alpha(ACCENT, 70), ACCENT_LIGHT)
    } else {
        (CARD_ALT, BORDER, TEXT_SOFT)
    };
    p.rect(
        tile,
        6.0,
        tile_fill,
        Stroke::new(1.0, tile_stroke),
        StrokeKind::Inside,
    );
    let icon = if e.is_aggregate {
        Icon::Box
    } else if e.is_dir {
        Icon::Folder
    } else {
        Icon::FileText
    };
    draw_icon(p, tile.center(), 15.0, icon, icon_color, 1.4);

    let text_left = tile.right() + 12.0;
    let right_edge = rect.right() - 30.0;
    let name_right = right_edge - 92.0;
    let name_budget = (((name_right - text_left) / 12.0).max(4.0)) as usize;
    let name_color = if e.is_aggregate {
        MUTED
    } else if hovered {
        ACCENT_LIGHT
    } else {
        TEXT
    };
    p.text(
        pos2(text_left, rect.top() + 15.0),
        Align2::LEFT_CENTER,
        util::truncate(&e.name, name_budget),
        FontId::proportional(12.6),
        name_color,
    );

    let kind_tag = if e.is_aggregate {
        "其余较小条目已合并".to_string()
    } else if e.is_dir {
        format!("{} 个文件 · 目录", e.file_count)
    } else {
        "文件".to_string()
    };
    p.text(
        pos2(text_left, rect.top() + 32.0),
        Align2::LEFT_CENTER,
        kind_tag,
        FontId::proportional(11.0),
        MUTED,
    );

    // 比例条（横向贯穿名称区域，长度按占当前目录比例）
    let bar_rect = Rect::from_min_size(
        pos2(text_left, rect.top() + 42.0),
        vec2((name_right - text_left).max(20.0), 3.0),
    );
    paint_progress_bar(
        p,
        bar_rect,
        share as f32,
        alpha(TEXT, 18),
        if e.is_aggregate { MUTED } else { ACCENT },
    );

    // 右侧：大小 + 占比
    p.text(
        pos2(right_edge, rect.top() + 16.0),
        Align2::RIGHT_CENTER,
        util::format_size(e.size),
        FontId::proportional(12.6),
        if hovered { ACCENT_LIGHT } else { TEXT },
    );
    p.text(
        pos2(right_edge, rect.top() + 33.0),
        Align2::RIGHT_CENTER,
        format!("{:.1}%", share * 100.0),
        FontId::monospace(10.8),
        MUTED,
    );

    if clickable {
        draw_icon(
            p,
            pos2(rect.right() - 14.0, rect.center().y),
            12.0,
            Icon::ChevronRight,
            if hovered { ACCENT } else { FAINT },
            1.4,
        );
    }

    if !last {
        p.hline(
            text_left..=rect.right() - 8.0,
            rect.bottom() - 0.5,
            Stroke::new(1.0, alpha(TEXT, 12)),
        );
    }

    let tip = format!(
        "{}\n{}\n{} · {:.1}% · {} 个文件{}",
        e.name,
        e.path.display(),
        util::format_size(e.size),
        share * 100.0,
        e.file_count,
        if clickable {
            "\n点击进入下一级"
        } else if e.is_aggregate {
            "\n其余较小条目已合并显示"
        } else {
            ""
        }
    );
    let resp = resp.on_hover_text(tip);
    let resp = if clickable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    resp.clicked() && clickable
}

/// 绘制目录占用矩形树图，返回被点击的条目下标。
fn space_treemap_ui(ui: &mut egui::Ui, scan: &space::DirScan) -> Option<usize> {
    let width = ui.available_width().max(160.0);
    let height = (width * 0.42).clamp(220.0, 360.0);
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let entries: Vec<(usize, f64)> = scan
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| (i, e.size.max(1) as f64))
        .collect();
    let tiles = treemap_layout(area, &entries);
    let painter = ui.painter().clone();
    let total_weight: f64 = entries.iter().map(|e| e.1).sum::<f64>().max(f64::EPSILON);
    let tile_base = Color32::from_rgb(30, 33, 42);
    let mut clicked = None;

    for (idx, rect) in tiles {
        let Some(e) = scan.entries.get(idx) else {
            continue;
        };
        let gap = if rect.width() > 14.0 && rect.height() > 14.0 {
            2.0
        } else if rect.width() > 6.0 && rect.height() > 6.0 {
            1.0
        } else {
            0.0
        };
        let r = rect.shrink(gap * 0.5);
        if r.width() < 1.0 || r.height() < 1.0 {
            continue;
        }
        let clickable = e.is_dir && !e.is_aggregate;
        let sense = if clickable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(rect, ui.scope_id().with(("space_tile", idx)), sense);
        let hovered = resp.hovered();
        let color = space_entry_color(idx, e);
        let fill = if e.is_aggregate {
            mix(tile_base, color, if hovered { 0.28 } else { 0.16 })
        } else if hovered {
            mix(tile_base, color, 0.78)
        } else if e.is_dir {
            mix(tile_base, color, 0.58)
        } else {
            mix(tile_base, color, 0.40)
        };
        let stroke = if hovered && clickable {
            Stroke::new(1.2, alpha(color, 240))
        } else if clickable {
            Stroke::new(1.0, alpha(color, 185))
        } else {
            Stroke::new(1.0, BORDER)
        };
        painter.rect_filled(r, 4.0, fill);
        painter.rect_stroke(r, 4.0, stroke, StrokeKind::Inside);
        let text_color = if e.is_aggregate { TEXT_SOFT } else { TEXT };
        let tp = painter.with_clip_rect(r.shrink(2.0));
        if r.width() >= 52.0 && r.height() >= 22.0 {
            let title_size = if r.height() > 70.0 { 12.5 } else { 11.0 };
            let budget = ((r.width() - 16.0) / (title_size * 0.68)).max(2.0) as usize;
            let title = util::truncate(&e.name, budget);
            tp.text(
                pos2(r.left() + 8.0, r.top() + 6.0),
                Align2::LEFT_TOP,
                title,
                FontId::proportional(title_size),
                text_color,
            );
        }
        if r.width() >= 52.0 && r.height() >= 42.0 {
            tp.text(
                pos2(r.left() + 8.0, r.bottom() - 6.0),
                Align2::LEFT_BOTTOM,
                util::format_size(e.size),
                FontId::proportional(10.5),
                text_color,
            );
        }
        if r.width() >= 84.0 && r.height() >= 64.0 {
            let share = e.size as f64 / total_weight * 100.0;
            tp.text(
                pos2(r.left() + 8.0, r.top() + 22.0),
                Align2::LEFT_TOP,
                format!("{share:.1}%"),
                FontId::proportional(10.2),
                if e.is_aggregate {
                    MUTED
                } else {
                    mix(Color32::WHITE, color, 0.45)
                },
            );
        }
        let tip = format!(
            "{}\n{}\n{}\n{} · {} 个文件{}",
            e.name,
            if clickable {
                "目录"
            } else if e.is_aggregate {
                "聚合的小项"
            } else {
                "文件"
            },
            e.path.display(),
            util::format_size(e.size),
            e.file_count,
            if clickable {
                "\n点击进入下一级"
            } else {
                ""
            }
        );
        let resp = resp.on_hover_text(tip);
        let resp = if clickable {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        };
        if resp.clicked() {
            clicked = Some(idx);
        }
    }
    clicked
}
