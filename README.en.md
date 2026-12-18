# DeepClean

[中文](README.md) | **English** | [日本語](README.ja.md)

A deep uninstaller and leftover-trace cleaner for Windows, written in Rust (desktop GUI, egui / eframe).

It does not merely run a product's own uninstaller — after uninstalling it scans for and removes everything the product left behind: files, directories, shortcuts, registry keys and values, services, scheduled tasks, prefetch entries and crash reports. By default cleanup is **quarantined and reversible**; a **permanent delete** mode is also available behind a second confirmation.

## Features

- **Installed-software list**: reads HKLM / HKCU (including 32-bit `WOW6432Node`) Uninstall keys and MSI product information; search by name / publisher / version; system components and updates are hidden by default. Each entry shows the software's own icon.
- **Official uninstall**: parses `UninstallString` / `QuietUninstallString`, uses `msiexec /x {GUID}` for MSI; silent uninstall supported; related processes are detected before uninstalling and can be terminated; can wait for background child processes spawned by the uninstaller (click "stop waiting" in the status area to skip at any time).
- **Forced uninstall**: terminates related processes, then runs the uninstaller; if the software registered no uninstall command, it falls back to scan-and-clean mode.
- **Leftover scan (read-only)**:
  - Files and directories: leftovers under the install directory, product-specific folders in `ProgramData` / `AppData` (Roaming, Local, LocalLow), temp files, Prefetch, CrashDumps, WER reports and more;
  - Start-menu and desktop shortcuts (resolves `.lnk` targets and matches product paths);
  - Registry: product-specific keys under `SOFTWARE`, orphaned uninstall entries, `Run` autostart values, file associations / application paths, etc.;
  - Services: matches by service executable path and display name;
  - Scheduled tasks: parses the XML files under `C:\Windows\System32\Tasks` directly.
- **Risk grading**: results are split into low risk (exact match, checked by default) and medium/high risk (weak match, unchecked by default — you must confirm and check them manually); shown with green / orange / red badges.
- **Quarantine cleanup (default)**: every item is backed up to the quarantine folder before being removed from its original location; can be restored at any time from "Quarantine management".
- **Permanent delete**: no backup kept; requires ticking "I understand this cannot be undone" in the confirmation dialog.
- **Cleanup report**: shows the number of successful items, space freed, failure details, items scheduled for delete-on-reboot, and the quarantine backup location.
- **Locked files**: files that cannot be deleted immediately are scheduled for deletion on next reboot via `MoveFileExW(MOVEFILE_DELAY_UNTIL_REBOOT)` and flagged in the report.
- **Quarantine management**: lists each backup with product name, item count, size, timestamp and restorability; supports per-backup restore, permanent deletion of the backup, and opening the folder.
- **UAC elevation**: if not running as administrator, offers to restart elevated (`--no-elevate` skips this).
- **Logging**: writes to `%LOCALAPPDATA%\DeepClean\logs\deepclean.log`; the top bar has a one-click open button.
- **Built-in auto-update**: silently checks GitHub Releases on startup, and the top bar has a manual "Check for updates" button; a new version can be downloaded and applied with an automatic restart.
- **Microsoft Store / UWP apps**: enumerates the current user's Appx packages, uninstalls them via `Remove-AppxPackage`, and scans leftover data under `%LOCALAPPDATA%\Packages`.
- **Multi-user leftover scan**: when running elevated, other users' AppData folders are scanned too; those items are unchecked by default.
- **Post-clean verification**: after a clean, an automatic re-scan reports either "no leftovers" or the remaining item count.

## Build

Requires Windows and a Rust toolchain (stable, edition 2024).

```powershell
cargo build --release
```

The resulting executable is `target\release\deepclean.exe` (a release build is a GUI-subsystem binary, so no console window appears).

Debug run (with console):

```powershell
cargo run
```

Run unit tests:

```powershell
cargo test
```

## How to use

1. Pick the software to uninstall in the left list; the right panel shows publisher, version, install date, size, install directory, uninstall command and registry keys.
2. Click "Uninstall" to call the official uninstaller (optionally "silent uninstall"); a leftover scan runs automatically when it finishes.
3. Review the scan results: grouped into "directory / file / shortcut / registry key / registry value / service / scheduled task", with low-risk exact matches checked by default.
4. Click "Quarantine and clean selected" to back up and then remove (recommended), or "Permanently delete selected…" with the second confirmation.
5. To roll back, open "Quarantine management" from the top bar, pick the backup and click "Restore".

## Command-line debug mode

The release build also accepts read-only CLI arguments (it attaches to the parent console):

```text
DeepClean.exe --version                  Show version
DeepClean.exe --help                     Show help
DeepClean.exe --list [--all]             List installed software (--all includes system components and updates)
DeepClean.exe --scan <keyword|app-id> [--json]
                                         Read-only scan of leftovers for the given software
```

Examples:

```powershell
.\target\release\deepclean.exe --list
.\target\release\deepclean.exe --scan "7-Zip"
.\target\release\deepclean.exe --scan "7-Zip" --json
```

## Safety design

- **Protected paths**: `util::is_protected_path` refuses to delete critical system paths and folders (such as `Windows`, `System32`, the root of `Program Files`, `Users`, `Desktop`, the root of `ProgramData`); both scanning and cleaning filter through it.
- **Protected registry keys**: `util::is_protected_registry` forbids deleting registry roots and critical container keys (`SOFTWARE`, `Classes`, `CurrentVersion`, the `Run` key itself, etc.); only product-specific subkeys or values underneath may be cleaned.
- **Quarantine first**: by default every item is copied / exported into the quarantine folder and verified, `manifest.json` is written, and only then is the original removed; any failure is recorded in the report and manifest.
- **Permanent delete needs confirmation**: the confirm button stays disabled until the "cannot be undone" box is ticked.
- **Quarantine path validation**: permanently deleting a backup only allows subdirectories of `%LOCALAPPDATA%\DeepClean\Quarantine`.
- **Crash-safe background work**: uninstall, scan, clean and restore all run on background threads wrapped in `catch_unwind`, and pass results back to the UI through a channel.

## Quarantine layout

Location: `%LOCALAPPDATA%\DeepClean\Quarantine\<timestamp>_<app name>\`

```text
<timestamp>_<app name>\
├─ manifest.json          Backup manifest (app info, original and backup locations of each item, raw registry bytes, etc.)
├─ files\                 File / directory copies
├─ registry\*.reg         Exported registry keys (reg.exe export)
└─ tasks\*.xml            Scheduled-task XML backups
```

Restore walks the manifest item by item: files and directories are copied back to their original locations, registry values are written back as raw bytes (`RegValueBackup`), registry keys are re-imported with `reg.exe import`, services are restored by importing their registry export, and scheduled tasks are recreated via `schtasks /create /xml` (falling back to copying the XML back into the tasks folder). If everything is restored the backup folder is removed; if any item failed, the backup is kept so you can try again.

## Known limitations

- Windows only.
- How well silent uninstall works depends on each uninstaller; some show their own UI or require manual steps — DeepClean waits for the main process to exit, and you can skip waiting from the status area.
- Leftover matching is heuristic (product name, install directory, publisher, executable names, registry key names); medium/high-risk items may be false positives — check the path before ticking them.
- Registry cleaning goes through winreg directly; when running as the current user, cleaning HKLM, Program Files, system services and scheduled tasks may fail for lack of privilege — run as administrator.
- Delete-on-reboot relies on Windows' PendingFileRenameOperations mechanism and takes effect after a reboot; a locked directory may be only partially removed, so rescan after rebooting to confirm.
- Some UWP / Microsoft Store apps, driver software and system components uninstall differently and are not fully supported.
- MSI products are uninstalled with `msiexec /x {GUID}`; if the product also needs its install cache maintained, prefer the system "Apps & features" page.
- Quarantine backups consume disk space; delete them from "Quarantine management" once you are sure you no longer need them.

## Project structure

```text
src/
├─ main.rs          Entry point, UAC elevation, CLI debug mode
├─ app.rs           GUI (egui / eframe)
├─ apps.rs          Installed-software enumeration
├─ uninstall.rs     Uninstall-command parsing, related-process lookup, waiting for the uninstaller
├─ scan/            Leftover scanning
│  ├─ mod.rs        Matcher and scan entry point
│  ├─ files.rs      Files, directories, shortcuts, Prefetch, crash reports
│  ├─ registry.rs   Registry keys and values
│  ├─ services.rs   Services
│  └─ tasks.rs      Scheduled-task XML
├─ clean.rs         Quarantine / permanent cleanup execution
├─ quarantine.rs    Quarantine manifest, restore and deletion
├─ reg.rs           Registry read/write wrapper (literal paths)
├─ model.rs         Data structures
├─ util.rs          Path helpers, protection checks, formatting
├─ winutil.rs       Windows API wrappers (UAC, message boxes, delete-on-reboot, etc.)
├─ log.rs           Logging
└─ update.rs        Built-in auto-update (check / download / self-replace & restart)
```

## Sponsor

If DeepClean helped you, feel free to buy the author a coffee. Any amount is appreciated.

<p align="center">
  <img src="assets/sponsor/alipay.png" alt="Alipay sponsor QR" width="210">
  <img src="assets/sponsor/wechat.png" alt="WeChat sponsor QR" width="210">
</p>

## License

This project is released under the [PolyForm Noncommercial License 1.0.0](LICENSE):

- Personal use, study, modification and any noncommercial purpose are allowed;
- Commercial use is prohibited (including using it for business operations inside a company);

For commercial licensing, please contact the author.
