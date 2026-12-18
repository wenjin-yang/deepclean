//! 启动时的提权提示窗口：自绘深色 Fluent 对话框（替代原生 MessageBox）。

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::ui::{self, ButtonKind, Icon, LogoTextures};
use crate::winutil;

#[derive(Clone, Copy, PartialEq)]
pub enum Choice {
    /// 以管理员身份重新启动
    Elevate,
    /// 以普通权限继续运行
    Continue,
    /// 取消（直接退出程序）
    Cancel,
}

struct Prompt {
    logo: LogoTextures,
    result: Arc<AtomicU8>,
    done: bool,
    backdrop: bool,
}

impl Prompt {
    fn new(cc: &eframe::CreationContext<'_>, result: Arc<AtomicU8>) -> Self {
        ui::setup_fonts(&cc.egui_ctx);
        ui::setup_style(&cc.egui_ctx);
        Self {
            logo: ui::load_logo_textures(&cc.egui_ctx),
            result,
            done: false,
            backdrop: false,
        }
    }

    fn finish(&mut self, ctx: &egui::Context, choice: Choice) {
        if self.done {
            return;
        }
        self.done = true;
        let code = match choice {
            Choice::Elevate => 0,
            Choice::Continue => 1,
            Choice::Cancel => 2,
        };
        self.result.store(code, Ordering::Relaxed);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for Prompt {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if !self.backdrop {
            self.backdrop = true;
            if let Some(hwnd) = winutil::window_hwnd(frame) {
                winutil::apply_backdrop(hwnd);
            }
        }
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.finish(&ctx, Choice::Cancel);
        }

        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, ui::BG_MAIN);

        // ---------------- 标题栏 ----------------
        let header_h = 46.0;
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), header_h));
        p.rect_filled(header, 0.0, ui::BG_TOP);
        p.hline(header.x_range(), header.bottom(), Stroke::new(1.0, ui::BORDER));
        let drag = ui.interact(
            header,
            ui.scope_id().with("header_drag"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let logo_rect = Rect::from_min_size(
            pos2(header.left() + 16.0, header.center().y - 13.0),
            vec2(26.0, 26.0),
        );
        p.image(
            self.logo.small.id(),
            logo_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        p.text(
            pos2(logo_rect.right() + 10.0, header.center().y),
            Align2::LEFT_CENTER,
            format!(
                "DeepClean - 深度卸载与残留清理 · v{}",
                env!("CARGO_PKG_VERSION")
            ),
            FontId::proportional(12.0),
            ui::MUTED,
        );
        let close_rect = Rect::from_min_size(
            pos2(header.right() - 40.0, header.center().y - 14.0),
            vec2(28.0, 28.0),
        );
        let close = ui.interact(
            close_rect,
            ui.scope_id().with("header_close"),
            Sense::click(),
        );
        if close.hovered() {
            p.rect_filled(close_rect, 4.0, ui::alpha(Color32::WHITE, 14));
        }
        ui::draw_icon(
            &p,
            close_rect.center(),
            13.0,
            Icon::Close,
            if close.hovered() { ui::TEXT } else { ui::MUTED },
            1.5,
        );
        if close.clicked() {
            self.finish(&ctx, Choice::Cancel);
        }

        // ---------------- 正文 ----------------
        let pad = 24.0;
        let top = header.bottom() + 22.0;
        let tile = Rect::from_min_size(pos2(rect.left() + pad, top), vec2(46.0, 46.0));
        p.rect_filled(tile, 8.0, ui::alpha(ui::ACCENT, 24));
        p.rect_stroke(
            tile,
            8.0,
            Stroke::new(1.0, ui::alpha(ui::ACCENT, 96)),
            StrokeKind::Inside,
        );
        ui::draw_icon(&p, tile.center(), 23.0, Icon::Shield, ui::ACCENT, 2.0);

        let text_left = tile.right() + 16.0;
        let text_w = (rect.right() - pad - text_left).max(120.0);
        let title_g = p.layout_no_wrap("需要管理员权限".to_owned(), ui::bold_font(17.0), ui::TEXT);
        let title_h = title_g.size().y;
        p.galley(pos2(text_left, top + 1.0), title_g, ui::TEXT);

        let body_g = ui::layout_wrapped(
            &p,
            "彻底清理 Program Files、HKLM 注册表、服务、计划任务等系统级残留需要管理员权限。",
            FontId::proportional(12.8),
            ui::MUTED,
            text_w,
        );
        let body_y = top + title_h + 9.0;
        let body_h = body_g.size().y;
        p.galley(pos2(text_left, body_y), body_g, ui::MUTED);

        let note_g = ui::layout_wrapped(
            &p,
            "以普通权限继续也能正常使用，但部分系统级残留可能清理失败。",
            FontId::proportional(12.0),
            ui::FAINT,
            text_w,
        );
        p.galley(
            pos2(text_left, body_y + body_h + 7.0),
            note_g,
            ui::FAINT,
        );

        // ---------------- 底部按钮 ----------------
        let footer_h = 64.0;
        let footer_top = rect.bottom() - footer_h;
        p.hline(rect.x_range(), footer_top, Stroke::new(1.0, ui::BORDER));
        p.text(
            pos2(rect.left() + pad, footer_top + footer_h * 0.5),
            Align2::LEFT_CENTER,
            "Esc 退出",
            FontId::proportional(11.5),
            ui::FAINT,
        );
        let button_row = Rect::from_min_size(
            pos2(rect.left() + pad, footer_top + 15.0),
            vec2(rect.width() - pad * 2.0, 34.0),
        );
        let mut outcome: Option<Choice> = None;
        {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(button_row)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if ui::action_button(
                &mut child,
                Some(Icon::ShieldCheck),
                "以管理员身份启动",
                ButtonKind::Primary,
                true,
            )
            .clicked()
            {
                outcome = Some(Choice::Elevate);
            }
            child.add_space(8.0);
            if ui::action_button(
                &mut child,
                None,
                "普通权限继续",
                ButtonKind::Neutral,
                true,
            )
            .clicked()
            {
                outcome = Some(Choice::Continue);
            }
        }
        if let Some(choice) = outcome {
            self.finish(&ctx, choice);
        }
    }
}

/// 显示提权提示窗口，返回用户选择（直接关窗视为退出）。
pub fn run_prompt() -> Choice {
    let result = Arc::new(AtomicU8::new(2));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DeepClean - 需要管理员权限")
            .with_app_id("deepclean-elevate")
            .with_inner_size([500.0, 262.0])
            .with_resizable(false)
            .with_transparent(true)
            .with_decorations(false)
            .with_icon(Arc::new(ui::app_icon())),
        ..Default::default()
    };
    let shared = result.clone();
    let _ = eframe::run_native(
        "DeepClean",
        options,
        Box::new(move |cc| Ok(Box::new(Prompt::new(cc, shared)))),
    );
    match result.load(Ordering::Relaxed) {
        0 => Choice::Elevate,
        1 => Choice::Continue,
        _ => Choice::Cancel,
    }
}
