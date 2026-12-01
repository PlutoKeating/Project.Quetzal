#![forbid(unsafe_code)]
//! 独立的 Windows ProcessContainer 辅助进程。内核只通过它的命令行协议调用，
//! 不把 mxc-sdk 的传递依赖带进盲微内核闭包。

#[cfg(windows)]
use quetzalcoatl_sandbox::{WindowsAccessDisposition, WindowsSandboxPlan};

#[cfg(windows)]
fn quote_windows_arg(value: &str) -> String {
    if !value.is_empty() && !value.contains([' ', '\t', '"']) {
        return value.to_owned();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            slashes += 1;
        } else if ch == '"' {
            out.push_str(&"\\".repeat(slashes * 2 + 1));
            out.push('"');
            slashes = 0;
        } else {
            out.push_str(&"\\".repeat(slashes));
            out.push(ch);
            slashes = 0;
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

#[cfg(windows)]
fn run(plan: WindowsSandboxPlan) -> Result<i32, String> {
    use mxc_sdk::v1::{
        self, Containment, FilesystemPolicy, NetworkAction, NetworkEgressPolicy, NetworkPolicy,
        RunOptions, SpawnExtendedOptions, SpawnStdio, UiPolicy, WaitResult,
    };
    let mut readwrite = Vec::new();
    let mut readonly = Vec::new();
    let mut denied = Vec::new();
    for entry in &plan.acl_entries {
        let path = entry.path.to_string_lossy().into_owned();
        match entry.access {
            WindowsAccessDisposition::AllowReadWrite => readwrite.push(path),
            WindowsAccessDisposition::AllowReadExecute => readonly.push(path),
            WindowsAccessDisposition::DenyWrite | WindowsAccessDisposition::DenyAll => {
                denied.push(path)
            }
        }
    }
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let request = v1::ContainerRequest {
        command: std::iter::once(quote_windows_arg(&plan.program))
            .chain(plan.args.iter().map(|arg| quote_windows_arg(arg)))
            .collect::<Vec<_>>()
            .join(" "),
        filesystem: Some(FilesystemPolicy {
            readwrite_paths: readwrite,
            readonly_paths: readonly,
            denied_paths: denied,
            clear_policy_on_exit: Some(true),
        }),
        network: Some(NetworkPolicy {
            egress: Some(NetworkEgressPolicy {
                default: Some(NetworkAction::Allow),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ui: Some(UiPolicy::default()),
        timeout_ms: None,
        containment: Containment::Process,
        container_name: None,
        working_directory: Some(cwd.to_string_lossy().into_owned()),
        environment: None,
        inherit_default_environment: Some(true),
    };
    let inherit = std::env::args().any(|arg| arg == "--inherit");
    let outcome = if inherit {
        let mut options = SpawnExtendedOptions::default();
        options.stdio = SpawnStdio::Inherit;
        let mut process =
            v1::spawn_with_extended_options(request, options).map_err(|e| e.to_string())?;
        process.wait().map_err(|e| e.to_string())?
    } else {
        let output = v1::run(request, RunOptions::default()).map_err(|e| e.to_string())?;
        use std::io::Write as _;
        std::io::stdout()
            .write_all(&output.stdout)
            .map_err(|e| e.to_string())?;
        std::io::stderr()
            .write_all(&output.stderr)
            .map_err(|e| e.to_string())?;
        output.outcome
    };
    Ok(match outcome {
        WaitResult::Exited(code) => code,
        WaitResult::TimedOut => 124,
    })
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(index) = args.iter().position(|arg| arg == "--plan-json") else {
        eprintln!("缺少 --plan-json");
        std::process::exit(2);
    };
    let Some(raw) = args.get(index + 1) else {
        eprintln!("--plan-json 缺少内容");
        std::process::exit(2);
    };
    let plan = match serde_json::from_str::<WindowsSandboxPlan>(raw) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("计划 JSON 不合法: {error}");
            std::process::exit(2);
        }
    };
    match run(plan) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("mxc-sdk ProcessContainer 失败: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("quetzalcoatl-sandbox-mxc 只在 Windows 上运行");
}
