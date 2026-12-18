# DeepClean

**中文** | [English](README.en.md) | [日本語](README.ja.md)

用 Rust 编写的 Windows 深度卸载与残留痕迹清理工具（桌面图形界面，egui / eframe）。

它不仅能调用软件自带的官方卸载程序，还会在卸载后扫描并清理软件遗留的文件、目录、快捷方式、注册表项/值、服务、计划任务、Prefetch、崩溃报告等痕迹。默认采用**隔离备份、可恢复**的清理方式，也提供需要二次确认的**永久删除**。

## 功能

- **已安装软件列表**：读取 HKLM / HKCU（含 32 位 `WOW6432Node`）的 Uninstall 注册表项，以及 MSI 产品信息；支持按名称 / 发布者 / 版本搜索，默认隐藏系统组件与更新。
- **官方卸载**：解析 `UninstallString` / `QuietUninstallString`，MSI 使用 `msiexec /x {GUID}`；支持静默卸载；卸载前自动检测并可结束相关进程；可等待卸载器派生的后台子进程结束（状态栏可点击「不再等待」随时跳过）。
- **强制卸载**：先结束相关进程再运行卸载程序；若软件未登记卸载命令，则直接转为扫描清理模式。
- **残留扫描（只读）**：
  - 文件与目录：安装目录残留、`ProgramData` / `AppData`（Roaming、Local、LocalLow）中的软件专属目录、临时文件、Prefetch、CrashDumps、WER 错误报告等；
  - 开始菜单与桌面快捷方式（解析 `.lnk` 目标并匹配软件路径）；
  - 注册表：`SOFTWARE` 下的软件专属键、卸载项残留、`Run` 启动项值、文件关联 / 应用路径等；
  - 服务：读取服务可执行文件路径与显示名称进行匹配；
  - 计划任务：直接解析 `C:\Windows\System32\Tasks` 下的 XML。
- **风险分级**：扫描结果分为低风险（精确匹配，默认勾选）与中/高风险（弱匹配，默认不勾选，需用户确认后手动勾选），界面以绿 / 橙 / 红徽章标示。
- **隔离清理（默认）**：所有项目先备份到隔离区，再从原位置移除；可随时在「隔离区管理」中还原。
- **永久删除**：不保留备份，需在确认对话框中勾选「我已知晓此操作不可恢复」后才可执行。
- **清理报告**：展示成功项数、释放空间、失败明细、待重启删除项以及隔离备份位置。
- **锁定文件处理**：无法立即删除的文件通过 `MoveFileExW(MOVEFILE_DELAY_UNTIL_REBOOT)` 安排在下次重启后删除，并在报告中标注。
- **隔离区管理**：列出每次备份的软件名、项数、大小、时间与可还原状态，支持逐份还原、永久删除备份、打开目录。
- **UAC 提权**：启动时若当前不是管理员，会提示以管理员身份启动（`--no-elevate` 可跳过）。
- **日志**：写入 `%LOCALAPPDATA%\DeepClean\logs\deepclean.log`，界面顶部栏可一键打开。
- **应用内自动更新**：启动时静默检查 GitHub Releases，顶栏也可手动「检查更新」；发现新版本可一键下载并自动替换重启。
- **Microsoft Store / UWP 应用**：枚举当前用户的 Appx 包，支持卸载并扫描 `%LOCALAPPDATA%\Packages` 下的残留数据。
- **多用户残留扫描**：以管理员运行时额外扫描其他用户的 AppData 目录，相关项默认不勾选。
- **清理后复查**：清理完成自动重新扫描，提示「未发现残留」或仍有 N 项残留。

## 构建

需要 Windows 与 Rust 工具链（stable，edition 2024）。

```powershell
cargo build --release
```

生成的可执行文件为 `target\release\deepclean.exe`（release 构建为 GUI 子系统，不弹出控制台窗口）。

调试运行（带控制台）：

```powershell
cargo run
```

运行单元测试：

```powershell
cargo test
```

## 使用说明

1. 在左侧列表中选择要卸载的软件，右侧显示发布者、版本、安装日期、占用空间、安装目录、卸载命令与注册表项。
2. 点击「卸载软件」调用官方卸载程序（可勾选「静默卸载」）；卸载结束后默认自动扫描残留。
3. 查看扫描结果：按「目录 / 文件 / 快捷方式 / 注册表项 / 注册表值 / 服务 / 计划任务」分组，默认勾选低风险精确匹配项。
4. 点击「隔离并清理所选」先备份再移除（推荐）；或点击「永久删除所选…」并完成二次确认。
5. 如需恢复，打开底部「隔离区管理」选择对应备份点击「还原」。

## 命令行调试模式

发布版同样支持只读的命令行参数（自动附加到父控制台）：

```text
DeepClean.exe --version                  显示版本
DeepClean.exe --help                     显示帮助
DeepClean.exe --list [--all]             列出已安装软件（--all 包含系统组件与更新）
DeepClean.exe --scan <关键词|软件ID> [--json]
                                         只读扫描指定软件的残留
```

示例：

```powershell
.\target\release\deepclean.exe --list
.\target\release\deepclean.exe --scan "7-Zip"
.\target\release\deepclean.exe --scan "7-Zip" --json
```

## 安全设计

- **关键路径保护**：`util::is_protected_path` 拒绝删除系统关键路径与关键目录（如 `Windows`、`System32`、`Program Files` 根目录、`Users`、`Desktop`、`ProgramData` 根目录等）；扫描与清理两处都会过滤。
- **关键注册表保护**：`util::is_protected_registry` 禁止删除注册表根键与关键容器键（如 `SOFTWARE`、`Classes`、`CurrentVersion`、`Run` 键本身等），只允许清理其下的软件专属子项或值。
- **隔离优先**：默认清理会先把每个项目复制 / 导出到隔离区并校验，写入 `manifest.json` 后再移除原项目；任何一步失败都会记录在清理报告与清单中。
- **永久删除需确认**：必须勾选不可恢复确认框才能点击确认按钮。
- **隔离区路径校验**：永久删除隔离备份时只允许操作 `%LOCALAPPDATA%\DeepClean\Quarantine` 下的子目录。
- **后台任务防崩溃**：卸载、扫描、清理、还原均在后台线程执行，并用 `catch_unwind` 捕获 panic，通过通道把结果安全回传到界面。

## 隔离区结构

位置：`%LOCALAPPDATA%\DeepClean\Quarantine\<时间戳>_<软件名>\`

```text
<时间戳>_<软件名>\
├─ manifest.json          备份清单（应用信息、每个项目的原始位置、备份位置、注册表值原始数据等）
├─ files\                 文件 / 目录副本
├─ registry\*.reg         注册表项导出（reg.exe export）
└─ tasks\*.xml            计划任务 XML 备份
```

还原时按清单逐项恢复：文件与目录复制回原位置，注册表值直接写回原始字节（`RegValueBackup`），注册表项通过 `reg.exe import` 导入，服务通过导入其注册表导出恢复注册信息，计划任务通过 `schtasks /create /xml` 重新创建（失败时回退为把 XML 复制回任务目录）。全部还原成功后自动移除该备份目录；存在失败项时备份保留，便于再次尝试。

## 已知局限

- 仅支持 Windows。
- 卸载程序支持静默参数的程度因软件而异；部分卸载器会自行弹出界面或要求手动操作，此时程序会等待其主进程退出，必要时可在状态栏点击「不再等待」。
- 残留匹配基于软件名称、安装目录、发布者、可执行文件名、注册表键名等启发式规则；中/高风险项可能误报，请勾选前确认路径。
- 注册表清理通过 winreg 直接操作；以当前用户权限运行时，HKLM、Program Files、系统服务、计划任务等清理可能因权限不足而失败，建议以管理员身份运行。
- 锁定文件与目录的重启后删除依赖 Windows 的 PendingFileRenameOperations 机制，需重启后生效；被占用的目录可能只删除了部分内容，重启后再次扫描可确认。
- 某些 UWP / Microsoft Store 应用、驱动类软件与系统组件的卸载方式不同，不在完全支持范围内。
- MSI 产品码采用 `msiexec /x {GUID}` 卸载；若软件同时需要维护安装缓存，请优先使用系统「应用和功能」。
- 隔离备份会占用磁盘空间，确认不再需要后可在「隔离区管理」中永久删除。

## 项目结构

```text
src/
├─ main.rs          程序入口、UAC 提权、命令行调试模式
├─ app.rs           图形界面（egui / eframe）
├─ apps.rs          已安装软件枚举
├─ uninstall.rs     卸载命令解析、相关进程查找与等待卸载完成
├─ scan/            残留扫描
│  ├─ mod.rs        匹配器与扫描入口
│  ├─ files.rs      文件、目录、快捷方式、Prefetch、崩溃报告
│  ├─ registry.rs   注册表项与值
│  ├─ services.rs   服务
│  └─ tasks.rs      计划任务 XML
├─ clean.rs         隔离 / 永久清理执行
├─ quarantine.rs    隔离区清单、还原与删除
├─ reg.rs           注册表读写封装（字面路径）
├─ model.rs         数据结构
├─ util.rs          路径工具、保护判断、格式化
├─ winutil.rs       Windows API 封装（UAC、消息框、重启后删除等）
├─ log.rs           日志
└─ update.rs        应用内自动更新（查询 / 下载 / 自我替换重启）
```

## 赞赏

如果 DeepClean 帮到了你，欢迎请作者喝杯咖啡。金额随意，感谢支持。

<p align="center">
  <img src="assets/sponsor/alipay.png" alt="支付宝赞赏码" width="210">
  <img src="assets/sponsor/wechat.png" alt="微信赞赏码" width="210">
</p>

## 许可证

本项目基于 [PolyForm Noncommercial License 1.0.0](LICENSE) 开源：

- 允许个人使用、学习、修改及非商业场景下的任何用途；
- 禁止商业用途（包括在公司内部用于经营业务）；

如需商业授权，请联系作者。
