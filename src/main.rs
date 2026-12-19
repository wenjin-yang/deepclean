#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod apps;
mod clean;
mod diskclean;
mod elevate;
mod icons;
mod log;
mod model;
mod quarantine;
mod reg;
mod scan;
mod sha256;
mod snapshot;
mod space;
mod storeapps;
mod ui;
mod uninstall;
mod update;
mod util;
mod winutil;

use std::process::ExitCode;

fn main() -> ExitCode {
    log::init();
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("PANIC: {info}");
        log::write(&msg);
        winutil::error_box(&format!(
            "DeepClean 遇到未预期的错误：\n{info}\n\n详细信息已写入日志：\n{}",
            log::log_path().display()
        ));
    }));

    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        winutil::attach_parent_console();
    }

    // 命令行调试/脚本模式
    if let Some(cmd) = args.first() {
        match cmd.as_str() {
            "--version" | "-V" => {
                println!("DeepClean {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--list" => {
                cli_list(args.iter().any(|a| a == "--all"));
                return ExitCode::SUCCESS;
            }
            "--scan" => return cli_scan(&args),
            "--check-update" => return cli_check_update(),
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }

    // 非管理员：自绘深色对话框提示（可选提权重启 / 普通权限继续 / 退出）
    if !args.iter().any(|a| a == "--no-elevate") && !winutil::is_admin() {
        match elevate::run_prompt() {
            elevate::Choice::Elevate => {
                if winutil::relaunch_elevated() {
                    return ExitCode::SUCCESS;
                }
                log::write("提权重启失败，以普通权限继续运行");
            }
            elevate::Choice::Continue => {
                log::write("用户选择以普通权限继续运行");
            }
            elevate::Choice::Cancel => return ExitCode::SUCCESS,
        }
    }

    if let Err(e) = app::run() {
        log::write(&format!("启动界面失败: {e}"));
        winutil::error_box(&format!("DeepClean 启动失败：\n{e}"));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn print_help() {
    println!(
        "DeepClean {} - Windows 深度卸载与残留清理\n\n\
         用法:\n  \
           DeepClean.exe                 启动图形界面\n  \
           DeepClean.exe --list [--all]  列出已安装软件（--all 含系统组件/更新）\n  \
           DeepClean.exe --scan <关键词> [--json]\n  \
                                         扫描指定软件的残留（只读，不执行清理）\n  \
           DeepClean.exe --check-update  检查 GitHub 上是否有新版本\n  \
           DeepClean.exe --version       显示版本\n\n\
         图形界面说明:\n  \
           1. 左侧选择软件 → 点击「卸载软件」运行官方卸载程序\n  \
           2. 卸载完成后自动扫描文件、注册表、服务、计划任务、快捷方式等残留\n  \
           3. 确认勾选后「隔离并清理」：备份到隔离区，可随时还原\n  \
           4. 也可选择「永久删除」（不可恢复）\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn cli_check_update() -> ExitCode {
    println!("当前版本: {}", env!("CARGO_PKG_VERSION"));
    match update::check_latest() {
        Ok(Some(rel)) => {
            println!(
                "发现新版本: {}（{}，发布于 {}）",
                rel.tag,
                util::format_size(rel.size),
                if rel.published_at.is_empty() {
                    "-"
                } else {
                    rel.published_at.get(..10).unwrap_or(&rel.published_at)
                }
            );
            println!("下载地址: {}", rel.url);
            ExitCode::SUCCESS
        }
        Ok(None) => {
            println!("已是最新版本。");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("检查更新失败: {e}");
            ExitCode::from(1)
        }
    }
}

fn cli_list(all: bool) {
    let apps = apps::list();
    let mut n = 0usize;
    for a in &apps {
        if !all && (a.system_component || a.is_update) {
            continue;
        }
        n += 1;
        println!(
            "{:<44} {:<16} {:<26} {:>10}  {}",
            util::truncate(&a.name, 43),
            util::truncate(&a.version, 15),
            util::truncate(&a.publisher, 25),
            a.size_text(),
            a.install_date
        );
    }
    println!("\n共 {n} 项（加 --all 显示系统组件/更新）");
}

fn cli_scan(args: &[String]) -> ExitCode {
    let query = args.get(1).cloned().unwrap_or_default();
    if query.is_empty() || query.starts_with("--") {
        eprintln!("用法: DeepClean.exe --scan <软件名称关键词|软件ID> [--json]");
        return ExitCode::from(2);
    }
    let json = args.iter().any(|a| a == "--json");
    let apps = apps::list();
    let found = apps
        .iter()
        .find(|a| a.id == query)
        .or_else(|| {
            apps.iter()
                .find(|a| a.name.to_lowercase().contains(&query.to_lowercase()))
        });
    let Some(app) = found else {
        eprintln!("未找到匹配的软件: {query}");
        return ExitCode::from(1);
    };
    println!("扫描: {} ({})", app.name, app.version);
    let res = scan::scan(app);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&res.items).unwrap_or_else(|_| "[]".to_string())
        );
    } else {
        for it in &res.items {
            println!(
                "[{}] {} · {} · 匹配可信度 {}({}%) · {}  {}",
                if it.checked { "x" } else { " " },
                it.kind.label(),
                it.risk.label(),
                crate::model::confidence_band(it.confidence),
                it.confidence,
                util::format_size(it.size),
                it.display
            );
            if !it.note.is_empty() {
                println!("        {}", it.note);
            }
            if !it.bases.is_empty() {
                println!("        命中依据：{}", it.basis_text());
            }
        }
        for n in &res.notes {
            println!("注: {n}");
        }
        println!(
            "\n共 {} 项残留，默认勾选 {} 项",
            res.items.len(),
            res.items.iter().filter(|i| i.checked).count()
        );
    }
    ExitCode::SUCCESS
}
