//! Windows 服务残留扫描（HKLM\SYSTEM\CurrentControlSet\Services）。

use crate::model::{CleanTarget, InstalledApp, Leftover, LeftoverKind, MatchBasis, Risk, confidence_of};
use crate::reg;
use crate::util;

use super::Matcher;

const SERVICES_KEY: &str = r"SYSTEM\CurrentControlSet\Services";

pub fn scan(
    _app: &InstalledApp,
    m: &Matcher,
    items: &mut Vec<Leftover>,
    _notes: &mut Vec<String>,
) {
    let Some(key) = reg::open("HKLM", SERVICES_KEY) else {
        return;
    };
    let windir = util::norm_path(&util::windows_dir());

    for name in reg::enum_subkeys(&key) {
        let path = format!("{SERVICES_KEY}\\{name}");
        let Some(sk) = reg::open("HKLM", &path) else {
            continue;
        };
        let image = reg::read_string(&sk, "ImagePath").unwrap_or_default();
        if image.trim().is_empty() {
            continue;
        }
        let image_clean = util::expand_env(image.trim().trim_matches('"'));
        let image_lower = image_clean.replace('/', "\\").to_lowercase();
        let display = reg::read_string(&sk, "DisplayName").unwrap_or_default();

        // 系统目录下的服务/驱动一律不碰
        let under_windows = image_lower.contains(&(windir.clone() + "\\"))
            || image_lower.contains("\\windows\\")
            || image_lower.starts_with("\\systemroot\\")
            || image_lower.contains("\\system32\\")
            || image_lower.contains("\\syswow64\\");
        if under_windows {
            continue;
        }

        let path_hit = m.path_match(&image_clean);
        let name_hit = m.strong_exact(&name)
            || m.strong(&name)
            || (!display.is_empty() && m.strong(&display));

        if path_hit {
            items.push(Leftover {
                kind: LeftoverKind::Service,
                target: CleanTarget::Service {
                    name: name.clone(),
                    image_path: image_clean.clone(),
                },
                display: format!("服务: {name}"),
                note: format!(
                    "服务可执行文件指向软件安装目录: {}",
                    util::truncate(&image_clean, 90)
                ),
                bases: vec![MatchBasis::InstallPath],
                confidence: confidence_of(Risk::Low, &[MatchBasis::InstallPath]),
                size: 0,
                risk: Risk::Low,
                checked: true,
            });
        } else if name_hit {
            let basis = m
                .strong_basis(&name)
                .or_else(|| m.strong_basis(&display))
                .unwrap_or(MatchBasis::FuzzyName);
            items.push(Leftover {
                kind: LeftoverKind::Service,
                target: CleanTarget::Service {
                    name: name.clone(),
                    image_path: image_clean.clone(),
                },
                display: format!("服务: {name}"),
                note: format!(
                    "名称匹配的服务（请确认）: {}",
                    util::truncate(&image_clean, 90)
                ),
                bases: vec![basis],
                confidence: confidence_of(Risk::Medium, &[basis]),
                size: 0,
                risk: Risk::Medium,
                checked: false,
            });
        }
    }
}
