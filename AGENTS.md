# AGENTS.md

DeepClean — Windows 深度卸载与残留痕迹清理工具（Rust + egui/eframe，桌面 GUI）。
本文件写给在本仓库中工作的 AI Agent / 贡献者，说明构建方式、代码结构与必须遵守的约定。

## 构建与验证

修改代码后**务必编译**，至少跑一次 `cargo check`，交付前跑完整的 release 构建：

```powershell
cargo check
cargo build --release   # 产物 target\release\deepclean.exe（GUI 子系统，无控制台窗口）
cargo test              # 现有单元测试（reg / scan / update / sha256 等纯逻辑）
cargo clippy --all-targets -- -D warnings   # CI 同样跑，必须 0 警告
cargo run               # 调试运行（带控制台）
```

- CI：`.github/workflows/ci.yml` 在 push / PR 时跑 `cargo test` + `clippy -D warnings`；`.github/workflows/release.yml` 在 `v*` tag 时构建并发布 Release 资产。

- 需要 Windows + Rust stable（edition 2024）。
- 图标资源通过 `build.rs` 调用 `rc.exe` 嵌入 exe。修改 `assets/icons/` 后必须重新编译才会生效。
- 若已有以管理员身份运行的旧 `deepclean.exe` 仍在运行，会锁住 `target\release\deepclean.exe` 导致链接失败；先结束进程，或把旧 exe 改名后重建。

## 目录结构

```text
build.rs              编译时嵌入 assets/deepclean.rc 与图标
assets/icons/         应用图标（deepclean.ico + deepclean_64/128/256.png/.rgba）
src/main.rs           入口：日志、panic 钩子、命令行模式、UAC 提权、启动 GUI
src/app/mod.rs         App 状态机、后台事件处理、eframe 入口（mod 入口，子模块：views/dialogs/widgets/qa）
src/app/views.rs       主界面页面（顶栏、搜索框、列表、详情页、欢迎页、扫描区）
src/app/dialogs.rs     弹窗（隔离区、扫描结果、更新、确认对话框、清理报告）
src/app/widgets.rs     小组件与自绘行（列表行、步骤卡片、代码块、残留行等）
src/app/qa.rs          QA 截图辅助与假数据
src/ui.rs             调色板、字体、滚动条/控件样式、绘图辅助（图标绘制、按钮、徽章、卡片）
src/icons.rs          从注册表 DisplayIcon / 安装目录 exe 提取软件图标并缓存为 egui 纹理
src/apps.rs           Uninstall 注册表项枚举与 InstalledApp 构建
src/model.rs          核心数据类型（InstalledApp、Leftover、风险等级等）
src/reg.rs            注册表读写封装
src/scan/             残留扫描（文件、快捷方式、注册表、服务、计划任务……只读）
src/clean.rs          清理执行（隔离备份 / 永久删除 / 重启后删除）
src/diskclean.rs      C 盘清理：临时文件 / 浏览器缓存 / Windows 更新残留的只读扫描与永久删除
src/space.rs          磁盘空间分析：枚举固定磁盘、多线程统计目录占用与树图数据（只读；盘符根扫描缓存于 %LOCALAPPDATA%\DeepClean\cache\space）
src/quarantine.rs     隔离区备份与还原、manifest.json
src/uninstall.rs      卸载命令构建（UninstallString / QuietUninstallString / msiexec）
src/util.rs           路径、大小、日期格式化等通用工具
src/winutil.rs        Windows API 封装（UAC、消息框、DWM 材质背景等）
src/elevate.rs        启动时的提权提示窗口（自绘深色 Fluent 对话框）
src/log.rs            日志（%LOCALAPPDATA%\DeepClean\logs\deepclean.log）
src/update.rs         应用自身更新：查询 GitHub Releases、下载并自我替换重启
src/sha256.rs         极简 SHA-256（仅用于校验自动更新下载的 exe）
src/storeapps.rs      Microsoft Store / UWP 应用枚举（PowerShell Get-AppxPackage）
```

## 自动更新与发版

- 更新源：`https://api.github.com/repos/wenjin-yang/deepclean/releases/latest`（公开仓库，无需 token）。
- 网络请求走系统自带的 `curl.exe`（`util::command_hidden` 隐藏控制台），**不要为此引入 HTTP 依赖**；JSON 用已有的 `serde_json` 解析。
- 启动时静默检查一次（QA 截图模式下不联网）；顶栏有「检查更新」/「更新 x.y.z」按钮。发现新版 → 弹窗展示更新说明 →「下载并更新」→「立即重启并更新」。
- 自我替换：`update::apply_and_restart` 在临时目录生成 PowerShell 脚本（等当前进程退出 → 循环 `Copy-Item` 覆盖 exe → `Start-Process` 重启 → 写 `apply-result.txt`），主程序随即 `ViewportCommand::Close`。下次启动读 `apply-result.txt` 给出成功/失败提示。
- 更新临时目录：`std::env::temp_dir()\deepclean-update`（运行时解析，不要写死路径）。
- **发布流程**：`Cargo.toml` 改版本号 + 提交 → `git tag vX.Y.Z && git push origin vX.Y.Z`；`.github/workflows/release.yml` 会自动 `cargo build --release` 并把 `deepclean-vX.Y.Z.exe` 挂到同名 Release（应用内更新按 `deepclean-<tag>.exe` 优先匹配资产）。

## 命令行模式

- `DeepClean.exe --list [--all]`：列出已安装软件（`--all` 含系统组件/更新）
- `DeepClean.exe --scan <关键词> [--json]`：只读扫描指定软件的残留
- `DeepClean.exe --version` / `--help`
- `DeepClean.exe --check-update`：查询 GitHub 上是否有新版本（不下载）
- `--no-elevate`：跳过管理员权限提示
- 非空参数时会自动附加到父控制台，便于脚本/调试使用。

## 界面约定（重要）

界面的整体基调是**Windows 11 Fluent / WinUI 深色原生风格**：中性深灰分层 + 蓝色系统强调色，平面卡片、1px 细描边、4~8px 小圆角，整体带**毛玻璃透明感**（模拟 Argus）。新增 UI 时遵循：

- 窗口开启透明视口（`.with_transparent(true)` + `clear_color` 返回全透明），首帧通过 `winutil::apply_backdrop(hwnd)` 调用 DWM 材质：暗色标题栏 + 圆角 + Acrylic（`DWMSBT_TRANSIENTWINDOW`，失败回退 Mica `DWMSBT_MAINWINDOW`，旧系统再回退 `SetWindowCompositionAttribute`）。两个窗口（`app.rs` 主页、`elevate.rs` 提权对话框）都要走这条路径。
- 调色板集中在 `src/ui.rs` 顶部，**全部是预乘 alpha 的半透明表面色**（用 `Color32::from_rgba_unmultiplied_const`）：`BG_MAIN` rgba(18,18,24,164)、`BG_SIDEBAR` rgba(16,16,22,132)、`BG_TOP` rgba(22,22,28,140)、`CARD` 白 20、`CARD_ALT` 白 11、`INPUT_BG` 白 24、`BORDER` 白 30、`BORDER_STRONG` 白 54、`SURFACE`（弹窗/对话框）rgba(34,34,42,250)、`ACCENT` 96,205,255、`ON_ACCENT` 强调填充上的深色文字。`ui::alpha` / `ui::mix` 在非预乘空间计算并保留透明度，不要再改回 `Color32::from_rgb`（会把透明层变黑）。
- `paint_glow` / `paint_top_highlight` / `paint_vgradient` / `paint_hgradient` 多为保留函数名但已中性化（纯色或无操作），不要恢复发光、渐变、高光效果；`SHADOW_CARD` 为无投影。
- 圆角约定：卡片/行/控件 4~6px，对话框/窗口 8px，不要再用 12~16px 大圆角。
- 字体：西文优先 Segoe UI（粗体 Segoe UI Bold），中文回退微软雅黑；**按钮标签用常规字重**（`FontId::proportional`），用粗体会显得发扁。
- 语义色只用于语义本身：`RED`（危险/错误/高风险）、`ORANGE`（警告/中风险）、`GREEN`（安全/成功/低风险）。其余一律走 `ACCENT` / 灰阶；不要给卡片/行加彩色底色（Win11 平面分层）。
- 主按钮（`ButtonKind::Primary`）用强调蓝填充 + 深色文字；普通按钮为半透明白色蒙版 + 细描边。
- 对话框不使用彩色装饰条或彩色边框，仅使用中性描边，语义色保留在图标与警示文字上。
- 卡片、行、列表项目统一用细描边 / 小圆角；不要给容器加多层嵌套卡片。
- 滚动区域通过 `ScrollStyle`（浮动滚动条 + `floating_allocated_width = 16.0`）预留右侧槽位；不要把滚动条改回贴边重叠模式。
- 布局需在常见窗口尺寸下一屏展示关键内容（欢迎页禁止出现纵向滚动）。
- 主窗口默认尺寸保持紧凑：`1024×660`（最小 `960×620`），定义在 `src/app/mod.rs` 的 `run()` 中；不要为了放更多内容而把默认/最小尺寸调大，布局应自适应小窗口。
- 软件图标在列表/详情中按 `34.0` / `64.0` 逻辑像素请求，`icons::IconCache::get` 会按 `pixels_per_point` 向上取整到物理像素再提取，保证高分屏清晰；修改时不要退回固定尺寸提取。

### 应用图标资源

- 图标设计为**深灰圆角方块（细描边 + 竖向微渐变）+ 碎纸机图形**：浅灰纸张（带两道淡色文字线）送入浅灰机身，下方是几条长短不一、带切段细缝的强调蓝碎纸条（风格参照 Argus 图标的深灰圆角方块 + 单色点缀）。
- `assets/icons/` 内需同步维护：`deepclean.ico`（16/24/32/48/64/128/256）、`deepclean_{64,128,256}.png` 与对应 `.rgba`（`include_bytes!` 直接嵌入）。
- 修改图标后重新 `cargo build --release`，并检查任务栏/窗口图标与欢迎页 Logo。

### QA 截图模式

在应用内留有隐藏的 QA 截图路径：设置环境变量 `DEEPCLEAN_QA_SHOT=<输出目录>` 后启动 `target\debug\deepclean.exe --no-elevate`，程序会依次切换界面阶段并保存 BMP 截图（欢迎页、详情、扫描中段、各类对话框、隔离区、清理报告等），用于人工/自动核对界面。该分支改动时保持 `self.qa` 逻辑可用；截图目录使用系统临时目录，不要写死路径。

## 代码约定

- 界面文案、注释使用简体中文；代码标识符使用英文。
- 不引入新依赖前先确认确有必要；`windows-sys` 已启用 `Win32_Foundation`、`Win32_UI_Shell`、`Win32_UI_WindowsAndMessaging`、`Win32_Graphics_Gdi`、`Win32_Storage_FileSystem`、`Win32_System_Threading`、`Win32_System_Console` 等 feature，新增 API 时在 `Cargo.toml` 对应追加 feature。
- 临时文件遵循“运行时解析系统临时目录（`std::env::temp_dir()`）+ 项目子目录 + 用后清理”，禁止硬编码 `/tmp` 或 `C:\Temp`。
- 安全约束：扫描必须保持只读；清理必须默认走隔离备份，永久删除必须经二次确认（确认勾选框）；系统关键路径与注册表容器必须保持受保护，不得放宽。C 盘清理功能只处理 `diskclean::is_trusted_root` 白名单内的缓存/临时目录（`%TEMP%`、`Windows\Temp`、`Windows\Prefetch`、WER/CrashDumps、浏览器 Cache、`SoftwareDistribution\Download`、DeliveryOptimization、`Windows.old` 等），删除前仍会逐项校验 `util::is_protected_path`；不得放宽白名单。
- 提交前确认 `git status` 干净、`cargo build --release` 通过，提交信息使用 `<type>(scope): summary`（如 `fix(ui): reserve scrollbar gutter`），改完后推送到 `origin main`。

## Git

- 远端：`https://github.com/wenjin-yang/deepclean`（私有仓库），主分支 `main`。
- 提交信息规范：`feat:`、`fix:`、`docs:`、`refactor:`、`chore:` 等前缀。
