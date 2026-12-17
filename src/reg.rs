//! winreg 封装。全部使用“字面路径”（32 位项显式带 WOW6432Node），
//! 以便与 reg.exe 导出/导入和用户可见的注册表路径保持一致。

use std::path::Path;

use winreg::RegKey;
use winreg::RegValue;
use winreg::enums::*;

use crate::util;

pub fn hive(name: &str) -> Option<RegKey> {
    match name.to_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => Some(RegKey::predef(HKEY_LOCAL_MACHINE)),
        "HKCU" | "HKEY_CURRENT_USER" => Some(RegKey::predef(HKEY_CURRENT_USER)),
        _ => None,
    }
}

/// reg.exe 使用的完整根键名。
pub fn hive_long(name: &str) -> Option<&'static str> {
    match name.to_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => Some("HKEY_LOCAL_MACHINE"),
        "HKCU" | "HKEY_CURRENT_USER" => Some("HKEY_CURRENT_USER"),
        _ => None,
    }
}

pub fn full_display(hive_name: &str, path: &str) -> String {
    format!("{}\\{}", hive_name.to_uppercase(), path.trim_matches('\\'))
}

pub fn full_reg_exe(hive_name: &str, path: &str) -> Option<String> {
    Some(format!(
        "{}\\{}",
        hive_long(hive_name)?,
        path.trim_matches('\\')
    ))
}

pub fn open(hive_name: &str, path: &str) -> Option<RegKey> {
    let h = hive(hive_name)?;
    if path.is_empty() {
        return Some(h);
    }
    h.open_subkey_with_flags(path, KEY_READ).ok()
}

pub fn key_exists(hive_name: &str, path: &str) -> bool {
    open(hive_name, path).is_some()
}

pub fn enum_subkeys(key: &RegKey) -> Vec<String> {
    key.enum_keys().filter_map(|k| k.ok()).collect::<Vec<_>>()
}

pub fn vtype_to_u32(t: &RegType) -> u32 {
    match t {
        RegType::REG_NONE => 0,
        RegType::REG_SZ => 1,
        RegType::REG_EXPAND_SZ => 2,
        RegType::REG_BINARY => 3,
        RegType::REG_DWORD => 4,
        RegType::REG_DWORD_BIG_ENDIAN => 5,
        RegType::REG_LINK => 6,
        RegType::REG_MULTI_SZ => 7,
        RegType::REG_RESOURCE_LIST => 8,
        RegType::REG_FULL_RESOURCE_DESCRIPTOR => 9,
        RegType::REG_RESOURCE_REQUIREMENTS_LIST => 10,
        RegType::REG_QWORD => 11,
    }
}

pub fn u32_to_vtype(v: u32) -> RegType {
    match v {
        0 => RegType::REG_NONE,
        1 => RegType::REG_SZ,
        2 => RegType::REG_EXPAND_SZ,
        3 => RegType::REG_BINARY,
        4 => RegType::REG_DWORD,
        5 => RegType::REG_DWORD_BIG_ENDIAN,
        6 => RegType::REG_LINK,
        7 => RegType::REG_MULTI_SZ,
        8 => RegType::REG_RESOURCE_LIST,
        9 => RegType::REG_FULL_RESOURCE_DESCRIPTOR,
        10 => RegType::REG_RESOURCE_REQUIREMENTS_LIST,
        11 => RegType::REG_QWORD,
        _ => RegType::REG_BINARY,
    }
}

/// 将注册表字符串值（UTF-16LE）解码为 String。
pub fn decode_utf16(bytes: &[u8], multi: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    if multi {
        let mut parts: Vec<String> = Vec::new();
        let mut cur = String::new();
        for u in units {
            if u == 0 {
                if !cur.is_empty() {
                    parts.push(std::mem::take(&mut cur));
                }
            } else {
                cur.push(char::from_u32(u as u32).unwrap_or('\u{FFFD}'));
            }
        }
        if !cur.is_empty() {
            parts.push(cur);
        }
        parts.join("; ")
    } else {
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        units[..end]
            .iter()
            .map(|&u| char::from_u32(u as u32).unwrap_or('\u{FFFD}'))
            .collect()
    }
}

pub fn raw_to_string(raw: &RegValue) -> String {
    match vtype_to_u32(&raw.vtype) {
        1 | 2 => decode_utf16(&raw.bytes, false),
        7 => decode_utf16(&raw.bytes, true),
        4 => {
            if raw.bytes.len() >= 4 {
                u32::from_le_bytes([raw.bytes[0], raw.bytes[1], raw.bytes[2], raw.bytes[3]])
                    .to_string()
            } else {
                String::new()
            }
        }
        11 => {
            if raw.bytes.len() >= 8 {
                let mut b = [0u8; 8];
                b.copy_from_slice(&raw.bytes[..8]);
                u64::from_le_bytes(b).to_string()
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

pub fn read_string(key: &RegKey, name: &str) -> Option<String> {
    if let Ok(v) = key.get_value::<String, _>(name) {
        return Some(v);
    }
    let raw = key.get_raw_value(name).ok()?;
    match vtype_to_u32(&raw.vtype) {
        1 | 2 | 7 => Some(raw_to_string(&raw)),
        _ => None,
    }
}

pub fn read_dword(key: &RegKey, name: &str) -> Option<u32> {
    if let Ok(v) = key.get_value::<u32, _>(name) {
        return Some(v);
    }
    let raw = key.get_raw_value(name).ok()?;
    if raw.bytes.len() >= 4 {
        Some(u32::from_le_bytes([
            raw.bytes[0],
            raw.bytes[1],
            raw.bytes[2],
            raw.bytes[3],
        ]))
    } else {
        None
    }
}

/// 枚举一个键下的所有值，返回 (值名, 文本形式内容)。
pub fn enum_values_text(key: &RegKey) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in key.enum_values() {
        if let Ok((name, raw)) = item {
            out.push((name, raw_to_string(&raw)));
        }
    }
    out
}

fn split_parent(path: &str) -> Option<(String, String)> {
    let path = path.trim_matches('\\');
    let idx = path.rfind('\\')?;
    Some((path[..idx].to_string(), path[idx + 1..].to_string()))
}

/// 递归删除整个键（含所有子键）。
pub fn delete_tree(hive_name: &str, path: &str) -> Result<(), String> {
    let path = path.trim_matches('\\');
    if path.is_empty() {
        return Err("拒绝删除注册表根键".into());
    }
    let Some((parent_path, name)) = split_parent(path) else {
        return Err("拒绝删除注册表顶层键".into());
    };
    let base = hive(hive_name).ok_or_else(|| "未知的注册表根键".to_string())?;
    let parent = base
        .open_subkey_with_flags(&parent_path, KEY_ALL_ACCESS)
        .map_err(|e| format!("打开父键失败: {e}"))?;
    // RegDeleteTreeW 会连同目标键本身一起删除；成功后键已不存在，
    // 不能再调用 delete_subkey（否则返回 ERROR_FILE_NOT_FOUND）。
    match parent.delete_subkey_all(&name) {
        Ok(()) => Ok(()),
        Err(e) => {
            // 键在打开父键之后被别的进程删掉：视为成功（幂等）。
            if !key_exists(hive_name, path) {
                return Ok(());
            }
            // RegDeleteTreeW 对个别带只读/受保护子键的键可能失败，退回逐层删除。
            delete_tree_fallback(&parent, &name)
                .map_err(|fe| format!("删除子键失败: {e}（回退删除也失败: {fe}）"))
        }
    }
}

/// 逐层删除子键后再删自身（RegDeleteTreeW 的退路）。
fn delete_tree_fallback(parent: &RegKey, name: &str) -> Result<(), String> {
    let key = parent
        .open_subkey_with_flags(name, KEY_ALL_ACCESS)
        .map_err(|e| format!("打开键失败: {e}"))?;
    for sub in enum_subkeys(&key) {
        delete_tree_fallback(&key, &sub)?;
    }
    parent
        .delete_subkey(name)
        .map_err(|e| format!("删除键失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_tree_removes_key_and_subkeys() {
        let root = format!(
            "SOFTWARE\\DeepCleanTest_{}_{}",
            std::process::id(),
            util::timestamp_string()
        );
        let path = format!("{root}\\sub\\leaf");
        create_key_path("HKCU", &path).expect("create test key");
        assert!(key_exists("HKCU", &path));
        delete_tree("HKCU", &root).expect("delete_tree 应一次成功，不报 os error 2");
        assert!(!key_exists("HKCU", &root));
    }

    #[test]
    fn delete_tree_missing_key_is_ok() {
        let root = format!(
            "SOFTWARE\\DeepCleanNoSuchKey_{}_{}",
            std::process::id(),
            util::timestamp_string()
        );
        assert!(!key_exists("HKCU", &root));
        assert!(delete_tree("HKCU", &root).is_ok());
    }
}

pub fn delete_value(hive_name: &str, path: &str, name: &str) -> Result<(), String> {
    let base = hive(hive_name).ok_or_else(|| "未知的注册表根键".to_string())?;
    let key = base
        .open_subkey_with_flags(path.trim_matches('\\'), KEY_ALL_ACCESS)
        .map_err(|e| format!("打开键失败: {e}"))?;
    key.delete_value(name)
        .map_err(|e| format!("删除值失败: {e}"))
}

pub fn read_raw(hive_name: &str, path: &str, name: &str) -> Option<RegValue<'static>> {
    let key = open(hive_name, path)?;
    let raw = key.get_raw_value(name).ok()?;
    Some(RegValue {
        bytes: std::borrow::Cow::Owned(raw.bytes.to_vec()),
        vtype: raw.vtype,
    })
}

/// 逐级创建键路径（类似 REG_CREATE_KEY_EX 的行为）。
pub fn create_key_path(hive_name: &str, path: &str) -> Result<RegKey, String> {
    let base = hive(hive_name).ok_or_else(|| "未知的注册表根键".to_string())?;
    let path = path.trim_matches('\\');
    if path.is_empty() {
        return Ok(base);
    }
    let mut current = base;
    for part in path.split('\\') {
        if part.is_empty() {
            continue;
        }
        current = current
            .create_subkey(part)
            .map_err(|e| format!("创建注册表键失败 {part}: {e}"))?
            .0;
    }
    Ok(current)
}

pub fn write_raw(
    hive_name: &str,
    path: &str,
    name: &str,
    vtype: u32,
    bytes: &[u8],
) -> Result<(), String> {
    let key = create_key_path(hive_name, path)?;
    let value = RegValue {
        bytes: std::borrow::Cow::Owned(bytes.to_vec()),
        vtype: u32_to_vtype(vtype),
    };
    key.set_raw_value(name, &value)
        .map_err(|e| format!("写入注册表值失败: {e}"))
}

/// 用 reg.exe 导出注册表键到 .reg 文件。
pub fn export_key(hive_name: &str, path: &str, file: &Path) -> Result<(), String> {
    let full = full_reg_exe(hive_name, path).ok_or_else(|| "未知的注册表根键".to_string())?;
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file_s = file.to_string_lossy().to_string();
    let out = util::run_hidden("reg.exe", &["export", &full, &file_s, "/y"])?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let out_s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Err(format!(
            "reg export 失败（{}）: {} {}",
            out.status.code().unwrap_or(-1),
            err,
            out_s
        ));
    }
    if !file.exists() {
        return Err("reg export 未生成导出文件".into());
    }
    Ok(())
}

/// 用 reg.exe 导入 .reg 文件。
pub fn import_file(file: &Path) -> Result<(), String> {
    let file_s = file.to_string_lossy().to_string();
    let out = util::run_hidden("reg.exe", &["import", &file_s])?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let out_s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Err(format!(
            "reg import 失败（{}）: {} {}",
            out.status.code().unwrap_or(-1),
            err,
            out_s
        ));
    }
    Ok(())
}
