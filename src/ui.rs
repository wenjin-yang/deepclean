//! 界面主题、矢量图标与通用控件。
//!
//! 整个界面不依赖外部图片资源：应用图标以原始 RGBA 嵌入，其余小图标均由
//! `egui::Painter` 以 24×24 网格矢量绘制，保证在高 DPI 下依旧清晰锐利。

use std::sync::Arc;

use eframe::egui;
use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CursorIcon, FontFamily, FontId, Frame, Layout, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, pos2, vec2,
};

use crate::model::{LeftoverKind, Risk};

// ---------------------------------------------------------------------------
// 配色
// ---------------------------------------------------------------------------

// Windows 11 Fluent / WinUI 深色调色板（Mica 毛玻璃）：底层由系统 Mica/Acrylic 材质提供，
// 界面全部用半透明表面色叠加，让桌面壁纸的色调柔和地透出来。
// 平面卡片、1px 细描边、4~8px 小圆角。
pub const BG_MAIN: Color32 = Color32::from_rgba_unmultiplied_const(18, 18, 24, 164);
/// 主区域背景（平面）。
pub const BG_MAIN_TOP: Color32 = BG_MAIN;
pub const BG_MAIN_BOTTOM: Color32 = BG_MAIN;
pub const BG_SIDEBAR: Color32 = Color32::from_rgba_unmultiplied_const(16, 16, 22, 132);
/// 侧栏背景（平面）。
pub const BG_SIDEBAR_TOP: Color32 = BG_SIDEBAR;
pub const BG_SIDEBAR_BOTTOM: Color32 = BG_SIDEBAR;
pub const BG_TOP: Color32 = Color32::from_rgba_unmultiplied_const(22, 22, 28, 140);
/// 顶栏背景（平面）。
pub const BG_TOP_HI: Color32 = BG_TOP;
pub const BG_STATUS: Color32 = BG_TOP;
pub const BG_STATUS_HI: Color32 = BG_STATUS;
/// 卡片：白色细蒙版，叠在毛玻璃底色上。
pub const CARD: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 20);
pub const CARD_ALT: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 11);
pub const CARD_HOVER: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 34);
pub const CARD_SELECTED: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 46);
pub const INPUT_BG: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 24);
pub const BORDER: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 30);
pub const BORDER_STRONG: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 54);
/// 弹窗 / 对话框底：接近不透明的磨砂面。
pub const SURFACE: Color32 = Color32::from_rgba_unmultiplied_const(34, 34, 42, 250);
pub const TEXT: Color32 = Color32::from_rgb(255, 255, 255);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(236, 236, 240);
pub const MUTED: Color32 = Color32::from_rgb(186, 186, 192);
pub const FAINT: Color32 = Color32::from_rgb(146, 146, 152);

/// Windows 系统强调色（深色主题的亮蓝）。
pub const ACCENT: Color32 = Color32::from_rgb(96, 205, 255);
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(140, 220, 255);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0, 120, 212);
/// 强调色填充上的前景色（Win11 强调按钮用深色文字）。
pub const ON_ACCENT: Color32 = Color32::from_rgb(0, 20, 30);
/// 语义色：仅用于状态本身，采用 Win11 系统色。
pub const CYAN: Color32 = ACCENT;
pub const VIOLET: Color32 = Color32::from_rgb(170, 170, 180);
pub const GREEN: Color32 = Color32::from_rgb(108, 203, 95);
pub const ORANGE: Color32 = Color32::from_rgb(242, 180, 74);
pub const RED: Color32 = Color32::from_rgb(240, 110, 120);

/// 卡片无投影（Win11 平面分层）。
pub const SHADOW_CARD: Shadow = Shadow {
    offset: [0, 0],
    blur: 0,
    spread: 0,
    color: Color32::from_black_alpha(0),
};

/// 悬浮元素（对话框、窗口）的投影。
pub const SHADOW_FLOAT: Shadow = Shadow {
    offset: [0, 8],
    blur: 24,
    spread: 0,
    color: Color32::from_black_alpha(96),
};

/// 带透明度的颜色（先还原为非预乘，避免半透明色叠加后变暗）。
pub fn alpha(c: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// 线性混色（非预乘空间，保留各自透明度）。
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(f(ar, br), f(ag, bg), f(ab, bb), f(aa, ba))
}

pub fn risk_color(r: Risk) -> Color32 {
    match r {
        Risk::Low => GREEN,
        Risk::Medium => ORANGE,
        Risk::High => RED,
    }
}

pub fn kind_color(_k: LeftoverKind) -> Color32 {
    // 残留类别不再用彩虹色区分，统一为中性灰。
    ACCENT
}

pub fn kind_icon(k: LeftoverKind) -> Icon {
    match k {
        LeftoverKind::Directory => Icon::Folder,
        LeftoverKind::File => Icon::FileText,
        LeftoverKind::Shortcut => Icon::ExternalLink,
        LeftoverKind::RegistryKey => Icon::Database,
        LeftoverKind::RegistryValue => Icon::Sliders,
        LeftoverKind::Service => Icon::Gear,
        LeftoverKind::Task => Icon::Clock,
    }
}

// ---------------------------------------------------------------------------
// 字体
// ---------------------------------------------------------------------------

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

/// 加粗文本（使用系统微软雅黑 Bold 字面，而不是仅提亮颜色）。
pub fn bold(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(bold_font(size)).color(color)
}

pub fn label_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).size(size).color(color)
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"));
    let fonts_dir = windir.join("Fonts");

    // Windows 原生西文字体：Segoe UI（拉丁字符优先），中文回退到微软雅黑。
    let segoe = ["segoeui.ttf", "SegUIVar.ttf"]
        .iter()
        .map(|n| fonts_dir.join(n))
        .find(|p| p.is_file());
    if let Some(path) = &segoe
        && let Ok(bytes) = std::fs::read(path) {
            let data = egui::FontData::from_owned(bytes);
            fonts.font_data.insert("segoe".to_owned(), Arc::new(data));
        }
    let regular = ["msyh.ttc", "Deng.ttf", "simhei.ttf", "simsun.ttc"]
        .iter()
        .map(|n| fonts_dir.join(n))
        .find(|p| p.is_file());
    if let Some(path) = &regular
        && let Ok(bytes) = std::fs::read(path) {
            let data = egui::FontData::from_owned(bytes);
            fonts.font_data.insert("cjk".to_owned(), Arc::new(data));
            crate::log::write(&format!("已加载界面字体: {}", path.display()));
        }
    {
        let prop = fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default();
        if fonts.font_data.contains_key("segoe") {
            prop.insert(0, "segoe".to_owned());
        }
        if fonts.font_data.contains_key("cjk") {
            prop.push("cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
        }
    }

    // 粗体字重：Segoe UI Bold（西文）+ 微软雅黑 Bold（中文）。
    let mut bold_family_fonts: Vec<String> = Vec::new();
    if let Ok(bytes) = std::fs::read(fonts_dir.join("segoeuib.ttf")) {
        let data = egui::FontData::from_owned(bytes);
        fonts.font_data.insert("segoe_bold".to_owned(), Arc::new(data));
        bold_family_fonts.push("segoe_bold".to_owned());
    }
    if let Ok(bytes) = std::fs::read(fonts_dir.join("msyhbd.ttc")) {
        let data = egui::FontData::from_owned(bytes);
        fonts.font_data.insert("cjk_bold".to_owned(), Arc::new(data));
        bold_family_fonts.push("cjk_bold".to_owned());
    }
    if fonts.font_data.contains_key("cjk") {
        bold_family_fonts.push("cjk".to_owned());
    }
    if !bold_family_fonts.is_empty() {
        fonts
            .families
            .insert(FontFamily::Name("bold".into()), bold_family_fonts);
    }

    ctx.set_fonts(fonts);
}

pub fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_MAIN;
    v.window_fill = SURFACE;
    v.extreme_bg_color = INPUT_BG;
    v.text_edit_bg_color = Some(INPUT_BG);
    v.faint_bg_color = CARD_ALT;
    v.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    v.window_corner_radius = 8.0.into();
    v.menu_corner_radius = 6.0.into();
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(96),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(80),
    };
    v.window_highlight_topmost = false;
    v.hyperlink_color = ACCENT_LIGHT;
    v.warn_fg_color = ORANGE;
    v.error_fg_color = RED;
    v.selection.bg_fill = alpha(ACCENT, 90);
    v.selection.stroke = Stroke::new(1.0, ACCENT_LIGHT);
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.weak_bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 20);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 20);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 34);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 34);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.active.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
    v.widgets.active.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.open.bg_fill = CARD_HOVER;
    v.widgets.open.weak_bg_fill = CARD_HOVER;
    v.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.corner_radius = 4.0.into();
    v.widgets.hovered.corner_radius = 4.0.into();
    v.widgets.active.corner_radius = 4.0.into();
    v.widgets.open.corner_radius = 4.0.into();
    v.interact_cursor = Some(CursorIcon::PointingHand);
    ctx.set_visuals_of(egui::Theme::Dark, v);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.window_margin = Margin::same(14);
        style.spacing.indent = 16.0;
        // 浮动滚动条：平时隐藏，悬停时以柔和的浅色细条出现，避免深色描边药丸。
        let mut scroll = egui::style::ScrollStyle::floating();
        scroll.bar_width = 8.0;
        scroll.floating_width = 4.0;
        // 预留滚动条槽：内容不贴近滚动条，滚动条也不贴卡片边缘。
        scroll.floating_allocated_width = 16.0;
        scroll.bar_inner_margin = 2.0;
        scroll.dormant_handle_opacity = 0.0;
        scroll.active_handle_opacity = 0.28;
        scroll.interact_handle_opacity = 0.68;
        scroll.dormant_background_opacity = 0.0;
        scroll.active_background_opacity = 0.0;
        scroll.interact_background_opacity = 0.18;
        style.spacing.scroll = scroll;
        style
            .text_styles
            .insert(egui::TextStyle::Heading, bold_font(20.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(11.5));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(12.5));
    });
}

// ---------------------------------------------------------------------------
// 应用图标
// ---------------------------------------------------------------------------

const LOGO_64: &[u8] = include_bytes!("../assets/icons/deepclean_64.rgba");
const LOGO_128: &[u8] = include_bytes!("../assets/icons/deepclean_128.rgba");
const LOGO_256: &[u8] = include_bytes!("../assets/icons/deepclean_256.rgba");

pub struct LogoTextures {
    pub small: TextureHandle,
    pub large: TextureHandle,
}

pub fn load_logo_textures(ctx: &egui::Context) -> LogoTextures {
    let small = ctx.load_texture(
        "deepclean_logo_64",
        egui::ColorImage::from_rgba_unmultiplied([64, 64], LOGO_64),
        egui::TextureOptions::LINEAR,
    );
    let large = ctx.load_texture(
        "deepclean_logo_128",
        egui::ColorImage::from_rgba_unmultiplied([128, 128], LOGO_128),
        egui::TextureOptions::LINEAR,
    );
    LogoTextures { small, large }
}

/// 窗口 / 任务栏图标（素色单色「D」图标）。
pub fn app_icon() -> egui::IconData {
    egui::IconData {
        rgba: LOGO_256.to_vec(),
        width: 256,
        height: 256,
    }
}

pub fn show_logo(ui: &mut Ui, tex: &TextureHandle, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().image(
        tex.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    resp
}

// ---------------------------------------------------------------------------
// 矢量图标
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search,
    Close,
    Refresh,
    Restore,
    Shield,
    ShieldCheck,
    Trash,
    Bolt,
    Radar,
    Archive,
    Folder,
    FileText,
    Info,
    Alert,
    Check,
    CheckCircle,
    ChevronDown,
    ChevronRight,
    Sparkles,
    Box,
    Calendar,
    Building,
    Tag,
    Terminal,
    Database,
    Sliders,
    ExternalLink,
    Gear,
    Clock,
    Lock,
    Apps,
    ArrowUpRight,
    Download,
}

/// 在 `center` 处以 24×24 网格绘制矢量图标，`sw` 为最终线宽（像素）。
pub fn draw_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32, sw: f32) {
    let s = size / 24.0;
    let p = |x: f32, y: f32| pos2(center.x + (x - 11.5) * s, center.y + (y - 11.5) * s);
    let stroke = Stroke::new(sw, color);
    let line_vec = |pts: Vec<(f32, f32)>| {
        painter.add(egui::Shape::line(
            pts.into_iter().map(|(x, y)| p(x, y)).collect(),
            stroke,
        ));
    };
    let line = |pts: &[(f32, f32)]| line_vec(pts.to_vec());
    let closed = |pts: &[(f32, f32)]| {
        let mut v = pts.to_vec();
        v.push(pts[0]);
        line_vec(v);
    };
    let circle = |cx: f32, cy: f32, r: f32, filled: bool| {
        if filled {
            painter.circle_filled(p(cx, cy), r * s, color);
        } else {
            painter.circle_stroke(p(cx, cy), r * s, stroke);
        }
    };
    let fill_poly = |pts: &[(f32, f32)]| {
        painter.add(egui::Shape::convex_polygon(
            pts.iter().map(|&(x, y)| p(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    let fill_rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        painter.rect_filled(Rect::from_min_max(p(x0, y0), p(x1, y1)), 0.0, color);
    };
    let stroke_rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            (r * s).max(1.0).round() as u8,
            stroke,
            StrokeKind::Middle,
        );
    };
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32, n: usize| -> Vec<(f32, f32)> {
        (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    };
    let star = |cx: f32, cy: f32, r: f32, inner: f32| {
        let mut pts = Vec::with_capacity(8);
        for i in 0..8 {
            let a = (-90.0 + i as f32 * 45.0).to_radians();
            let rr = if i % 2 == 0 { r } else { r * inner };
            pts.push((cx + rr * a.cos(), cy + rr * a.sin()));
        }
        fill_poly(&pts);
    };

    if icon == Icon::Sparkles {
        star(10.0, 13.0, 6.6, 0.30);
        star(18.6, 5.6, 3.1, 0.34);
        return;
    }

    match icon {
        Icon::Sparkles => {}
        Icon::Search => {
            circle(10.6, 10.6, 6.3, false);
            line(&[(15.4, 15.4), (20.0, 20.0)]);
        }
        Icon::Close => {
            line(&[(6.2, 6.2), (17.8, 17.8)]);
            line(&[(17.8, 6.2), (6.2, 17.8)]);
        }
        Icon::Refresh => {
            line_vec(arc(12.0, 12.0, 7.4, 300.0, 590.0, 28));
            let a = 590f32.to_radians();
            let e = (12.0 + 7.4 * a.cos(), 12.0 + 7.4 * a.sin());
            // 顺时针切线方向
            let tx = -a.sin();
            let ty = a.cos();
            let rx = a.cos();
            let ry = a.sin();
            let wing = |sign: f32| (e.0 - tx * 4.3 + rx * 3.3 * sign, e.1 - ty * 4.3 + ry * 3.3 * sign);
            line(&[wing(1.0), e, wing(-1.0)]);
        }
        Icon::Restore => {
            line_vec(arc(12.0, 12.0, 7.4, 240.0, -50.0, 28));
            let a = (-50f32).to_radians();
            let e = (12.0 + 7.4 * a.cos(), 12.0 + 7.4 * a.sin());
            // 逆时针切线方向
            let tx = a.sin();
            let ty = -a.cos();
            let rx = a.cos();
            let ry = a.sin();
            let wing = |sign: f32| (e.0 - tx * 4.3 + rx * 3.3 * sign, e.1 - ty * 4.3 + ry * 3.3 * sign);
            line(&[wing(1.0), e, wing(-1.0)]);
        }
        Icon::Shield | Icon::ShieldCheck => {
            closed(&[
                (12.0, 2.8),
                (19.2, 5.7),
                (19.2, 11.2),
                (18.5, 14.6),
                (16.9, 17.3),
                (14.5, 19.4),
                (12.0, 21.0),
                (9.5, 19.4),
                (7.1, 17.3),
                (5.5, 14.6),
                (4.8, 11.2),
                (4.8, 5.7),
            ]);
            if icon == Icon::ShieldCheck {
                line(&[(8.2, 12.0), (11.0, 14.8), (15.9, 9.4)]);
            }
        }
        Icon::Trash => {
            line(&[(3.8, 7.0), (20.2, 7.0)]);
            line(&[(9.0, 7.0), (9.0, 4.4), (15.0, 4.4), (15.0, 7.0)]);
            line(&[(6.2, 7.0), (7.1, 20.3), (16.9, 20.3), (17.8, 7.0)]);
            line(&[(10.2, 10.8), (10.2, 16.6)]);
            line(&[(13.8, 10.8), (13.8, 16.6)]);
        }
        Icon::Bolt => {
            fill_poly(&[
                (13.6, 2.4),
                (4.8, 13.6),
                (11.1, 13.6),
                (10.2, 21.6),
                (19.4, 10.4),
                (13.0, 10.4),
            ]);
        }
        Icon::Radar => {
            circle(12.0, 12.0, 8.2, false);
            line_vec(arc(12.0, 12.0, 4.5, 110.0, 330.0, 20));
            line(&[(12.0, 12.0), (17.8, 6.2)]);
            circle(12.0, 12.0, 1.45, true);
        }
        Icon::Archive => {
            stroke_rect(3.4, 3.6, 20.6, 8.2, 1.8);
            stroke_rect(4.6, 8.2, 19.4, 20.4, 2.4);
            line(&[(9.8, 12.4), (14.2, 12.4)]);
        }
        Icon::Folder => {
            closed(&[
                (3.4, 6.8),
                (9.4, 6.8),
                (11.5, 9.2),
                (20.6, 9.2),
                (20.6, 19.4),
                (3.4, 19.4),
            ]);
        }
        Icon::FileText => {
            closed(&[(6.4, 3.2), (14.0, 3.2), (19.0, 8.2), (19.0, 20.8), (6.4, 20.8)]);
            line(&[(14.0, 3.2), (14.0, 8.2), (19.0, 8.2)]);
            line(&[(9.4, 12.5), (16.0, 12.5)]);
            line(&[(9.4, 16.0), (16.0, 16.0)]);
        }
        Icon::Info => {
            circle(12.0, 12.0, 8.5, false);
            circle(12.0, 8.1, 1.05, true);
            line(&[(12.0, 11.3), (12.0, 16.6)]);
        }
        Icon::Alert => {
            closed(&[(12.0, 3.4), (21.4, 19.4), (2.6, 19.4)]);
            line(&[(12.0, 9.2), (12.0, 14.4)]);
            circle(12.0, 17.1, 1.0, true);
        }
        Icon::Check => {
            line(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.2)]);
        }
        Icon::CheckCircle => {
            circle(12.0, 12.0, 8.5, false);
            line(&[(8.0, 12.2), (11.0, 15.2), (16.3, 9.4)]);
        }
        Icon::ChevronDown => {
            line(&[(6.0, 9.2), (12.0, 15.2), (18.0, 9.2)]);
        }
        Icon::ChevronRight => {
            line(&[(9.2, 6.0), (15.2, 12.0), (9.2, 18.0)]);
        }
        Icon::Box => {
            closed(&[
                (12.0, 2.8),
                (20.5, 7.3),
                (20.5, 16.7),
                (12.0, 21.2),
                (3.5, 16.7),
                (3.5, 7.3),
            ]);
            line(&[(3.5, 7.3), (12.0, 11.8), (20.5, 7.3)]);
            line(&[(12.0, 11.8), (12.0, 21.2)]);
        }
        Icon::Calendar => {
            stroke_rect(4.0, 5.4, 20.0, 20.2, 2.2);
            line(&[(8.0, 3.2), (8.0, 7.2)]);
            line(&[(16.0, 3.2), (16.0, 7.2)]);
            line(&[(4.0, 10.2), (20.0, 10.2)]);
        }
        Icon::Building => {
            line(&[(5.2, 21.0), (5.2, 5.2), (14.0, 5.2), (14.0, 21.0)]);
            line(&[(14.0, 9.8), (19.6, 9.8), (19.6, 21.0)]);
            line(&[(3.0, 21.0), (21.0, 21.0)]);
            fill_rect(7.6, 8.2, 9.2, 9.9);
            fill_rect(10.8, 8.2, 12.4, 9.9);
            fill_rect(7.6, 12.2, 9.2, 13.9);
            fill_rect(10.8, 12.2, 12.4, 13.9);
            fill_rect(7.6, 16.2, 9.2, 17.9);
            fill_rect(16.0, 12.8, 17.6, 14.5);
            fill_rect(16.0, 16.6, 17.6, 18.3);
        }
        Icon::Tag => {
            closed(&[
                (3.4, 11.4),
                (11.4, 3.4),
                (20.6, 3.4),
                (20.6, 12.6),
                (12.6, 20.6),
            ]);
            circle(16.5, 7.5, 1.2, true);
        }
        Icon::Terminal => {
            stroke_rect(3.4, 4.4, 20.6, 19.6, 2.4);
            line(&[(7.2, 9.2), (10.4, 12.0), (7.2, 14.8)]);
            line(&[(12.6, 15.0), (16.6, 15.0)]);
        }
        Icon::Database => {
            let top = arc(12.0, 6.0, 7.2, 0.0, 360.0, 32);
            line_vec(top);
            let top_front = arc(12.0, 6.0, 7.2, 0.0, 180.0, 20);
            line_vec(top_front);
            line(&[(4.8, 6.0), (4.8, 18.0)]);
            line(&[(19.2, 6.0), (19.2, 18.0)]);
            let mid = arc(12.0, 12.0, 3.6, 0.0, 180.0, 16);
            let mut mv = vec![(4.8, 12.0)];
            mv.extend(mid);
            mv.push((19.2, 12.0));
            line_vec(mv);
            let mut bot = vec![(4.8, 18.0)];
            bot.extend(arc(12.0, 18.0, 3.6, 0.0, 180.0, 16));
            bot.push((19.2, 18.0));
            line_vec(bot);
        }
        Icon::Sliders => {
            line(&[(4.0, 7.4), (6.7, 7.4)]);
            line(&[(11.3, 7.4), (20.0, 7.4)]);
            circle(9.0, 7.4, 2.3, false);
            line(&[(4.0, 12.0), (12.7, 12.0)]);
            line(&[(17.3, 12.0), (20.0, 12.0)]);
            circle(15.0, 12.0, 2.3, false);
            line(&[(4.0, 16.6), (7.7, 16.6)]);
            line(&[(12.3, 16.6), (20.0, 16.6)]);
            circle(10.0, 16.6, 2.3, false);
        }
        Icon::ExternalLink => {
            line(&[(9.0, 5.0), (4.8, 5.0), (4.8, 19.2), (19.0, 19.2), (19.0, 15.0)]);
            line(&[(11.2, 12.8), (19.8, 4.2)]);
            line(&[(14.4, 4.2), (19.8, 4.2), (19.8, 9.6)]);
        }
        Icon::Gear => {
            circle(12.0, 12.0, 6.2, false);
            circle(12.0, 12.0, 2.3, true);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (ca, sa) = (a.cos(), a.sin());
                line(&[
                    (12.0 + 6.1 * ca, 12.0 + 6.1 * sa),
                    (12.0 + 8.7 * ca, 12.0 + 8.7 * sa),
                ]);
            }
        }
        Icon::Clock => {
            circle(12.0, 12.0, 8.5, false);
            line(&[(12.0, 7.2), (12.0, 12.0), (15.6, 14.0)]);
        }
        Icon::Lock => {
            stroke_rect(5.0, 10.4, 19.0, 20.6, 2.4);
            line_vec(arc(12.0, 10.4, 4.2, 180.0, 360.0, 16));
            line(&[(7.8, 10.4), (7.8, 9.0)]);
            line(&[(16.2, 10.4), (16.2, 9.0)]);
            circle(12.0, 15.0, 1.25, true);
            line(&[(12.0, 15.4), (12.0, 17.5)]);
        }
        Icon::Apps => {
            stroke_rect(3.6, 3.6, 10.6, 10.6, 2.2);
            stroke_rect(13.4, 3.6, 20.6, 10.6, 2.2);
            stroke_rect(3.6, 13.4, 10.6, 20.6, 2.2);
            stroke_rect(13.4, 13.4, 20.6, 20.6, 2.2);
        }
        Icon::ArrowUpRight => {
            line(&[(6.8, 17.2), (17.2, 6.8)]);
            line(&[(8.8, 6.8), (17.2, 6.8), (17.2, 15.2)]);
        }
        Icon::Download => {
            line(&[(12.0, 3.8), (12.0, 14.8)]);
            line(&[(7.6, 10.4), (12.0, 14.9), (16.4, 10.4)]);
            line(&[(4.8, 19.4), (19.2, 19.4)]);
        }
    }
}

/// 小图标方块（Win11 扁平：中性底色 + 细描边）。
pub fn paint_icon_tile(ui: &mut Ui, icon: Icon, tile: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(tile, tile), Sense::hover());
    paint_icon_tile_rect(ui.painter(), rect, icon, color);
    resp
}

pub fn paint_icon_tile_rect(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let radius = (rect.width() * 0.16).clamp(3.0, 6.0);
    painter.rect_filled(rect, radius, alpha(Color32::WHITE, 8));
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    let size = rect.width() * 0.52;
    draw_icon(
        painter,
        rect.center(),
        size,
        icon,
        color,
        (size * 0.105).clamp(1.4, 2.1),
    );
}

// ---------------------------------------------------------------------------
// 按钮
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Success,
    Danger,
    TintedDanger,
    Warning,
    Neutral,
    AccentTinted,
    Ghost,
}

struct ButtonPalette {
    fill: Color32,
    hover: Color32,
    pressed: Color32,
    text: Color32,
    border: Color32,
    glow: Option<Color32>,
    highlight: bool,
}

fn button_palette(kind: ButtonKind) -> ButtonPalette {
    match kind {
        // Win11 标准强调按钮：亮蓝填充 + 深色文字。
        ButtonKind::Primary => ButtonPalette {
            fill: ACCENT,
            hover: ACCENT_LIGHT,
            pressed: ACCENT_DARK,
            text: ON_ACCENT,
            border: alpha(Color32::WHITE, 26),
            glow: None,
            highlight: false,
        },
        ButtonKind::Success => ButtonPalette {
            fill: mix(CARD, GREEN, 0.16),
            hover: mix(CARD, GREEN, 0.26),
            pressed: mix(CARD, GREEN, 0.10),
            text: GREEN,
            border: alpha(GREEN, 90),
            glow: None,
            highlight: false,
        },
        ButtonKind::Danger => ButtonPalette {
            fill: Color32::from_rgb(196, 43, 28),
            hover: Color32::from_rgb(220, 58, 42),
            pressed: Color32::from_rgb(170, 36, 24),
            text: Color32::WHITE,
            border: alpha(Color32::WHITE, 24),
            glow: None,
            highlight: false,
        },
        ButtonKind::TintedDanger => ButtonPalette {
            fill: mix(CARD, RED, 0.10),
            hover: mix(CARD, RED, 0.20),
            pressed: mix(CARD, RED, 0.06),
            text: mix(RED, Color32::WHITE, 0.30),
            border: alpha(RED, 84),
            glow: None,
            highlight: false,
        },
        ButtonKind::Warning => ButtonPalette {
            fill: mix(CARD, ORANGE, 0.12),
            hover: mix(CARD, ORANGE, 0.22),
            pressed: mix(CARD, ORANGE, 0.08),
            text: ORANGE,
            border: alpha(ORANGE, 88),
            glow: None,
            highlight: false,
        },
        ButtonKind::Neutral => ButtonPalette {
            fill: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            hover: Color32::from_rgba_unmultiplied(255, 255, 255, 42),
            pressed: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            text: TEXT,
            border: BORDER_STRONG,
            glow: None,
            highlight: false,
        },
        ButtonKind::AccentTinted => ButtonPalette {
            fill: mix(CARD, ACCENT, 0.10),
            hover: mix(CARD, ACCENT, 0.20),
            pressed: mix(CARD, ACCENT, 0.06),
            text: ACCENT_LIGHT,
            border: alpha(ACCENT, 84),
            glow: None,
            highlight: false,
        },
        ButtonKind::Ghost => ButtonPalette {
            fill: Color32::TRANSPARENT,
            hover: alpha(Color32::WHITE, 10),
            pressed: alpha(Color32::WHITE, 16),
            text: TEXT_SOFT,
            border: Color32::TRANSPARENT,
            glow: None,
            highlight: false,
        },
    }
}

pub fn action_button(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_impl(ui, icon, text, kind, enabled, 34.0, 14.0, 14.0)
}

pub fn small_action_button(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    button_impl(ui, icon, text, kind, enabled, 28.0, 12.5, 10.0)
}

fn button_impl(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    kind: ButtonKind,
    enabled: bool,
    height: f32,
    font_size: f32,
    pad_x: f32,
) -> Response {
    let pal = button_palette(kind);
    // 把字号对齐到整数物理像素：egui 按 fon_size * ppp 缩放轮廓，
    // 带小数的物理尺寸会让汉字密集笔画发糊（如「管」的竹字头）。
    let ppp = ui.painter().pixels_per_point();
    let phys = (font_size * ppp).round().max(1.0);
    let font = FontId::proportional(phys / ppp);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let icon_size = if icon.is_some() {
        (font_size + 1.5).min(15.0)
    } else {
        0.0
    };
    let gap = if icon.is_some() { 5.0 } else { 0.0 };
    let width = (pad_x * 2.0 + icon_size + gap + galley.size().x).max(height);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();

    let (bg, fg, border) = if !enabled {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            FAINT,
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        )
    } else if pressed {
        (pal.pressed, pal.text, pal.border)
    } else if hovered {
        (pal.hover, pal.text, pal.border)
    } else {
        (pal.fill, pal.text, pal.border)
    };

    let radius = 4.0;
    // 平滑的悬停过渡。
    let hover_t = if enabled {
        ui.ctx()
            .animate_bool_with_time(resp.id.with("btn_hover"), hovered, 0.11)
    } else {
        0.0
    };
    let painter = ui.painter();
    if enabled
        && let Some(glow) = pal.glow {
            let strength = if pressed { 0.35 } else { 0.62 + 0.38 * hover_t };
            let g = alpha(glow, (glow.a() as f32 * strength) as u8);
            painter.add(
                Shadow {
                    offset: [0, if pressed { 2 } else { 4 }],
                    blur: if pressed { 8 } else { 10 + (hover_t * 6.0) as u8 },
                    spread: 0,
                    color: g,
                }
                .as_shape(rect, radius),
            );
        }
    // 底边颜色（Win11 平面：不做透明度混合，否则透明按钮会变黑）。
    let (bg, border) = (bg, border);
    painter.rect_filled(rect, radius, bg);
    if border != Color32::TRANSPARENT && border.a() > 0 {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
    if pal.highlight && enabled {
        let hl = Rect::from_min_max(
            pos2(rect.left() + radius, rect.top() + 1.0),
            pos2(rect.right() - radius, rect.top() + 1.5),
        );
        painter.rect_filled(hl, 1.0, alpha(Color32::WHITE, 34 + (24.0 * hover_t) as u8));
    }

    let total = icon_size + gap + galley.size().x;
    let mut x = rect.center().x - total * 0.5;
    if let Some(ic) = icon {
        draw_icon(
            painter,
            pos2(x + icon_size * 0.5, rect.center().y),
            icon_size,
            ic,
            fg,
            (icon_size * 0.115).clamp(1.5, 2.0),
        );
        x += icon_size + gap;
    }
    let text_pos = pos2(x, rect.center().y - galley.size().y * 0.5);
    let snap = |v: f32| (v * ppp).round() / ppp;
    let text_pos = pos2(snap(text_pos.x), snap(text_pos.y));
    painter.galley(text_pos, galley, fg);

    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// 轻量文字按钮（如：全选、取消选择、清空）。
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold_font(12.0), Color32::PLACEHOLDER);
    let size = galley.size() + vec2(16.0, 9.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, 4.0, alpha(color, 24));
    }
    let fg = if hovered {
        mix(color, Color32::WHITE, 0.30)
    } else {
        color
    };
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, fg);
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// 纯图标幽灵按钮。
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    box_size: f32,
    color: Color32,
    hover_color: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(box_size, box_size), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, 4.0, alpha(hover_color, 22));
    }
    let icon_size = box_size * 0.56;
    draw_icon(
        painter,
        rect.center(),
        icon_size,
        icon,
        if hovered { hover_color } else { color },
        (icon_size * 0.11).clamp(1.4, 2.0),
    );
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

// ---------------------------------------------------------------------------
// 徽章 / 复选框 / 筛选标签 / 统计卡片 / 头像
// ---------------------------------------------------------------------------

/// 圆角胶囊徽章（带细边框）。
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    badge_impl(ui, text, color, None)
}

/// 圆角胶囊徽章（带左侧小图标）。
pub fn badge_icon(ui: &mut Ui, text: &str, color: Color32, icon: Icon) -> Response {
    badge_impl(ui, text, color, Some(icon))
}

fn badge_impl(ui: &mut Ui, text: &str, color: Color32, icon: Option<Icon>) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold_font(11.0), color);
    let icon_size = if icon.is_some() { 11.0 } else { 0.0 };
    let gap = if icon.is_some() { 4.0 } else { 0.0 };
    let pad_x = if icon.is_some() { 7.0 } else { 7.0 };
    let height = (galley.size().y + 7.0).max(21.0);
    let width = galley.size().x + icon_size + gap + pad_x * 2.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let radius = 4.0;
    painter.rect_filled(rect, radius, alpha(color, 20));
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, alpha(color, 62)),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + pad_x;
    if let Some(ic) = icon {
        draw_icon(
            painter,
            pos2(x + icon_size * 0.5, rect.center().y),
            icon_size,
            ic,
            color,
            1.5,
        );
        x += icon_size + gap;
    }
    let pos = pos2(x, rect.center().y - galley.size().y * 0.5);
    painter.galley(pos, galley, color);
    resp
}

/// 自绘圆角复选框。`label` 为空时只绘制方框。
pub fn check_box(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let enabled = ui.is_enabled();
    let box_size = 18.0;
    let galley = if label.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            label.to_owned(),
            FontId::proportional(13.0),
            Color32::PLACEHOLDER,
        ))
    };
    let width = if let Some(g) = &galley {
        box_size + 7.0 + g.size().x
    } else {
        box_size
    };
    let height = if let Some(g) = &galley {
        g.size().y.max(box_size)
    } else {
        box_size
    };
    let (rect, mut resp) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let hovered = enabled && resp.hovered();
    if resp.clicked() && enabled {
        *checked = !*checked;
        resp.mark_changed();
    }
    let painter = ui.painter();
    let box_rect = Rect::from_center_size(
        pos2(rect.left() + box_size * 0.5, rect.center().y),
        vec2(box_size, box_size),
    );
    let (fill, border) = if *checked {
        if !enabled {
            (alpha(ACCENT, 80), alpha(ACCENT, 80))
        } else if hovered {
            (ACCENT_LIGHT, ACCENT_LIGHT)
        } else {
            (ACCENT, ACCENT)
        }
    } else if !enabled {
        (Color32::from_rgba_unmultiplied(255, 255, 255, 10), BORDER)
    } else if hovered {
        (Color32::from_rgba_unmultiplied(255, 255, 255, 34), ACCENT)
    } else {
        (INPUT_BG, BORDER_STRONG)
    };
    painter.rect_filled(box_rect, 4.0, fill);
    painter.rect_stroke(
        box_rect,
        4.0,
        Stroke::new(1.2, border),
        StrokeKind::Inside,
    );
    if *checked {
        let fg = if enabled {
            ON_ACCENT
        } else {
            alpha(BG_MAIN, 170)
        };
        draw_icon(painter, box_rect.center(), 12.0, Icon::Check, fg, 2.4);
    }
    if let Some(g) = galley {
        let color = if !enabled {
            FAINT
        } else if hovered {
            TEXT
        } else {
            TEXT_SOFT
        };
        let pos = pos2(
            box_rect.right() + 7.0,
            rect.center().y - g.size().y * 0.5,
        );
        painter.galley(pos, g, color);
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// 侧栏筛选标签（带开关指示点的胶囊按钮），点击切换布尔值。
pub fn toggle_chip(
    ui: &mut Ui,
    value: &mut bool,
    label: &str,
    count: usize,
    color: Color32,
) -> Response {
    let text = format!("{label} {count}");
    let galley = ui
        .painter()
        .layout_no_wrap(text, bold_font(11.8), Color32::WHITE);
    let dot = 8.0;
    let width = 10.0 + dot + 6.0 + galley.size().x + 10.0;
    let height = 27.0;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let hovered = resp.hovered();
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("chip_hover"), hovered, 0.11);
    let painter = ui.painter();
    let radius = 4.0;
    let (fill, border, fg) = if *value {
        (alpha(color, 24), alpha(color, 110), mix(color, Color32::WHITE, 0.30))
    } else if hovered {
        (alpha(Color32::WHITE, 10), BORDER_STRONG, TEXT_SOFT)
    } else {
        (
            alpha(Color32::WHITE, (hover_t * 10.0) as u8),
            mix(BORDER, BORDER_STRONG, hover_t),
            mix(MUTED, TEXT_SOFT, hover_t),
        )
    };
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    let dot_center = pos2(rect.left() + 10.0 + dot * 0.5, rect.center().y);
    if *value {
        painter.circle_filled(dot_center, dot * 0.5, color);
        painter.circle_stroke(dot_center, dot * 0.5 + 2.0, Stroke::new(1.0, alpha(color, 70)));
    } else {
        painter.circle_stroke(dot_center, dot * 0.5 - 0.5, Stroke::new(1.3, FAINT));
    }
    let pos = pos2(
        rect.left() + 10.0 + dot + 6.0,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, fg);
    if hovered {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// 概览统计小卡片（图标 + 标签 + 数值）。Win11 平面卡片：4px 圆角、细描边、无投影。
pub fn stat_tile(
    ui: &mut Ui,
    width: f32,
    icon: Icon,
    color: Color32,
    label: &str,
    value: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 62.0), Sense::hover());
    let hovered = resp.hovered();
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("stat_hover"), hovered, 0.10);
    let painter = ui.painter();
    let fill = mix(CARD, CARD_HOVER, hover_t);
    let border = mix(BORDER, BORDER_STRONG, hover_t);
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, border), StrokeKind::Inside);
    let tile = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 14.0), vec2(28.0, 28.0));
    paint_icon_tile_rect(painter, tile, icon, color);

    let text_rect = Rect::from_min_max(
        pos2(tile.right() + 9.0, rect.top() + 9.0),
        pos2(rect.right() - 8.0, rect.bottom() - 7.0),
    );
    let mut tui = ui.new_child(
        UiBuilder::new()
            .max_rect(text_rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    tui.style_mut().interaction.selectable_labels = false;
    tui.spacing_mut().item_spacing = vec2(2.0, 1.0);
    tui.add(
        egui::Label::new(RichText::new(label).size(10.5).color(FAINT))
            .truncate()
            .selectable(false),
    );
    tui.add(
        egui::Label::new(bold(value, 13.0, TEXT))
            .truncate()
            .selectable(false),
    );
    resp
}

/// 头像占位色：统一的中性灰，不再按软件名随机上色。
pub fn avatar_color(_name: &str) -> Color32 {
    ACCENT
}

/// 绘制软件首字母/首字头像（没有可用图标时的后备）。
pub fn paint_app_avatar(painter: &Painter, rect: Rect, name: &str, strong: bool) {
    let color = avatar_color(name);
    let radius = 4.0;
    let base = if strong {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    };
    painter.rect_filled(rect, radius, base);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, BORDER_STRONG),
        StrokeKind::Inside,
    );
    let letter = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "•".to_string());
    let font = bold_font(rect.width() * 0.42);
    let galley = painter.layout_no_wrap(letter, font, Color32::PLACEHOLDER);
    let fg = if strong { TEXT_SOFT } else { MUTED };
    let _ = color;
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, fg);
}

/// 背景/顶栏/底栏纯色填充（保留函数名，去掉渐变）。
pub fn paint_vgradient(painter: &Painter, rect: Rect, top: Color32, _bottom: Color32) {
    painter.rect_filled(rect, 0.0, top);
}

/// 强调线/分隔线纯色填充（保留函数名，去掉渐变）。
pub fn paint_hgradient(painter: &Painter, rect: Rect, left: Color32, _right: Color32) {
    painter.rect_filled(rect, 0.0, left);
}

/// 顶部内高光已停用（保持素色扁平观感）。
pub fn paint_top_highlight(_painter: &Painter, _rect: Rect, _radius: f32, _strength: u8) {}

/// 进度条：圆角轨道 + 顶部带高光的填充。
pub fn paint_progress_bar(
    painter: &Painter,
    rect: Rect,
    ratio: f32,
    track: Color32,
    color: Color32,
) {
    let radius = 2.0;
    painter.rect_filled(rect, radius, track);
    let ratio = ratio.clamp(0.0, 1.0);
    let w = rect.width() * ratio;
    if w > 1.0 {
        let fill_min_w = (radius * 2.0).min(rect.width());
        let fill = Rect::from_min_size(
            rect.min,
            vec2(w.max(fill_min_w), rect.height()),
        );
        painter.rect_filled(fill, radius, color);
    }
}

/// 运行中流光已停用（保持素色扁平观感）。
pub fn paint_sheen(_painter: &Painter, _rect: Rect, _time: f64, _color: Color32) {}

/// 径向微光已停用（保持素色扁平观感）。
pub fn paint_glow(_painter: &Painter, _center: Pos2, _radius: f32, _color: Color32, _strength: f32) {}

/// 多行换行排版（自绘文本用）。
pub fn layout_wrapped(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(12.0);
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    painter.layout_job(job)
}

/// 单行省略排版（自绘文本用，超出部分以 `…` 结尾）。
pub fn layout_truncated(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(12.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    painter.layout_job(job)
}

/// 绘制圆角卡片背景，返回响应。Win11 卡片：4px 圆角、1px 描边、无投影。
pub fn card_frame() -> Frame {
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(4.0)
        .inner_margin(Margin::same(14))
}


