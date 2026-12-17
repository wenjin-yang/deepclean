//! 提取并缓存各软件自身的图标（Windows API：从 exe / dll / ico 中取图标）。
//!
//! 界面不再用彩色首字母头像，而是尽量显示软件真实图标；
//! 取不到时由调用方回退到素色首字母占位。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use eframe::egui;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, HICON, PrivateExtractIconsW,
};

use crate::model::InstalledApp;

pub struct IconCache {
    entries: RefCell<HashMap<String, Option<egui::TextureHandle>>>,
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            entries: RefCell::new(HashMap::new()),
        }
    }

    /// 取得软件图标纹理；首次访问时从磁盘提取，失败结果也会缓存。
    ///
    /// `size_pt` 是界面上的逻辑尺寸（egui 的 pt）。这里按当前缩放比例换算成
    /// 物理像素并直接按该像素尺寸提取图标，使纹理与屏幕像素 1:1 对应，避免图标发糊。
    pub fn get(&self, ctx: &egui::Context, app: &InstalledApp, size_pt: f32) -> Option<egui::TextureHandle> {
        let px = ((size_pt * ctx.pixels_per_point()).ceil() as i32).clamp(16, 256);
        let key = format!("{}@{}px", app.id, px);
        if let Some(hit) = self.entries.borrow().get(&key) {
            return hit.clone();
        }
        let loaded = load_for_app(ctx, app, &key, px);
        self.entries.borrow_mut().insert(key, loaded.clone());
        loaded
    }
}

fn load_for_app(
    ctx: &egui::Context,
    app: &InstalledApp,
    key: &str,
    px: i32,
) -> Option<egui::TextureHandle> {
    for (path, res) in candidates(app) {
        if let Some(image) = extract_icon(&path, res, px) {
            return Some(ctx.load_texture(
                format!("app_icon_{key}"),
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
    }
    None
}

/// 候选图标来源：先注册表 DisplayIcon，再安装目录里的可执行文件。
fn candidates(app: &InstalledApp) -> Vec<(String, i32)> {
    let mut out: Vec<(String, i32)> = Vec::new();
    if let Some((path, idx)) = parse_display_icon(&app.display_icon) {
        out.push((path, idx));
    }
    let loc = app.install_location.trim().trim_matches('"').trim();
    if !loc.is_empty() {
        let dir = PathBuf::from(loc);
        if dir.is_file() {
            push_unique(&mut out, (dir.to_string_lossy().to_string(), 0));
        } else if let Some(exe) = pick_exe_in_dir(&dir, &app.name) {
            push_unique(&mut out, (exe.to_string_lossy().to_string(), 0));
        }
    }
    out
}

fn push_unique(out: &mut Vec<(String, i32)>, item: (String, i32)) {
    if !out.iter().any(|(p, i)| p.eq_ignore_ascii_case(&item.0) && *i == item.1) {
        out.push(item);
    }
}

/// 解析注册表 DisplayIcon，例如 `"C:\App\app.exe",0`、`C:\App\app.ico`、
/// `@C:\Windows\system32\imageres.dll,-102`。
fn parse_display_icon(raw: &str) -> Option<(String, i32)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let s = s.strip_prefix('@').unwrap_or(s);
    let (path_part, idx) = match s.rfind(',') {
        Some(pos) => {
            let tail = s[pos + 1..].trim();
            match tail.parse::<i32>() {
                Ok(n) => (&s[..pos], n),
                Err(_) => (s, 0),
            }
        }
        None => (s, 0),
    };
    let path = path_part.trim().trim_matches('"').trim();
    if path.is_empty() {
        return None;
    }
    let expanded = expand_env_vars(path);
    Some((expanded, idx))
}

fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let Some(end) = input[i + 1..].find('%') {
                let name = &input[i + 1..i + 1 + end];
                if !name.is_empty() {
                    if let Ok(val) = std::env::var(name) {
                        out.push_str(&val);
                        i = i + end + 2;
                        continue;
                    }
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn pick_exe_in_dir(dir: &Path, app_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let dir_name = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let app_lower = app_name.trim().to_lowercase();
    let mut best: Option<(u8, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension() != Some(OsStr::new("exe")) {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if stem == "unins000"
            || stem == "uninstall"
            || stem == "uninst"
            || stem.starts_with("unins")
            || stem == "setup"
            || stem == "update"
        {
            continue;
        }
        let score = if !dir_name.is_empty() && stem == dir_name {
            0
        } else if !app_lower.is_empty() && app_lower.starts_with(&stem) {
            1
        } else if !dir_name.is_empty() && (stem.contains(&dir_name) || dir_name.contains(&stem)) {
            2
        } else {
            3
        };
        if best.as_ref().map_or(true, |(s, _)| score < *s) {
            best = Some((score, path));
        }
    }
    best.map(|(_, p)| p)
}

/// 从指定文件按资源号提取图标并转换为 egui 图像。
fn extract_icon(path: &str, res_id: i32, px: i32) -> Option<egui::ColorImage> {
    if !Path::new(path).exists() {
        return None;
    }
    extract_icon_sized(path, res_id, px)
}

fn extract_icon_sized(path: &str, res_id: i32, size: i32) -> Option<egui::ColorImage> {
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hicon: HICON = std::ptr::null_mut();
        let mut icon_id: u32 = 0;
        let count = PrivateExtractIconsW(
            wide.as_ptr(),
            res_id,
            size,
            size,
            &mut hicon,
            &mut icon_id,
            1,
            0,
        );
        if count == 0 || hicon.is_null() {
            return None;
        }
        let result = hicon_to_image(hicon, size);
        DestroyIcon(hicon);
        result
    }
}

fn hicon_to_image(hicon: HICON, size: i32) -> Option<egui::ColorImage> {
    unsafe {
    let w = size;
    let h = size;
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h, // 自上而下
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    let hdc = CreateCompatibleDC(std::ptr::null_mut());
    if hdc.is_null() {
        return None;
    }
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let hbm = CreateDIBSection(
        hdc,
        &bmi,
        DIB_RGB_COLORS,
        &mut bits,
        std::ptr::null_mut(),
        0,
    );
    if hbm.is_null() || bits.is_null() {
        DeleteDC(hdc);
        return None;
    }
    let old = SelectObject(hdc, hbm);
    DrawIconEx(hdc, 0, 0, hicon, w, h, 0, std::ptr::null_mut(), DI_NORMAL);

    let len = (w * h * 4) as usize;
    let src = std::slice::from_raw_parts(bits as *const u8, len);
    let mut rgba = vec![0u8; len];
    let mut any_alpha = false;
    for i in (0..len).step_by(4) {
        // DIB 为 BGRA 顺序
        let b = src[i];
        let g = src[i + 1];
        let r = src[i + 2];
        let a = src[i + 3];
        if a != 0 {
            any_alpha = true;
        }
        rgba[i] = r;
        rgba[i + 1] = g;
        rgba[i + 2] = b;
        rgba[i + 3] = a;
    }
    // 旧式图标不写 alpha 通道：把纯黑视为透明，其余不透明。
    if !any_alpha {
        for i in (0..len).step_by(4) {
            let black = rgba[i] < 8 && rgba[i + 1] < 8 && rgba[i + 2] < 8;
            rgba[i + 3] = if black { 0 } else { 255 };
        }
    }

    SelectObject(hdc, old);
    DeleteObject(hbm);
    DeleteDC(hdc);

    Some(egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba,
    ))
    }
}
