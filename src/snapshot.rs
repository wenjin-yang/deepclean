//! 卸载前后快照：记录常见位置的文件、注册表键/值、服务与计划任务，
//! 用于对比卸载程序实际移除了什么、留下了什么。全程只读。

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::CleanTarget;
use crate::{reg, util};

/// 单类条目上限，避免在超大用户目录下无限制遍历。
const MAX_PATH_ENTRIES: usize = 60_000;
const MAX_REG_KEYS: usize = 20_000;

const SNAPSHOT_SOFTWARE_ROOTS: &[(&str, &str)] = &[
    ("HKLM", r"SOFTWARE"),
    ("HKLM", r"SOFTWARE\WOW6432Node"),
    ("HKCU", r"SOFTWARE"),
];

const SNAPSHOT_VALUE_KEYS: &[(&str, &str)] = &[
    ("HKCU", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    (
        "HKLM",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
    ),
    (
        "HKLM",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKLM",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        "HKCU",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
];

const SERVICES_KEY: &str = r"SYSTEM\CurrentControlSet\Services";

/// 某一时刻的系统痕迹快照（原始大小写，比较时统一小写）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub paths: BTreeSet<String>,
    pub reg_keys: BTreeSet<String>,
    pub reg_values: BTreeSet<String>,
    pub services: BTreeSet<String>,
    pub tasks: BTreeSet<String>,
    /// 条目数量达到上限，快照不完整
    pub truncated: bool,
}

/// 小写化的索引，用于快速判断某一目标是否曾出现在快照中。
pub struct SnapshotIndex {
    paths: HashSet<String>,
    reg_keys: HashSet<String>,
    reg_values: HashSet<String>,
    services: HashSet<String>,
    tasks: HashSet<String>,
}

impl Snapshot {
    /// 建立小写化索引。
    pub fn index(&self) -> SnapshotIndex {
        SnapshotIndex {
            paths: self.paths.iter().map(|p| p.to_lowercase()).collect(),
            reg_keys: self.reg_keys.iter().map(|k| k.to_lowercase()).collect(),
            reg_values: self
                .reg_values
                .iter()
                .map(|k| k.to_lowercase())
                .collect(),
            services: self.services.iter().map(|s| s.to_lowercase()).collect(),
            tasks: self.tasks.iter().map(|t| t.to_lowercase()).collect(),
        }
    }

    /// 相对 `base` 新增的条目（卸载过程中新产生的痕迹）。
    pub fn appeared_since(&self, base: &SnapshotIndex) -> Appeared {
        let mut out = Appeared::default();
        for p in &self.paths {
            if !base.paths.contains(&p.to_lowercase()) {
                out.paths.push(PathBuf::from(p));
            }
        }
        for k in &self.reg_keys {
            if !base.reg_keys.contains(&k.to_lowercase())
                && let Some((hive, path)) = k.split_once('|')
            {
                out.reg_keys.push((hive.to_string(), path.to_string()));
            }
        }
        for v in &self.reg_values {
            if !base.reg_values.contains(&v.to_lowercase())
                && let Some((key, name)) = v.rsplit_once('|')
                && let Some((hive, path)) = key.split_once('|')
            {
                out.reg_values
                    .push((hive.to_string(), path.to_string(), name.to_string()));
            }
        }
        for s in &self.services {
            if !base.services.contains(&s.to_lowercase()) {
                out.services.push(s.clone());
            }
        }
        for t in &self.tasks {
            if !base.tasks.contains(&t.to_lowercase()) {
                out.tasks.push(t.clone());
            }
        }
        out
    }

    /// 相对 `base` 消失的条目数量（卸载程序确实清理掉的痕迹）。
    /// 请改用 `disappeared_count(base, &self.index())`。
    #[allow(dead_code)]
    pub fn removed_count(&self, base: &SnapshotIndex) -> usize {
        disappeared_count(base, &self.index())
    }
}

impl SnapshotIndex {
    /// 目标是否曾出现在该快照中（即卸载前已存在）。
    pub fn contains_target(&self, target: &CleanTarget) -> bool {
        match target {
            CleanTarget::Path(p) => self.paths.contains(&util::norm_path(p)),
            CleanTarget::RegistryKey { hive, path } => {
                self.reg_keys.contains(&key_id(hive, path))
            }
            CleanTarget::RegistryValue { hive, path, name } => {
                self.reg_values
                    .contains(&format!("{}|{}", key_id(hive, path), name.to_lowercase()))
            }
            CleanTarget::Service { name, .. } => self.services.contains(&name.to_lowercase()),
            CleanTarget::Task { name, task_file } => {
                let id = task_id(task_file.as_deref(), name);
                self.tasks.contains(&id)
            }
        }
    }
}

/// 相对基线快照新增的条目。
#[derive(Clone, Debug, Default)]
pub struct Appeared {
    pub paths: Vec<PathBuf>,
    pub reg_keys: Vec<(String, String)>,
    pub reg_values: Vec<(String, String, String)>,
    pub services: Vec<String>,
    pub tasks: Vec<String>,
}

fn key_id(hive: &str, path: &str) -> String {
    format!("{}|{}", hive.to_lowercase(), path.to_lowercase())
}

fn task_id(task_file: Option<&Path>, name: &str) -> String {
    let trimmed = name.trim();
    if !trimmed.is_empty() {
        return trimmed
            .replace('/', "\\")
            .trim_start_matches('\\')
            .to_lowercase();
    }
    task_file
        .map(|p| {
            p.file_name()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// 捕获当前系统快照（只读）。
pub fn capture() -> Snapshot {
    let mut s = Snapshot::default();
    capture_paths(&mut s);
    capture_registry(&mut s);
    capture_services(&mut s);
    capture_tasks(&mut s);
    s
}

fn capture_paths(s: &mut Snapshot) {
    let mut roots: Vec<(PathBuf, usize)> = Vec::new();
    for p in util::program_files_dirs() {
        roots.push((p, 3));
    }
    roots.push((util::program_data_dir(), 3));
    roots.push((util::local_app_data(), 3));
    roots.push((util::roaming_app_data(), 3));
    for p in util::start_menu_dirs() {
        roots.push((p, 5));
    }
    for p in util::desktop_dirs() {
        roots.push((p, 2));
    }
    for p in util::startup_dirs() {
        roots.push((p, 2));
    }
    for p in util::temp_dirs() {
        roots.push((p, 2));
    }
    roots.push((util::prefetch_dir(), 1));
    roots.push((util::windows_dir().join("CrashDumps"), 1));

    for (root, depth) in roots {
        if !root.exists() {
            continue;
        }
        if s.paths.len() >= MAX_PATH_ENTRIES {
            s.truncated = true;
            return;
        }
        for entry in walkdir::WalkDir::new(&root)
            .follow_links(false)
            .max_depth(depth)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.path() == root {
                continue;
            }
            if s.paths.len() >= MAX_PATH_ENTRIES {
                s.truncated = true;
                return;
            }
            s.paths.insert(entry.path().display().to_string());
        }
    }
}

fn capture_registry(s: &mut Snapshot) {
    for (hive, root) in SNAPSHOT_SOFTWARE_ROOTS {
        let Some(root_key) = reg::open(hive, root) else {
            continue;
        };
        for top in reg::enum_subkeys(&root_key) {
            if s.reg_keys.len() >= MAX_REG_KEYS {
                s.truncated = true;
                break;
            }
            let top_path = format!("{root}\\{top}");
            s.reg_keys.insert(format!("{hive}|{top_path}"));
            let Some(top_key) = reg::open(hive, &top_path) else {
                continue;
            };
            for child in reg::enum_subkeys(&top_key) {
                if s.reg_keys.len() >= MAX_REG_KEYS {
                    s.truncated = true;
                    break;
                }
                s.reg_keys
                    .insert(format!("{hive}|{top_path}\\{child}"));
            }
        }
    }
    for (hive, path) in SNAPSHOT_VALUE_KEYS {
        let Some(key) = reg::open(hive, path) else {
            continue;
        };
        for (name, _data) in reg::enum_values_text(&key) {
            if name.is_empty() {
                continue;
            }
            s.reg_values.insert(format!("{hive}|{path}|{name}"));
        }
    }
}

fn capture_services(s: &mut Snapshot) {
    let Some(key) = reg::open("HKLM", SERVICES_KEY) else {
        return;
    };
    for name in reg::enum_subkeys(&key) {
        s.services.insert(name);
    }
}

fn capture_tasks(s: &mut Snapshot) {
    let root = util::windows_dir().join("System32\\Tasks");
    if !root.exists() {
        return;
    }
    for entry in walkdir::WalkDir::new(&root)
        .follow_links(false)
        .max_depth(6)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&root)
            .map(|p| {
                p.components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("\\")
            })
            .unwrap_or_default();
        if !rel.is_empty() {
            s.tasks.insert(rel);
        }
    }
}

/// 纯逻辑：统计 `older` 中有、`newer` 中没有的条目数。
pub fn disappeared_count(older: &SnapshotIndex, newer: &SnapshotIndex) -> usize {
    let mut n = 0;
    for k in &older.paths {
        if !newer.paths.contains(k) {
            n += 1;
        }
    }
    for k in &older.reg_keys {
        if !newer.reg_keys.contains(k) {
            n += 1;
        }
    }
    for k in &older.reg_values {
        if !newer.reg_values.contains(k) {
            n += 1;
        }
    }
    for k in &older.services {
        if !newer.services.contains(k) {
            n += 1;
        }
    }
    for k in &older.tasks {
        if !newer.tasks.contains(k) {
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(paths: &[&str], keys: &[&str]) -> Snapshot {
        Snapshot {
            paths: paths.iter().map(|s| s.to_string()).collect(),
            reg_keys: keys.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn contained_targets_match_case_insensitively() {
        let s = snap(
            &[r"C:\Program Files\Foo\Bar"],
            &["HKLM|SOFTWARE\\Foo"],
        );
        let idx = s.index();
        assert!(idx.contains_target(&CleanTarget::Path(PathBuf::from(
            r"c:\program files\foo\bar"
        ))));
        assert!(idx.contains_target(&CleanTarget::RegistryKey {
            hive: "hklm".into(),
            path: "software\\foo".into(),
        }));
        assert!(!idx.contains_target(&CleanTarget::Path(PathBuf::from(
            r"C:\Program Files\Foo\Baz"
        ))));
    }

    #[test]
    fn appeared_and_disappeared() {
        let older = snap(&[r"C:\A", r"C:\B"], &["HKLM|SOFTWARE\\X"]);
        let newer = snap(&[r"C:\B", r"C:\C"], &["HKLM|SOFTWARE\\X", "HKCU|SOFTWARE\\Y"]);
        let appeared = newer.appeared_since(&older.index());
        assert_eq!(appeared.paths, vec![PathBuf::from(r"C:\C")]);
        assert_eq!(
            appeared.reg_keys,
            vec![("HKCU".to_string(), "SOFTWARE\\Y".to_string())]
        );
        assert_eq!(disappeared_count(&older.index(), &newer.index()), 1);
    }

    #[test]
    fn reg_values_parsed_with_hive_and_name() {
        let older = snap(&[], &[]);
        let mut newer = snap(&[], &[]);
        newer
            .reg_values
            .insert("HKLM|SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run|FooAuto".into());
        let appeared = newer.appeared_since(&older.index());
        assert_eq!(
            appeared.reg_values,
            vec![(
                "HKLM".to_string(),
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run".to_string(),
                "FooAuto".to_string()
            )]
        );
        let idx = newer.index();
        assert!(idx.contains_target(&CleanTarget::RegistryValue {
            hive: "HKLM".into(),
            path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run".into(),
            name: "fooauto".into(),
        }));
    }

    #[test]
    fn task_target_matches_relative_name() {
        let s = snap(&[], &[]);
        let mut s = s;
        s.tasks.insert("Foo\\Updater".into());
        let idx = s.index();
        assert!(idx.contains_target(&CleanTarget::Task {
            name: "\\Foo\\Updater".into(),
            task_file: None,
        }));
    }
}
