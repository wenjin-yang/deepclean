//! 界面小组件与自绘行：软件列表行、步骤卡片、代码块、残留行等。

use super::*;

// ---------------------------------------------------------------------------
// 界面小组件与自绘行
// ---------------------------------------------------------------------------

/// 软件列表中的单行：图标 + 名称/发布者·版本 + 右侧大小。
pub(super) fn app_row(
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
pub(super) fn step_card(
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
    let pad = 10.0;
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
pub(super) fn section_header(ui: &mut egui::Ui, icon: Icon, color: Color32, title: &str, hint: Option<&str>) {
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
pub(super) fn code_block(ui: &mut egui::Ui, width: Option<f32>, text: &str, color: Color32, size: f32) {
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
pub(super) fn info_code_row(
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
pub(super) fn leftover_row(ui: &mut egui::Ui, it: &mut Leftover) {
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
                            let c_color = confidence_color(it.confidence);
                            let c_band = crate::model::confidence_band(it.confidence);
                            badge(ui, &format!("匹配可信度 {c_band}"), c_color)
                                .on_hover_text(if it.bases.is_empty() {
                                    format!(
                                        "匹配可信度 {c_band}（{}%），由风险等级与命中依据综合评定",
                                        it.confidence
                                    )
                                } else {
                                    format!(
                                        "匹配可信度 {c_band}（{}%），命中依据：{}",
                                        it.confidence,
                                        it.basis_text()
                                    )
                                });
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
                        if !it.bases.is_empty() {
                            ui.add(
                                egui::Label::new(label_text(
                                    format!("命中依据：{}", it.basis_text()),
                                    10.8,
                                    mix(MUTED, ACCENT, 0.25),
                                ))
                                .wrap()
                                .selectable(false),
                            );
                        }
                        if it.confidence < 55 {
                            ui.add(
                                egui::Label::new(label_text(
                                    "证据较弱：很可能不属于该软件（不代表删除有危险），建议先核对路径后再决定",
                                    10.8,
                                    ORANGE,
                                ))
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

fn confidence_color(c: u8) -> Color32 {
    if c >= 80 {
        ACCENT
    } else if c >= 55 {
        ORANGE
    } else {
        MUTED
    }
}

/// C 盘清理列表中的单条垃圾项。
pub(super) fn junk_row(ui: &mut egui::Ui, it: &mut crate::diskclean::JunkItem) {
    let full_w = ui.available_width();
    let risk = risk_color(it.risk);
    let checked = it.checked;
    let size_w = 78.0;
    let row = egui::Frame::NONE
        .fill(if checked { CARD_SELECTED } else { CARD_ALT })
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
                            ui.label(bold(it.source.clone(), 13.0, if checked { TEXT } else { MUTED }));
                            if it.risk != Risk::Low {
                                badge(ui, it.risk.label(), risk).on_hover_text(
                                    "中风险：清理后可能无法回退（如 Windows.old），请确认后再勾选。",
                                );
                            }
                            if it.requires_admin {
                                badge_icon(ui, "需管理员", ORANGE, Icon::Shield)
                                    .on_hover_text("需要以管理员身份运行 DeepClean 才能清理该项");
                            }
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(&it.display)
                                    .font(FontId::monospace(11.8))
                                    .color(if checked { TEXT_SOFT } else { MUTED }),
                            )
                            .wrap()
                            .selectable(false),
                        );
                        if !it.note.is_empty() {
                            ui.add(
                                egui::Label::new(label_text(&it.note, 11.2, MUTED))
                                    .wrap()
                                    .selectable(false),
                            );
                        }
                        ui.add(
                            egui::Label::new(label_text(
                                format!("{} 个文件", it.file_count),
                                10.8,
                                FAINT,
                            ))
                            .selectable(false),
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(size_w, 20.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if it.size > 0 {
                            ui.label(label_text(util::format_size(it.size), 12.0, MUTED));
                        }
                    },
                );
            });
        });
    let row_rect = row.response.rect;
    let hover_t = ui.ctx().animate_bool_with_time(
        row.response.id.with("junk_hover"),
        row.response.hovered(),
        0.12,
    );
    let p = ui.painter();
    if hover_t > 0.01 {
        p.rect_stroke(
            row_rect,
            10.0,
            Stroke::new(1.0, alpha(BORDER_STRONG, (150.0 * hover_t) as u8)),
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
pub(super) fn format_install_date(raw: &str) -> String {
    let t = raw.trim();
    if t.len() == 8 && t.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}", &t[0..4], &t[4..6], &t[6..8])
    } else {
        t.to_string()
    }
}

