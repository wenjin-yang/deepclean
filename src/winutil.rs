//! Windows 原生能力封装：UAC 提权、消息框、延迟删除等。

use std::path::Path;

use core::ffi::c_void;
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

fn message_box(text: &str, flags: u32) -> i32 {
    let title = wide("DeepClean");
    let body = wide(text);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            flags,
        ) as i32
    }
}

pub fn error_box(text: &str) {
    message_box(text, MB_OK | MB_ICONERROR);
}

fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    if !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '"' => {
                for _ in 0..=backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push('"');
            }
            c => {
                backslashes = 0;
                out.push(c);
            }
        }
    }
    for _ in 0..backslashes {
        out.push('\\');
    }
    out.push('"');
    out
}

/// 以管理员身份重新启动自身（触发 UAC）。返回 true 表示已成功拉起新进程。
pub fn relaunch_elevated() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--no-elevate")
        .collect();
    let params = args
        .iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ");

    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params_w = wide(&params);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params_w.as_ptr(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        )
    };
    result as isize > 32
}

/// 命令行模式下附加到父进程的控制台。release 构建使用 GUI 子系统，默认没有控制台，
/// 附加后 `--list` / `--scan` 的输出才能显示在终端里。
pub fn attach_parent_console() {
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// 安排在当前进程退出后（或下次重启时）删除文件/空目录。需要管理员权限。
pub fn move_on_reboot(path: &Path) -> bool {
    let w = wide(&path.to_string_lossy());
    unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

/// 旧系统回退：调用未公开的 `SetWindowCompositionAttribute` 开启 Acrylic 模糊背景。
/// （该导出不在 user32.lib 里，只能动态取地址。）
unsafe fn enable_acrylic(hwnd: *mut c_void) {
    unsafe {
        let name = wide("user32.dll");
        let lib = LoadLibraryW(name.as_ptr());
        if lib.is_null() {
            return;
        }
        let proc_name = c"SetWindowCompositionAttribute";
        let proc = GetProcAddress(lib, proc_name.as_ptr() as *const u8);
        if let Some(func) = proc {
            let func: unsafe extern "system" fn(*mut c_void, *mut WindowCompositionAttribData) -> i32 =
                std::mem::transmute(func);
            let mut policy = AccentPolicy {
                accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
                accent_flags: 2,
                gradient_color: 0xCC1E1D1B, // 0xAABBGGRR
                animation_id: 0,
            };
            let mut data = WindowCompositionAttribData {
                attrib: 19, // WCA_ACCENT_POLICY
                pv_data: &mut policy as *mut AccentPolicy as *mut c_void,
                cb_data: std::mem::size_of::<AccentPolicy>(),
            };
            func(hwnd, &mut data);
        }
        FreeLibrary(lib);
    }
}


/// 从 eframe 窗口句柄取出 Win32 HWND。
pub fn window_hwnd(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
        _ => None,
    }
}

/// 让窗口呈现 Windows 11 Fluent 材质：暗色标题栏 + 圆角 + Mica（不可用时回退 Acrylic）。
pub fn apply_backdrop(hwnd: isize) {
    let hwnd = hwnd as *mut c_void;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let dark: u32 = 1;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const u32 as *const c_void,
            4,
        );
        let corner: u32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const u32 as *const c_void,
            4,
        );
        let border: u32 = 0x0040_3a36; // COLORREF = 0x00BBGGRR，柔和的深灰描边
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &border as *const u32 as *const c_void,
            4,
        );

        let mut hr: i32 = -1;
        // 优先 Acrylic（真实模糊窗口背后的内容，透明感最强），失败再退 Mica。
        for backdrop in [DWMSBT_TRANSIENTWINDOW, DWMSBT_MAINWINDOW] {
            let kind = backdrop as u32;
            hr = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                &kind as *const u32 as *const c_void,
                4,
            );
            if hr >= 0 {
                break;
            }
        }
        if hr < 0 {
            // 旧系统回退：Acrylic 模糊背景。
            enable_acrylic(hwnd);
        }
    }
}
