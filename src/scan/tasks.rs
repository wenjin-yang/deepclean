//! 计划任务残留扫描（直接解析 C:\Windows\System32\Tasks 下的 XML）。

use crate::model::{CleanTarget, InstalledApp, Leftover, LeftoverKind, MatchBasis, Risk, confidence_of};
use crate::util;

use super::Matcher;

fn decode_task_xml(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        crate::reg::decode_utf16(&bytes[2..], false)
    } else if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        String::from_utf8_lossy(&bytes[3..]).to_string()
    } else {
        String::from_utf8_lossy(bytes).to_string()
    }
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml_unescape(xml[start..end].trim()))
}

fn has_tag(xml: &str, tag: &str) -> bool {
    xml.contains(&format!("<{tag}>"))
}

pub fn scan(
    _app: &InstalledApp,
    m: &Matcher,
    items: &mut Vec<Leftover>,
    notes: &mut Vec<String>,
) {
    let root = util::windows_dir().join("System32\\Tasks");
    if !root.exists() {
        return;
    }
    let mut access_errors = 0usize;

    for entry in walkdir::WalkDir::new(&root)
        .follow_links(false)
        .max_depth(8)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let bytes = match std::fs::read(entry.path()) {
            Ok(b) => b,
            Err(_) => {
                access_errors += 1;
                continue;
            }
        };
        let xml = decode_task_xml(&bytes);

        // 只关心可执行动作
        if !has_tag(&xml, "Command") && !has_tag(&xml, "Exec") {
            continue;
        }
        let command = extract_tag(&xml, "Command").unwrap_or_default();
        let args = extract_tag(&xml, "Arguments").unwrap_or_default();
        let combined = format!("{command} {args}");
        if combined.trim().is_empty() {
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
        let name = extract_tag(&xml, "URI")
            .filter(|s| s.starts_with('\\'))
            .unwrap_or_else(|| format!("\\{rel}"));

        let path_hit = m.path_match(&combined);
        let name_hit = m.strong(&name) || m.strong(&rel);
        let lower_name = name.to_lowercase();
        let system_area = lower_name.starts_with("\\microsoft\\windows\\");

        let (checked, risk, note, bases) = if path_hit {
            (
                true,
                Risk::Low,
                format!(
                    "计划任务命令指向软件安装目录/主程序: {}",
                    util::truncate(&combined, 90)
                ),
                vec![MatchBasis::InstallPath],
            )
        } else if name_hit && !system_area {
            let basis = m
                .strong_basis(&name)
                .or_else(|| m.strong_basis(&rel))
                .unwrap_or(MatchBasis::FuzzyName);
            (
                false,
                Risk::Medium,
                format!(
                    "名称匹配的计划任务（请确认）: {}",
                    util::truncate(&combined, 90)
                ),
                vec![basis],
            )
        } else {
            continue;
        };

        items.push(Leftover {
            kind: LeftoverKind::Task,
            target: CleanTarget::Task {
                name: name.clone(),
                task_file: Some(entry.path().to_path_buf()),
            },
            display: format!("计划任务: {name}"),
            note,
            confidence: confidence_of(risk, &bases),
            bases,
            size: 0,
            risk,
            checked,
        });
    }

    if access_errors > 0 {
        notes.push(format!(
            "有 {access_errors} 个计划任务文件无法读取（权限不足），可能遗漏个别残留"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_task_xml() {
        let xml = r#"<Task><Actions><Exec><Command>"C:\Program Files\Foo\foo.exe"</Command><Arguments>--update &amp; run</Arguments></Exec></Actions><URI>\Foo\Updater</URI></Task>"#;
        assert_eq!(
            extract_tag(xml, "Command").as_deref(),
            Some(r#""C:\Program Files\Foo\foo.exe""#)
        );
        assert_eq!(
            extract_tag(xml, "Arguments").as_deref(),
            Some("--update & run")
        );
        assert_eq!(extract_tag(xml, "URI").as_deref(), Some(r"\Foo\Updater"));
        assert!(has_tag(xml, "Exec"));
        assert!(extract_tag(xml, "Missing").is_none());
    }

    #[test]
    fn decode_utf16_bom() {
        let s = "<Task><URI>\\测试</URI></Task>";
        let mut bytes = vec![0xFF, 0xFE];
        for u in s.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let out = decode_task_xml(&bytes);
        assert!(out.contains("\\测试"));
    }
}
