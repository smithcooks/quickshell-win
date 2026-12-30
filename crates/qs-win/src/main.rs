//! Native Windows 10 desktop shell & IPC CLI (`qs-win`).

#![allow(clippy::too_many_arguments)]

mod host;
mod hotkeys;
mod tray;

use qs_core::ipc::{all_ipc_commands, IpcRequest};
use qs_services::ipc_server::send_ipc;
use std::process::ExitCode;
use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

#[derive(Debug, Clone)]
enum CliMode {
    Daemon,
    IpcCall(IpcRequest),
    IpcShow,
    LockPreview(String),
    RenderPreviews(String),
    Help,
    Version,
}

fn parse_cli<I, S>(args: I) -> Result<CliMode, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    if raw.len() <= 1 {
        return Ok(CliMode::Daemon);
    }
    match raw[1].as_str() {
        "--help" | "-h" | "help" => Ok(CliMode::Help),
        "--version" | "-V" => Ok(CliMode::Version),
        "daemon" => Ok(CliMode::Daemon),
        "lock-preview" => {
            let theme = raw.get(2).cloned().unwrap_or_else(|| "arcade".to_string());
            Ok(CliMode::LockPreview(theme))
        }
        "render-previews" => {
            let dir = raw
                .get(2)
                .ok_or_else(|| "Missing <out_dir>. Usage: qs-win render-previews <out_dir>".to_string())?
                .clone();
            Ok(CliMode::RenderPreviews(dir))
        }
        "ipc" => {
            let sub = raw.get(2).map(|s| s.as_str()).unwrap_or("");
            match sub {
                "show" | "list" => Ok(CliMode::IpcShow),
                "call" => {
                    let target = raw
                        .get(3)
                        .ok_or_else(|| "Missing <target>. Usage: qs-win ipc call <target> <fn> [args...]".to_string())?
                        .clone();
                    let func = raw
                        .get(4)
                        .ok_or_else(|| "Missing <fn>. Usage: qs-win ipc call <target> <fn> [args...]".to_string())?
                        .clone();
                    let rest = raw[5..].to_vec();
                    Ok(CliMode::IpcCall(IpcRequest {
                        target,
                        func,
                        args: rest,
                    }))
                }
                _ => Err("Unknown ipc subcommand. Use `qs-win ipc show` or `qs-win ipc call <target> <fn> [args...]`".into()),
            }
        }
        other => Err(format!("Unknown command `{other}`. Run `qs-win --help` for usage.")),
    }
}

fn print_help() {
    println!(
        "quickshell-win v{} ({})

USAGE:
  qs-win                              Start desktop shell daemon (default)
  qs-win daemon                       Start desktop shell daemon
  qs-win ipc show                     List all supported IPC targets & functions
  qs-win ipc call <target> <fn> [...] Call running daemon over Named Pipe
  qs-win lock-preview [theme]         Preview a lockscreen theme safely
  qs-win render-previews <dir>        Render verification PNG snapshots of key UI surfaces
  qs-win --version                    Print version & backend info
  qs-win --help                       Show this help message",
        qs_core::crate_version(),
        qs_render::render_backend()
    );
}

fn main() -> ExitCode {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let mode = match parse_cli(std::env::args()) {
        Ok(m) => m,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };

    match mode {
        CliMode::Help => {
            print_help();
            ExitCode::SUCCESS
        }
        CliMode::Version => {
            println!(
                "quickshell-win v{} ({})",
                qs_core::crate_version(),
                qs_render::render_backend()
            );
            ExitCode::SUCCESS
        }
        CliMode::IpcShow => {
            for spec in all_ipc_commands() {
                let args_sig = if spec.arg_types.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", spec.arg_types.join(", "))
                };
                println!(
                    "{:<18} {:<18} {:<12} {}",
                    spec.target, spec.func, args_sig, spec.description
                );
            }
            ExitCode::SUCCESS
        }
        CliMode::IpcCall(req) => match send_ipc(&req) {
            Ok(resp) if resp.ok => {
                if !resp.output.is_empty() {
                    println!("{}", resp.output);
                }
                ExitCode::SUCCESS
            }
            Ok(resp) => {
                eprintln!(
                    "{}",
                    resp.error.unwrap_or_else(|| "IPC call returned error".into())
                );
                ExitCode::from(1)
            }
            Err(e) => {
                eprintln!("IPC error (is `qs-win` daemon running?): {e}");
                ExitCode::from(1)
            }
        },
        CliMode::LockPreview(theme) => match host::run_lock_preview(&theme) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("lock-preview error: {e}");
                ExitCode::from(1)
            }
        },
        CliMode::RenderPreviews(dir) => match host::run_render_previews(std::path::Path::new(&dir)) {
            Ok(paths) => {
                for p in paths {
                    println!("{}", p.display());
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("render-previews error: {e}");
                ExitCode::from(1)
            }
        },
        CliMode::Daemon => {
            detach_console_if_standalone();
            match host::run_daemon() {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("daemon error: {e}");
                    ExitCode::from(1)
                }
            }
        }
    }
}

/// Detaches console window when launched directly via Windows Explorer/shortcut (`1` owner process)
/// while keeping PowerShell / cmd terminals attached when invoked interactively from a CLI.
fn detach_console_if_standalone() {
    let mut pids = [0u32; 4];
    let count = unsafe { GetConsoleProcessList(&mut pids) };
    if count <= 1 {
        unsafe {
            let _ = FreeConsole();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_all_modes_accurately() {
        assert!(matches!(parse_cli(["qs-win"]).unwrap(), CliMode::Daemon));
        assert!(matches!(parse_cli(["qs-win", "daemon"]).unwrap(), CliMode::Daemon));
        assert!(matches!(parse_cli(["qs-win", "ipc", "show"]).unwrap(), CliMode::IpcShow));
        match parse_cli(["qs-win", "lock-preview", "cyberpunk"]).unwrap() {
            CliMode::LockPreview(t) => assert_eq!(t, "cyberpunk"),
            other => panic!("unexpected mode {other:?}"),
        }
        match parse_cli(["qs-win", "ipc", "call", "barLayout", "setEdge", "bottom"]).unwrap() {
            CliMode::IpcCall(r) => {
                assert_eq!(r.target, "barLayout");
                assert_eq!(r.func, "setEdge");
                assert_eq!(r.args, vec!["bottom"]);
            }
            other => panic!("unexpected mode {other:?}"),
        }
        assert!(parse_cli(["qs-win", "ipc", "call", "onlyTarget"]).is_err());
    }
}
