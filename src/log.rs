//! 极简文件日志，便于排查卸载/清理过程中的问题。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::util;

static LOGGER: OnceLock<Mutex<Option<File>>> = OnceLock::new();

pub fn log_path() -> PathBuf {
    util::log_dir().join("deepclean.log")
}

fn logger() -> &'static Mutex<Option<File>> {
    LOGGER.get_or_init(|| {
        let dir = util::log_dir();
        let _ = std::fs::create_dir_all(&dir);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("deepclean.log"))
            .ok();
        Mutex::new(file)
    })
}

pub fn init() {
    // 简单轮转：超过 2MB 时重开新文件
    let path = log_path();
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    let _ = logger();
    write("================ DeepClean 启动 ================");
}

pub fn write(msg: &str) {
    let line = format!("[{}] {}\n", util::now_string(), msg);
    if let Ok(mut guard) = logger().lock() {
        if let Some(f) = guard.as_mut() {
            let _ = f.write_all(line.as_bytes());
            let _ = f.flush();
        }
    }
}
