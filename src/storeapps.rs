//! Microsoft Store / UWP 应用（Appx 包）枚举。
//!
//! 通过系统自带的 Windows PowerShell 调用 Appx 模块查询当前用户的包列表；
//! 卸载命令直接写成 `powershell.exe ... Remove-AppxPackage -Package '<PackageFullName>'`，
//! 这样能复用通用的卸载执行流程，无需额外分支。

use crate::model::InstalledApp;
use crate::util;

const PS_SCRIPT: &str = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$out = Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.IsResourcePackage -and $_.PackageFamilyName } | ForEach-Object {
  $dn = $_.Name
  $pub = ''
  $m = Join-Path $_.InstallLocation 'AppxManifest.xml'
  if ($_.InstallLocation -and (Test-Path -LiteralPath $m)) {
    try {
      $x = [xml](Get-Content -LiteralPath $m -Raw -ErrorAction Stop)
      $p = $x.Package.Properties
      if ($p.DisplayName -and $p.DisplayName -notmatch '^ms-resource') { $dn = $p.DisplayName }
      if ($p.PublisherDisplayName -and $p.PublisherDisplayName -notmatch '^ms-resource') { $pub = $p.PublisherDisplayName }
    } catch { }
  }
  [pscustomobject]@{
    Name = $dn
    Version = "$($_.Version)"
    Publisher = $pub
    Family = $_.PackageFamilyName
    Full = $_.PackageFullName
    Location = "$($_.InstallLocation)"
  }
}
if ($out) { $out | ConvertTo-Json -Compress -Depth 3 }
"#;

/// 枚举当前用户的 Store / UWP 应用；失败（无 PowerShell、被策略禁用等）时返回空列表。
pub fn list() -> Vec<InstalledApp> {
    let Ok(out) = util::command_hidden("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            PS_SCRIPT,
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_packages(&text)
}

fn parse_packages(text: &str) -> Vec<InstalledApp> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return Vec::new();
    };
    let entries: Vec<&serde_json::Value> = match &v {
        serde_json::Value::Array(a) => a.iter().collect(),
        serde_json::Value::Object(_) => vec![&v],
        _ => Vec::new(),
    };
    let mut apps = Vec::new();
    for e in entries {
        let s = |k: &str| {
            e.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let name = s("Name");
        let family = s("Family");
        let full = s("Full");
        if name.is_empty() || family.is_empty() || full.is_empty() {
            continue;
        }
        // 系统/资源包常以 GUID 作为名称（清单里的显示名是 ms-resource），跳过。
        if looks_like_guid(&name) {
            continue;
        }
        let quoted = full.replace('\'', "''");
        let cmd = format!(
            "powershell.exe -NoProfile -NonInteractive -Command \"Remove-AppxPackage -Package '{quoted}'\""
        );
        apps.push(InstalledApp {
            id: format!("UWP|Store|{family}"),
            name,
            version: s("Version"),
            publisher: s("Publisher"),
            install_location: s("Location"),
            uninstall_string: cmd.clone(),
            quiet_uninstall_string: cmd,
            display_icon: String::new(),
            install_date: String::new(),
            estimated_size_kb: 0,
            system_component: false,
            is_update: false,
            is_msi: false,
            product_code: None,
            reg_hive: String::new(),
            reg_path: String::new(),
            key_name: family,
        });
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn looks_like_guid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, c) in b.iter().enumerate() {
        if [8, 13, 18, 23].contains(&i) {
            if *c != b'-' {
                return false;
            }
        } else if !c.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_single_object() {
        let json = r#"{"Name":"计算器","Version":"11.2210.0.0","Publisher":"Microsoft Corporation","Family":"Microsoft.WindowsCalculator_8wekyb3d8bbwe","Full":"Microsoft.WindowsCalculator_11.2210.0.0_x64__8wekyb3d8bbwe","Location":"C:\\Program Files\\WindowsApps\\Microsoft.WindowsCalculator_11.2210.0.0_x64__8wekyb3d8bbwe"}"#;
        let apps = parse_packages(json);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "计算器");
        assert_eq!(apps[0].id, "UWP|Store|Microsoft.WindowsCalculator_8wekyb3d8bbwe");
        assert!(apps[0].uninstall_string.contains("Remove-AppxPackage -Package 'Microsoft.WindowsCalculator_11.2210.0.0_x64__8wekyb3d8bbwe'"));
        assert_eq!(
            apps[0].package_family(),
            Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe")
        );
    }

    #[test]
    fn parse_array_skips_incomplete_and_bad_json() {
        let json = r#"[{"Name":"A","Family":"A_1","Full":"A_full"},{"Name":"B","Family":"","Full":"B_full"},{"Name":"1527c705-839a-4832-9118-54d4bd6a0c89","Family":"X_1","Full":"X_full"}]"#;
        let apps = parse_packages(json);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "A");
        assert!(parse_packages("").is_empty());
        assert!(parse_packages("not json").is_empty());
        assert!(parse_packages("{}").is_empty());
    }

    #[test]
    fn uninstall_command_parses_into_powershell_call() {
        let json = r#"{"Name":"计算器","Family":"Fam_1","Full":"Fam_1.2_x64__abc"}"#;
        let apps = parse_packages(json);
        let launch = crate::uninstall::build(&apps[0], false).expect("launch");
        assert_eq!(launch.program, "powershell.exe");
        assert_eq!(launch.args[0], "-NoProfile");
        assert!(
            launch.args.last().unwrap()
                == "Remove-AppxPackage -Package 'Fam_1.2_x64__abc'",
            "unexpected args: {:?}",
            launch.args
        );
    }

    #[test]
    fn uninstall_command_quotes_single_quotes() {        let json = r#"{"Name":"Odd","Family":"Odd_1","Full":"Odd'Full"}"#;
        let apps = parse_packages(json);
        assert_eq!(apps.len(), 1);
        assert!(apps[0].uninstall_string.contains("'Odd''Full'"));
    }
}
