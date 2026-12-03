#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! `qz` — Quetzalcoatl 唯一简写终端命令行入口（自动本地 IPC 薄客户端切换，杜绝 `SQLITE_BUSY`）。

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use quetzalcoatl_daemon::host_connect::{
    ClaudeCodeTarget, StatusLineOutcome, connect_claude_code, disconnect_claude_code,
    doctor_claude_code,
};
use quetzalcoatl_daemon::host_hook::{HOST_CLAUDE_CODE, run_hook, run_status_line};
use quetzalcoatl_daemon::local_ipc::GroupSenderWire;
use quetzalcoatl_daemon::{
    DaemonConfig, DaemonFabricConfig, DelegateRunRequest, FabricLoginRequest, IpcClient,
    IpcRequest, IpcResponse, QuetzalcoatlDaemon, export_offline_or_via_ipc,
    import_v1_offline_or_via_ipc, resolve_quetzalcoatl_home, restore_offline,
};
use quetzalcoatl_group::floor_control::{Mention, MentionKind};
use quetzalcoatl_harness::{
    CodingAgentKind, DiscoveryConfig, discover_coding_agents, discover_coding_agents_patiently,
};
use quetzalcoatl_kernel::CleanRoomVerifierDag;
use quetzalcoatl_sandbox::SandboxCommand;
use quetzalcoatl_spine::ZipExportOptions;
use quetzalcoatl_types::{AgentId, DeviceId, QuetzalcoatlError, Result};

const VERSION_BANNER: &str = concat!("qz (GleanIt CLI) ", env!("CARGO_PKG_VERSION"));

const USAGE_TEXT: &str = "\
Usage:
  qz <COMMAND> [OPTIONS]

Commands:
  up          Start local quetzalcoatld daemon and wait until it is ready
  install     Register an unpacked runtime (internal: used by the dsh bootstrap);
              writes install/receipt.json and, on Windows, the logon task
  connect     Attach to the hosts on this machine (Claude Code, Codex, OpenCode, DeepSeek Harness);
              --undo detaches cleanly; --profile <p> picks the dsh profile (default web)
  doctor      Check, host by host, that his core, memories and signals get through
  down        Gracefully shut down running quetzalcoatld
  open        Open the local governance surface (prints the URL when no desktop is available)
  status      Show daemon, sovereign spine, heart and fabric status
  agents      Discover installed Coding Agents (<10ms parallel probe)
  delegate    Hand one task to a local coding agent in an isolated worktree; verified in the clean room
  export      Export readable Markdown + Spine ZIP; with a passphrase it also carries a recovery bundle
  import      Restore an export into an empty home (asks for the export passphrase)
  approve     List what waits for your decision; approve <id> applies it, --deny drops it
  recovery-code  Create (or replace) the emergency code that recovers him when every device is lost
  recover     On a new machine, bring him back with the emergency code and your login PIN
  bring       Bring in notes, host rule files, chat exports and character cards as memories;
              --undo <batch> takes a batch back out; --watch <dir> keeps a notes folder flowing in
  reflect     Have him look back on recent sessions now (normally runs by itself while you are away);
              --quiet stops him from bringing things up first, --speak-first turns it back on;
              --explore sends him out to read about something he got curious about (read-only);
              --quiet-hours 23-8 keeps both out of those hours (off to clear)
  import-v1   Idempotently migrate legacy V1 soul repo and SQLite sessions
  login       Sign in to the official Hub (or --hub <url>); the first sign-in registers this agent
  pair        Quantum-safe X-Wing device pairing (start | join | approve | revoke)
  nodes       List fabric peers, path kind, Router holder and witness_epoch
  group       openmls 群组：create | invite | join | leave | list | send | members | revoke-steward
  channel     七大通道族：list | enable <name> | disable <name> | status | send <name> --text <...>
  sayit       SayIt: connect (personal token) | pull | disconnect
  jellit      Local behavior connection: connect | pull | reauthorize | status | disconnect | check-deletion
              --agent-id UUID; after connect also --connection-id UUID. Optional --history on connect.
  webhook     零知识 Webhook 入站：pull [--limit N] | status | register | rotate
  domain      五大首发领域包：list | show <id> | use <id>
              本版本仅完成领域包的声明、校验与切换审计；
              实机执行（紧急告警、引用强制、答案拦截）随 Runner 接入生效

Host entry points (invoked by the attached host, not by people):
  hook        Host hook entry: reads the host event on stdin, never blocks the host
  mcp         Host tool channel (MCP over stdio)
  statusline  One line for the host status bar
";

fn locate_quetzalcoatld_binary() -> PathBuf {
    if let Some(env_bin) = std::env::var_os("QUETZALCOATL_DAEMON_BIN")
        && !env_bin.is_empty()
    {
        return PathBuf::from(env_bin);
    }
    if let Ok(curr) = std::env::current_exe()
        && let Some(dir) = curr.parent()
    {
        let name = if cfg!(windows) {
            "quetzalcoatld.exe"
        } else {
            "quetzalcoatld"
        };
        let sibling = dir.join(name);
        if sibling.is_file() {
            return sibling;
        }
        if let Some(parent_dir) = dir.parent() {
            let parent_sibling = parent_dir.join(name);
            if parent_sibling.is_file() {
                return parent_sibling;
            }
        }
    }
    PathBuf::from("quetzalcoatld")
}

/// `qz up` 等守护进程就绪的上限。
const UP_READY_TIMEOUT: Duration = Duration::from_secs(30);

fn run_up(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut foreground = false;
    let mut upstream_url: Option<String> = None;
    let mut fabric_hub: Option<String> = None;
    let mut fabric_ca_file: Option<PathBuf> = None;
    let mut fabric_relay_url: Option<String> = None;
    let mut fabric_qad_port: Option<u16> = None;
    let mut fabric_mdns: Option<bool> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--foreground" => foreground = true,
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--upstream-url" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--upstream-url 缺少参数"),
                })?;
                upstream_url = Some(v.clone());
            }
            "--fabric-hub" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--fabric-hub 缺少 URL 参数"),
                })?;
                fabric_hub = Some(v.clone());
            }
            "--fabric-ca-file" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--fabric-ca-file 缺少路径参数"),
                })?;
                fabric_ca_file = Some(PathBuf::from(v));
            }
            "--fabric-relay-url" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--fabric-relay-url 缺少 URL 参数"),
                })?;
                fabric_relay_url = Some(v.clone());
            }
            "--fabric-qad-port" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--fabric-qad-port 缺少端口参数"),
                })?;
                fabric_qad_port =
                    Some(
                        v.parse::<u16>()
                            .map_err(|e| QuetzalcoatlError::StorageError {
                                detail: format!("非法 --fabric-qad-port: {e}"),
                            })?,
                    );
            }
            "--fabric-mdns" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--fabric-mdns 缺省 0|1 参数"),
                })?;
                fabric_mdns = Some(!matches!(v.trim(), "0" | "false" | "off"));
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz up 未知参数: {other}"),
                });
            }
        }
        i += 1;
    }

    let qz_home = resolve_quetzalcoatl_home(home);
    if let Some(client) = IpcClient::connect_from_home(&qz_home)?
        && let Ok(IpcResponse::Status(st)) = client.call(&IpcRequest::Status)
    {
        println!(
            "quetzalcoatld already online (pid={}, agent={}, ipc={})",
            st.pid, st.agent_id, st.ipc_http_addr
        );
        println!("打开你的宿主，他在了。还没接上的话执行 `qz connect`；治理面用 `qz open`。");
        return Ok(());
    }

    let explicit_fabric = fabric_hub.map(|hub| DaemonFabricConfig {
        relay_url: fabric_relay_url.clone().unwrap_or_else(|| hub.clone()),
        hub_url: hub,
        hub_ca_file: fabric_ca_file.clone(),
        qad_port: fabric_qad_port.unwrap_or(7842),
        enable_mdns: fabric_mdns.unwrap_or(true),
        enable_direct_objects: std::env::var("QUETZALCOATL_DIRECT_OBJECTS").as_deref()
            == Ok("local-acceptance"),
        tick_interval_ms: 5_000,
    });

    if foreground {
        let mut cfg = DaemonConfig::new(qz_home);
        if let Some(u) = upstream_url {
            cfg.upstream_endpoints.anthropic_base_url = u.clone();
            cfg.upstream_endpoints.openai_base_url = u.clone();
            cfg.upstream_endpoints.codex_chatgpt_base_url = u.clone();
            cfg.upstream_endpoints.gemini_base_url = u;
        }
        if let Some(f) = explicit_fabric {
            cfg.fabric = Some(f);
        }
        let mut handle = QuetzalcoatlDaemon::start(cfg)?;
        println!(
            "quetzalcoatld foreground ready (ipc={})",
            handle.runtime_info().ipc_http_addr
        );
        handle.wait_until_stopped();
        return Ok(());
    }

    // 安装器装好了管这个家目录的用户服务时，交给服务去起：自己另起一个不归服务管的进程，
    // 升级后服务起的新版本拿不到锁，机器上就一直跑着旧版本。
    if upstream_url.is_none()
        && explicit_fabric.is_none()
        && let Some(how) = start_user_service(&qz_home)
    {
        let deadline = Instant::now() + UP_READY_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(client) = IpcClient::connect_from_home(&qz_home)?
                && let Ok(IpcResponse::Status(st)) = client.call(&IpcRequest::Status)
            {
                println!(
                    "quetzalcoatld ready via {how} (pid={}, agent={}, ipc={})",
                    st.pid, st.agent_id, st.ipc_http_addr
                );
                println!(
                    "打开你的宿主，他在了。还没接上的话执行 `qz connect`；治理面用 `qz open`。"
                );
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        return Err(QuetzalcoatlError::StorageError {
            detail: format!(
                "{how} 已启动，但 {} 秒内守护进程没有就绪；查看：{}",
                UP_READY_TIMEOUT.as_secs(),
                if cfg!(target_os = "macos") {
                    "launchctl print gui/$(id -u)/beer.plutokeating.quetzalcoatl"
                } else {
                    "journalctl --user -u quetzalcoatld"
                }
            ),
        });
    }

    let run_dir = qz_home.join("run");
    fs::create_dir_all(&run_dir).map_err(|e| QuetzalcoatlError::StorageError {
        detail: format!("创建 run 目录失败: {e}"),
    })?;
    let log_file_path = run_dir.join("daemon.log");
    let stdout_log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file_path)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("打开 daemon.log 失败: {e}"),
        })?;
    let stderr_log = stdout_log
        .try_clone()
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("克隆 daemon.log 句柄失败: {e}"),
        })?;

    let daemon_bin = locate_quetzalcoatld_binary();
    let mut cmd = Command::new(&daemon_bin);
    cmd.arg("--home")
        .arg(&qz_home)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_log))
        .stderr(Stdio::from(stderr_log));
    if let Some(u) = upstream_url {
        cmd.arg("--upstream-url").arg(u);
    }
    if let Some(f) = &explicit_fabric {
        cmd.arg("--fabric-hub").arg(&f.hub_url);
        cmd.arg("--fabric-relay-url").arg(&f.relay_url);
        cmd.arg("--fabric-qad-port").arg(f.qad_port.to_string());
        if let Some(ca) = &f.hub_ca_file {
            cmd.arg("--fabric-ca-file").arg(ca);
        }
        cmd.arg("--fabric-mdns")
            .arg(if f.enable_mdns { "1" } else { "0" });
    }

    let mut child = cmd.spawn().map_err(|e| QuetzalcoatlError::StorageError {
        detail: format!(
            "启动后台 quetzalcoatld 失败 ({}): {e}",
            daemon_bin.display()
        ),
    })?;

    // 接了 Hub 的守护进程要先起组网节点、连上中继才开本地接口，真实网络上要好几秒。
    let deadline = Instant::now() + UP_READY_TIMEOUT;
    while Instant::now() < deadline {
        if let Some(client) = IpcClient::connect_from_home(&qz_home)?
            && let Ok(IpcResponse::Status(st)) = client.call(&IpcRequest::Status)
        {
            println!(
                "quetzalcoatld ready (pid={}, agent={}, ipc={})",
                st.pid, st.agent_id, st.ipc_http_addr
            );
            println!("打开你的宿主，他在了。还没接上的话执行 `qz connect`；治理面用 `qz open`。");
            return Ok(());
        }
        if let Ok(Some(exit_status)) = child.try_wait() {
            let log_tail = fs::read_to_string(&log_file_path).unwrap_or_default();
            return Err(QuetzalcoatlError::StorageError {
                detail: format!("quetzalcoatld 启动后意外退出 (status={exit_status}): {log_tail}"),
            });
        }
        thread::sleep(Duration::from_millis(25));
    }

    Err(QuetzalcoatlError::StorageError {
        detail: format!(
            "等待 quetzalcoatld 就绪超时 ({}s)；日志在 {}",
            UP_READY_TIMEOUT.as_secs(),
            log_file_path.display()
        ),
    })
}

/// 安装器写下的 systemd 单元里管的是不是这个家目录。
fn systemd_unit_manages(unit: &str, qz_home: &Path) -> bool {
    let want = format!("Environment=QUETZALCOATL_HOME={}", qz_home.display());
    unit.lines().any(|line| line.trim() == want)
}

/// 安装器写下的 launchd 用户代理里管的是不是这个家目录。
fn launchd_plist_manages(plist: &str, qz_home: &Path) -> bool {
    let want = format!(
        "<key>QUETZALCOATL_HOME</key><string>{}</string>",
        qz_home.display()
    );
    plist.contains(&want)
}

const LAUNCHD_LABEL: &str = "beer.plutokeating.quetzalcoatl";

/// 有管这个家目录的用户服务就让服务起守护进程，返回用的是哪一个；没有或起不来时返回 `None`。
fn start_user_service(qz_home: &Path) -> Option<&'static str> {
    if std::env::var("QZ_NO_USER_SERVICE").ok().as_deref() == Some("1") {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    if cfg!(target_os = "linux") {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from);
        let unit = fs::read_to_string(config.join("systemd/user/quetzalcoatld.service")).ok()?;
        if !systemd_unit_manages(&unit, qz_home) {
            return None;
        }
        let started = Command::new("systemctl")
            .args(["--user", "start", "quetzalcoatld.service"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        return started.then_some("systemd user service");
    }
    if cfg!(target_os = "macos") {
        let plist_path = home.join(format!("Library/LaunchAgents/{LAUNCHD_LABEL}.plist"));
        let plist = fs::read_to_string(&plist_path).ok()?;
        if !launchd_plist_manages(&plist, qz_home) {
            return None;
        }
        let uid = Command::new("id").arg("-u").output().ok()?;
        let uid = String::from_utf8_lossy(&uid.stdout).trim().to_owned();
        let target = format!("gui/{uid}/{LAUNCHD_LABEL}");
        let quiet = |args: &[&str]| {
            Command::new("launchctl")
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        // 没加载过就先加载（RunAtLoad 会顺带起来），已加载就踢一下。
        let started =
            quiet(&["kickstart", &target]) || quiet(&["load", &plist_path.to_string_lossy()]);
        return started.then_some("launchd agent");
    }
    None
}

fn console_url(addr: std::net::SocketAddr) -> String {
    format!("http://{addr}/")
}

/// 安装包把治理面的静态资源放在可执行文件旁的 `web/`；源码构建（`target/debug`）默认没有。
/// 只用于在打印治理面地址时给出诚实的说明，绝不阻断。
fn bundled_surface_available() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("web").join("index.html")))
        .is_some_and(|index| index.is_file())
}

/// 是否存在可用图形会话；无桌面（SSH/容器/CI）时只打印 URL，绝不尝试拉起浏览器。
fn desktop_session_available() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    } else {
        true
    }
}

/// 返回平台默认浏览器启动器；`QZ_NO_BROWSER=1` 强制只打印 URL（测试与无头环境）。
fn browser_opener() -> Option<(&'static str, &'static [&'static str])> {
    if std::env::var("QZ_NO_BROWSER").ok().as_deref() == Some("1") || !desktop_session_available() {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        Some(("xdg-open", &[]))
    }
    #[cfg(target_os = "macos")]
    {
        Some(("open", &[]))
    }
    #[cfg(target_os = "windows")]
    {
        Some(("cmd", &["/C", "start", ""]))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

fn run_open(args: &[String]) -> Result<()> {
    let home = parse_optional_home(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let client =
        IpcClient::connect_from_home(&qz_home)?.ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: String::from("quetzalcoatld 尚未启动，请先运行 `qz up`"),
        })?;
    match client.call(&IpcRequest::Status)? {
        IpcResponse::Status(st) => {
            let url = console_url(st.ipc_http_addr);
            if let Some((program, leading)) = browser_opener() {
                // 浏览器启动器会继承并长期持有父进程的标准流：不重定向的话，
                // `qz open | tail`、CI 日志采集或脚本调用都会被挂住（实测可挂 5 分钟以上）。
                let spawned = Command::new(program)
                    .args(leading)
                    .arg(&url)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                match spawned {
                    Ok(mut child) => {
                        // 启动器可能长时间驻留（例如已运行的浏览器把 URL 转交后退出）；后台线程负责回收，避免僵尸进程。
                        let _ = std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                        println!("opened {url}");
                        return Ok(());
                    }
                    Err(e) => {
                        eprintln!("note: could not launch the browser ({e}); the URL is below")
                    }
                }
            }
            if !bundled_surface_available() {
                eprintln!(
                    "note: this build carries no bundled governance surface assets (installed releases do); the page will not load"
                );
            }
            println!("{url}");
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn run_down(args: &[String]) -> Result<()> {
    let home = parse_optional_home(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let Some(client) = IpcClient::connect_from_home(&qz_home)? else {
        println!("quetzalcoatld already stopped");
        return Ok(());
    };
    let _ = client.call(&IpcRequest::Shutdown)?;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if IpcClient::connect_from_home(&qz_home)?.is_none()
            && !qz_home.join("run/daemon.json").exists()
        {
            println!("quetzalcoatld stopped");
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    println!("quetzalcoatld shutdown signaled");
    Ok(())
}

fn run_status(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    if let Some(client) = IpcClient::connect_from_home(&qz_home)? {
        match client.call(&IpcRequest::Status)? {
            IpcResponse::Status(st) => {
                if json_mode {
                    let s = serde_json::to_string_pretty(&*st).map_err(|e| {
                        QuetzalcoatlError::SerializationError {
                            detail: e.to_string(),
                        }
                    })?;
                    println!("{s}");
                } else {
                    println!(
                        "online: true\npid: {}\nagent_id: {}\ndevice_id: {}\nepoch: {}\nruns: {}\nverifier_runs: {}\nspine_events: {}",
                        st.pid,
                        st.agent_id,
                        st.device_id,
                        st.epoch,
                        st.total_runs,
                        st.total_verifier_runs,
                        st.spine_events_count
                    );
                    print_fabric_status_text(&st.fabric);
                    print_channel_health_text(&st.channels);
                }
                return Ok(());
            }
            IpcResponse::Error { detail, .. } => {
                return Err(QuetzalcoatlError::StorageError { detail });
            }
            _ => {}
        }
    }

    if json_mode {
        println!("{{\"online\":false}}");
    } else {
        println!("online: false");
    }
    Ok(())
}

fn print_fabric_status_text(fabric: &quetzalcoatl_daemon::FabricStatus) {
    if !fabric.enabled {
        println!("fabric: disabled");
        if fabric.lease.starts_with("registry_") {
            println!("metadata_lease: {}", fabric.lease);
        }
        return;
    }
    let hub = fabric.hub_url.as_deref().unwrap_or("(unknown)");
    let lease = match (fabric.lease.as_str(), fabric.witness_epoch) {
        ("witnessed", Some(epoch)) => format!("Witnessed(epoch={epoch})"),
        ("witnessed", None) => String::from("Witnessed"),
        (other, _) => String::from(other),
    };
    println!("fabric: enabled");
    println!("fabric_hub: {hub}");
    println!("fabric_logged_in: {}", fabric.logged_in);
    println!("fabric_peers: {}", fabric.peer_count);
    println!("fabric_lease: {lease}");
    println!("fabric_last_sync_cursor: {}", fabric.last_sync_cursor);
}

fn parse_flag_value<'a>(args: &'a [String], idx: &mut usize, flag: &str) -> Result<&'a String> {
    *idx += 1;
    args.get(*idx)
        .ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: format!("{flag} 缺少参数"),
        })
}

fn parse_pair_code(code: &str) -> Result<(String, String)> {
    let trimmed = code.trim();
    let split = trimmed.split_once('.').or_else(|| trimmed.split_once(':'));
    match split {
        Some((pairing_id, short_code))
            if !pairing_id.trim().is_empty() && !short_code.trim().is_empty() =>
        {
            Ok((
                String::from(pairing_id.trim()),
                String::from(short_code.trim()),
            ))
        }
        _ => Err(QuetzalcoatlError::CredentialRejected {
            detail: String::from(
                "配对码格式应为 `<pairing_id>.<short_code>`（直接复制 `qz pair start` 输出的 pair_code）",
            ),
        }),
    }
}

fn require_daemon(qz_home: &Path) -> Result<IpcClient> {
    IpcClient::connect_from_home(qz_home)?.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("quetzalcoatld 尚未启动，请先运行 `qz up`"),
    })
}

fn expect_fabric_hub(client: &IpcClient, hub_flag: Option<&String>) -> Result<()> {
    let Some(expected) = hub_flag else {
        return Ok(());
    };
    let status = client.call(&IpcRequest::Status)?;
    match status {
        IpcResponse::Status(st) => match st.fabric.hub_url.as_deref() {
            Some(actual)
                if actual.trim_end_matches('/') == expected.trim().trim_end_matches('/') =>
            {
                Ok(())
            }
            Some(actual) => Err(QuetzalcoatlError::StorageError {
                detail: format!(
                    "守护进程绑定的 Hub 为 `{actual}`，与 --hub `{expected}` 不一致；请用 `qz up --fabric-hub` 重启"
                ),
            }),
            None => Err(QuetzalcoatlError::PermissionDenied {
                detail: format!(
                    "fabric 未启用，忽略的 --hub `{expected}`；请用 QUETZALCOATL_FABRIC_HUB_URL 或 `qz up --fabric-hub {expected}` 启动"
                ),
            }),
        },
        IpcResponse::Error { detail, .. } => Err(QuetzalcoatlError::StorageError { detail }),
        _ => Err(QuetzalcoatlError::StorageError {
            detail: String::from("无法读取守护进程状态"),
        }),
    }
}

fn run_login(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut hub_url: Option<String> = None;
    let mut token: Option<String> = None;
    let mut ca_file: Option<PathBuf> = None;
    let mut pin: Option<String> = None;
    let mut agent: Option<AgentId> = None;
    let mut device: Option<DeviceId> = None;
    let mut json_mode = false;
    let mut pin_from_stdin = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--pin-stdin" => pin_from_stdin = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--hub" => hub_url = Some(parse_flag_value(args, &mut i, "--hub")?.clone()),
            "--token" => token = Some(parse_flag_value(args, &mut i, "--token")?.clone()),
            "--ca-file" => {
                ca_file = Some(PathBuf::from(parse_flag_value(args, &mut i, "--ca-file")?))
            }
            "--pin" => pin = Some(parse_flag_value(args, &mut i, "--pin")?.clone()),
            "--agent" => {
                let raw = parse_flag_value(args, &mut i, "--agent")?;
                agent = Some(raw.parse::<AgentId>().map_err(|e| {
                    QuetzalcoatlError::SerializationError {
                        detail: format!("非法 --agent: {e}"),
                    }
                })?);
            }
            "--device" => {
                let raw = parse_flag_value(args, &mut i, "--device")?;
                device = Some(raw.parse::<DeviceId>().map_err(|e| {
                    QuetzalcoatlError::SerializationError {
                        detail: format!("非法 --device: {e}"),
                    }
                })?);
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz login 未知参数: {other}"),
                });
            }
        }
        i += 1;
    }

    // 不给地址就是官方 Hub；QUETZALCOATL_HUB_URL 可以改成自建的。
    let hub = hub_url
        .or_else(|| {
            std::env::var("QUETZALCOATL_HUB_URL")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
        .unwrap_or_else(|| String::from(quetzalcoatl_daemon::OFFICIAL_HUB_URL));
    if token.is_none() && pin.is_none() {
        pin = Some(read_passphrase(
            pin_from_stdin,
            "登录口令（第一次登录这台 Hub 时即设定）: ",
        )?);
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    let mut client = require_daemon(&qz_home)?;
    // 第一次在这台 Hub 注册要用根私钥：它封存着时，在终端里问一次口令（不是终端就不问）。
    let passphrase = if root_key_sealed(&qz_home) && !pin_from_stdin {
        use std::io::IsTerminal;
        if std::io::stdin().is_terminal() {
            Some(read_passphrase(
                false,
                "口令（根密钥用它锁着；第一次注册这台 Hub 时要用）: ",
            )?)
        } else {
            None
        }
    } else {
        None
    };
    let request = IpcRequest::FabricLogin(FabricLoginRequest {
        hub_url: hub.clone(),
        token,
        ca_file,
        pin,
        agent_id: agent,
        device_id: device,
        passphrase,
    });
    let mut resp = client.call(&request)?;
    // 守护进程还没接 Hub：带上这台 Hub 重启它，再登录一次。登录成功后会话落盘，以后启动自动接上。
    if let IpcResponse::Error { detail, .. } = &resp
        && detail.contains("fabric 未启用")
    {
        let me = std::env::current_exe().map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法确定 qz 自身的路径: {e}"),
        })?;
        let home_arg = qz_home.to_string_lossy().into_owned();
        let _ = Command::new(&me)
            .args(["down", "--home", &home_arg])
            .status();
        let up = Command::new(&me)
            .args(["up", "--home", &home_arg, "--fabric-hub", &hub])
            .stdout(Stdio::null())
            .status()
            .map_err(|e| QuetzalcoatlError::StorageError {
                detail: format!("重启守护进程失败: {e}"),
            })?;
        if !up.success() {
            return Err(QuetzalcoatlError::StorageError {
                detail: String::from("带上 Hub 地址重启守护进程失败，看看 qz status。"),
            });
        }
        client = require_daemon(&qz_home)?;
        resp = client.call(&request)?;
    }
    match resp {
        IpcResponse::FabricLogin(res) => {
            if json_mode {
                let s = serde_json::to_string_pretty(&res).map_err(|e| {
                    QuetzalcoatlError::SerializationError {
                        detail: e.to_string(),
                    }
                })?;
                println!("{s}");
            } else {
                println!(
                    "logged in to {} as agent={} device={} (auth={})",
                    res.hub_url, res.agent_id, res.device_id, res.auth_mode
                );
                println!(
                    "lease={} witness_epoch={} peers={}",
                    res.lease, res.witness_epoch, res.peer_count
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn run_pair(args: &[String]) -> Result<()> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(QuetzalcoatlError::StorageError {
            detail: String::from(
                "用法: qz pair <start|join|approve> [--code <pairing_id>.<short_code>]",
            ),
        });
    };
    match sub.as_str() {
        "start" => run_pair_start(rest),
        "join" => run_pair_join(rest),
        "approve" => run_pair_approve(rest),
        "revoke" => run_pair_revoke(rest),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("qz pair 未知子命令: {other}（支持 start / join / approve / revoke）"),
        }),
    }
}

struct PairArgs {
    home: Option<PathBuf>,
    hub: Option<String>,
    code: Option<String>,
    device: Option<DeviceId>,
    json_mode: bool,
    passphrase_stdin: bool,
}

/// 根私钥是否已经用口令封存（看本机的密钥文件，不经守护进程）。
fn root_key_sealed(qz_home: &Path) -> bool {
    fs::read(qz_home.join("identity/keys.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .is_some_and(|keys| keys.get("root_key_sealed").is_some())
}

/// 要用根私钥的命令：根私钥封存着时问口令，否则不问。
fn passphrase_for_root(qz_home: &Path, from_stdin: bool) -> Result<Option<String>> {
    if root_key_sealed(qz_home) {
        read_passphrase(from_stdin, "口令（根密钥用它锁着）: ").map(Some)
    } else {
        Ok(None)
    }
}

fn parse_pair_args(args: &[String], allow_code: bool) -> Result<PairArgs> {
    let mut out = PairArgs {
        home: None,
        hub: None,
        code: None,
        device: None,
        json_mode: false,
        passphrase_stdin: false,
    };
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => out.json_mode = true,
            "--passphrase-stdin" => out.passphrase_stdin = true,
            "--home" => out.home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--hub" => out.hub = Some(parse_flag_value(args, &mut i, "--hub")?.clone()),
            "--code" if allow_code => {
                out.code = Some(parse_flag_value(args, &mut i, "--code")?.clone())
            }
            "--device" => {
                let raw = parse_flag_value(args, &mut i, "--device")?;
                out.device = Some(raw.parse::<DeviceId>().map_err(|e| {
                    QuetzalcoatlError::SerializationError {
                        detail: format!("非法 --device: {e}"),
                    }
                })?);
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz pair 未知参数: {other}"),
                });
            }
        }
        i += 1;
    }
    Ok(out)
}

fn run_pair_start(args: &[String]) -> Result<()> {
    let parsed = parse_pair_args(args, false)?;
    let qz_home = resolve_quetzalcoatl_home(parsed.home);
    let client = require_daemon(&qz_home)?;
    expect_fabric_hub(&client, parsed.hub.as_ref())?;
    match client.call(&IpcRequest::FabricPairStart)? {
        IpcResponse::FabricPairStart(res) => {
            if parsed.json_mode {
                print_json(&*res)?;
            } else {
                println!("pairing_id: {}", res.pairing_id);
                println!("short_code: {}", res.short_code);
                println!("pair_code: {}", res.pair_code);
                println!("expires_at_ms: {}", res.expires_at_ms);
                println!(
                    "xwing_hpke_recipient_bundle: {{\"agent_id\":\"{}\",\"hub_url\":\"{}\",\"pairing_id\":\"{}\",\"short_code\":\"{}\",\"xwing_recipient_public_key_hex\":\"{}\"}}",
                    res.agent_id,
                    res.hub_url,
                    res.pairing_id,
                    res.short_code,
                    res.xwing_recipient_public_key_hex
                );
                println!(
                    "提示：把 `pair_code` 整段交给新设备的 `qz pair join --code <pair_code>`；审批用 `qz pair approve --code <pair_code>`"
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn run_pair_join(args: &[String]) -> Result<()> {
    let parsed = parse_pair_args(args, true)?;
    let code = parsed.code.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("用法: qz pair join --code <pairing_id>.<short_code>"),
    })?;
    let (pairing_id, short_code) = parse_pair_code(&code)?;
    let qz_home = resolve_quetzalcoatl_home(parsed.home);
    // 新设备通常还没接 Hub：带上 Hub 地址（不给就是官方 Hub）重启守护进程。
    let hub = parsed
        .hub
        .clone()
        .or_else(|| {
            std::env::var("QUETZALCOATL_HUB_URL")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
        .unwrap_or_else(|| String::from(quetzalcoatl_daemon::OFFICIAL_HUB_URL));
    let client = ensure_fabric_daemon(&qz_home, &hub)?;
    match client.call(&IpcRequest::FabricPairJoin {
        pairing_id,
        short_code,
    })? {
        IpcResponse::FabricPairJoin(res) => {
            if parsed.json_mode {
                print_json(&res)?;
                return Ok(());
            }
            println!("已发出加入请求。请在已有的那台设备上运行：qz pair approve --code {code}");
            println!("这边会等它确认（最多十分钟）……");
            finish_pairing(&qz_home, &client, &res.pairing_id, &short_code_of(&code))
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

/// 守护进程没有接 Hub 时，带上 Hub 地址重启它；已经接了就原样用。
fn ensure_fabric_daemon(qz_home: &Path, hub: &str) -> Result<IpcClient> {
    let client = require_daemon(qz_home)?;
    if let IpcResponse::Status(status) = client.call(&IpcRequest::Status)?
        && status.fabric.hub_url.is_some()
    {
        return Ok(client);
    }
    let me = std::env::current_exe().map_err(|e| QuetzalcoatlError::StorageError {
        detail: format!("无法确定 qz 自身的路径: {e}"),
    })?;
    let home_arg = qz_home.to_string_lossy().into_owned();
    let _ = Command::new(&me)
        .args(["down", "--home", &home_arg])
        .status();
    let up = Command::new(&me)
        .args(["up", "--home", &home_arg, "--fabric-hub", hub])
        .stdout(Stdio::null())
        .status()
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("重启守护进程失败: {e}"),
        })?;
    if !up.success() {
        return Err(QuetzalcoatlError::StorageError {
            detail: String::from("带上 Hub 地址重启守护进程失败，看看 qz status。"),
        });
    }
    require_daemon(qz_home)
}

fn short_code_of(code: &str) -> String {
    code.split_once('.')
        .map_or_else(String::new, |(_, short)| String::from(short))
}

/// 新设备一侧：等旧设备确认，取回钥匙，然后接管成同一个他并重启守护进程。
fn finish_pairing(
    qz_home: &Path,
    client: &IpcClient,
    pairing_id: &str,
    short_code: &str,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        match client.call(&IpcRequest::FabricPairComplete {
            pairing_id: String::from(pairing_id),
            short_code: String::from(short_code),
        })? {
            IpcResponse::FabricPairComplete { ready: true, .. } => break,
            IpcResponse::FabricPairComplete { ready: false, .. } => {}
            IpcResponse::Error { code, detail } => {
                if !detail.contains("not yet approved") {
                    return Err(map_ipc_error_code(&code, detail));
                }
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("未知的 IPC 响应: {other:?}"),
                });
            }
        }
        if Instant::now() >= deadline {
            return Err(QuetzalcoatlError::StorageError {
                detail: String::from(
                    "十分钟内没有等到旧设备确认。确认之后，在这台设备上重新运行同一条 qz pair join 即可接着完成。",
                ),
            });
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    let me = std::env::current_exe().map_err(|e| QuetzalcoatlError::StorageError {
        detail: format!("无法确定 qz 自身的路径: {e}"),
    })?;
    let home_arg = qz_home.to_string_lossy().into_owned();
    let _ = Command::new(&me)
        .args(["down", "--home", &home_arg])
        .status();
    let agent = quetzalcoatl_daemon::pair_adopt::adopt_paired_identity(qz_home)?;
    let up = Command::new(&me)
        .args(["up", "--home", &home_arg])
        .stdout(Stdio::null())
        .status()
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("重启守护进程失败: {e}"),
        })?;
    if !up.success() {
        return Err(QuetzalcoatlError::StorageError {
            detail: String::from("接管后守护进程没有起来，看看 qz status。"),
        });
    }
    println!("这台设备已经是同一个他了（{agent}）。他的海正在同步过来，打开你的宿主即可。");
    Ok(())
}

fn run_pair_approve(args: &[String]) -> Result<()> {
    let parsed = parse_pair_args(args, true)?;
    let code = parsed.code.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("用法: qz pair approve --code <pairing_id>.<short_code>"),
    })?;
    let (pairing_id, short_code) = parse_pair_code(&code)?;
    let qz_home = resolve_quetzalcoatl_home(parsed.home);
    let client = require_daemon(&qz_home)?;
    expect_fabric_hub(&client, parsed.hub.as_ref())?;
    let passphrase = passphrase_for_root(&qz_home, parsed.passphrase_stdin)?;
    match client.call(&IpcRequest::FabricPairApprove {
        pairing_id,
        short_code,
        passphrase,
    })? {
        IpcResponse::FabricPairApprove(res) => {
            if parsed.json_mode {
                print_json(&*res)?;
            } else {
                println!("pairing_id: {}", res.pairing_id);
                println!("joiner_device_id: {}", res.joiner_device_id);
                println!(
                    "xwing_hpke_ciphertext_bundle: {{\"aad_utf8\":\"{}\",\"nonce_hex\":\"{}\",\"ciphertext_hex\":\"{}\",\"hpke_enc_hex\":\"{}\"}}",
                    res.slot2_aad_utf8,
                    res.slot2_nonce_hex,
                    res.slot2_ciphertext_hex,
                    res.slot2_hpke_enc_hex
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn run_pair_revoke(args: &[String]) -> Result<()> {
    let parsed = parse_pair_args(args, false)?;
    let device = parsed
        .device
        .ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: String::from("用法: qz pair revoke --device <device_id>"),
        })?;
    let qz_home = resolve_quetzalcoatl_home(parsed.home);
    let client = require_daemon(&qz_home)?;
    expect_fabric_hub(&client, parsed.hub.as_ref())?;
    let passphrase = passphrase_for_root(&qz_home, parsed.passphrase_stdin)?;
    match client.call(&IpcRequest::FabricRevokeDevice {
        device_id: device,
        passphrase,
    })? {
        IpcResponse::FabricRevokeDevice(res) => {
            if parsed.json_mode {
                print_json(&res)?;
            } else {
                println!(
                    "revoked device={} (epoch rotated to {})",
                    res.device_id, res.new_epoch
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let s =
        serde_json::to_string_pretty(value).map_err(|e| QuetzalcoatlError::SerializationError {
            detail: e.to_string(),
        })?;
    println!("{s}");
    Ok(())
}

fn run_nodes(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let client = require_daemon(&qz_home)?;
    match client.call(&IpcRequest::FabricNodes)? {
        IpcResponse::FabricNodes(report) => {
            if json_mode {
                print_json(&*report)?;
                return Ok(());
            }
            if !report.enabled {
                println!(
                    "fabric: disabled\nmetadata_lease: {}\nwitness_epoch: {}",
                    report.lease, report.witness_epoch
                );
                return Ok(());
            }
            let hub = report.hub_url.as_deref().unwrap_or("(unknown)");
            let holder = report
                .router_holder
                .map(|d| d.to_string())
                .unwrap_or_else(|| String::from("(none)"));
            println!(
                "fabric: enabled\nhub: {hub}\nrouter_holder: {holder}\nwitness_epoch: {}\nlease: {}\nlast_sync_cursor: {}\npeers: {}",
                report.witness_epoch,
                report.lease,
                report.last_sync_cursor,
                report.peers.len()
            );
            for p in &report.peers {
                let path = if p.path_detail.is_empty() {
                    p.path_kind.clone()
                } else {
                    format!("{}({})", p.path_kind, p.path_detail)
                };
                println!(
                    "  - [{}] {} endpoint={} path={} tags=[{}] harnesses=[{}] {}/{} workers",
                    p.role,
                    p.device_id,
                    p.endpoint_id_hex,
                    path,
                    p.capability_tags.join(","),
                    p.available_harnesses.join(","),
                    p.active_workers,
                    p.max_workers
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn run_agents(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let report = if let Some(client) = IpcClient::connect_from_home(&qz_home)? {
        match client.call(&IpcRequest::Agents)? {
            IpcResponse::Agents(rep) => rep,
            IpcResponse::Error { detail, .. } => {
                return Err(QuetzalcoatlError::StorageError { detail });
            }
            _ => discover_coding_agents(&DiscoveryConfig::default())?,
        }
    } else {
        discover_coding_agents(&DiscoveryConfig::default())?
    };

    if json_mode {
        let s = serde_json::to_string_pretty(&report).map_err(|e| {
            QuetzalcoatlError::SerializationError {
                detail: e.to_string(),
            }
        })?;
        println!("{s}");
    } else {
        println!(
            "Discovered {} Coding Agent(s) in {}us:",
            report.agents.len(),
            report.elapsed_micros
        );
        for a in &report.agents {
            let rec = if a.is_default_recommended {
                " [DEFAULT RECOMMENDED]"
            } else {
                ""
            };
            println!(
                "  - {:?}: {} ({}){}",
                a.kind,
                a.binary_path.display(),
                a.version_banner,
                rec
            );
        }
    }
    Ok(())
}

/// `qz delegate`：把一件要做完的事委派给本机宿主（Coding Agent）。宿主在独立 worktree 里完成，
/// 结果经断网只读洁净室验收后才落回目标仓库。这是无人在场时的入口，不是对话。
fn run_delegate(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut workspace_dir: Option<PathBuf> = None;
    let mut verifier_suite: Option<PathBuf> = None;
    let mut verifier_cmd: Option<String> = None;
    let mut task_parts = Vec::<String>::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--workspace" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--workspace 缺少目录参数"),
                })?;
                workspace_dir = Some(PathBuf::from(v));
            }
            "--verifier-suite" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--verifier-suite 缺少目录参数"),
                })?;
                verifier_suite = Some(PathBuf::from(v));
            }
            "--verifier-cmd" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--verifier-cmd 缺少命令参数"),
                })?;
                verifier_cmd = Some(v.clone());
            }
            other => task_parts.push(String::from(other)),
        }
        i += 1;
    }

    let workspace_dir = workspace_dir.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("qz delegate 需要 --workspace <目标仓库目录>"),
    })?;
    let task = task_parts.join(" ");
    if task.trim().is_empty() {
        return Err(QuetzalcoatlError::StorageError {
            detail: String::from("qz delegate 需要一句任务描述"),
        });
    }

    let qz_home = resolve_quetzalcoatl_home(home);
    let client =
        IpcClient::connect_from_home(&qz_home)?.ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: String::from("quetzalcoatld 尚未启动，请先运行 `qz up`"),
        })?;

    let verifier_dag = match (verifier_suite, verifier_cmd) {
        (Some(suite), Some(cmd_str)) => Some(CleanRoomVerifierDag::single(
            "cli-verifier",
            suite,
            SandboxCommand::shell(cmd_str),
        )),
        _ => None,
    };

    let resp = client.call(&IpcRequest::DelegateRun(DelegateRunRequest {
        task,
        peer_id: None,
        workspace_dir,
        verifier_dag,
        router_attempted_forbidden_tools: Vec::new(),
        hold_for_approval: true,
    }))?;
    match resp {
        IpcResponse::DelegateRun(run) => {
            if json_mode {
                let s = serde_json::to_string_pretty(&*run).map_err(|e| {
                    QuetzalcoatlError::SerializationError {
                        detail: e.to_string(),
                    }
                })?;
                println!("{s}");
            } else {
                println!("{}", run.final_text);
                if let Some(id) = &run.approval_id {
                    println!(
                        "\n验收通过，改了 {} 个文件，还没合进你的目录。合进去：qz approve {id}；不要：qz approve {id} --deny",
                        run.changed_files.len()
                    );
                }
            }
            let _ = io::stdout().flush();
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

/// 宿主入口命令的参数解析：宽松处理，任何情况下都不报错（这些命令不能挡宿主的路）。
fn lenient_home_and_host(args: &[String]) -> (Option<PathBuf>, String) {
    let mut home = None;
    let mut host = String::from(HOST_CLAUDE_CODE);
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => {
                i += 1;
                home = args.get(i).map(PathBuf::from);
            }
            "--host" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    host.clone_from(value);
                }
            }
            _ => {}
        }
        i += 1;
    }
    (home, host)
}

/// 读入宿主写到标准输入的事件；超出上限的部分丢弃。
fn read_host_event() -> String {
    const HOST_EVENT_LIMIT: u64 = 8 * 1024 * 1024;
    let mut input = String::new();
    let _ = io::stdin()
        .lock()
        .take(HOST_EVENT_LIMIT)
        .read_to_string(&mut input);
    input
}

/// `qz hook`：宿主钩子入口。无论发生什么都以成功码退出，也不在标准错误上说话。
fn run_host_hook(args: &[String]) -> Result<()> {
    let (home, host) = lenient_home_and_host(args);
    let qz_home = resolve_quetzalcoatl_home(home);
    let output = run_hook(&qz_home, &host, &read_host_event());
    if !output.is_empty() {
        print!("{output}");
        let _ = io::stdout().flush();
    }
    Ok(())
}

/// `qz statusline`：宿主状态栏的一行。
fn run_host_status_line(args: &[String]) -> Result<()> {
    let (home, host) = lenient_home_and_host(args);
    let qz_home = resolve_quetzalcoatl_home(home);
    let color = std::env::var_os("NO_COLOR").is_none();
    let line = run_status_line(&qz_home, &host, &read_host_event(), color);
    if !line.is_empty() {
        println!("{line}");
        let _ = io::stdout().flush();
    }
    Ok(())
}

/// `qz mcp`：宿主会话里的工具通道（标准输入输出上的 MCP 服务）。
fn run_host_mcp(args: &[String]) -> Result<()> {
    let (home, _) = lenient_home_and_host(args);
    let qz_home = resolve_quetzalcoatl_home(home);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let _ = quetzalcoatl_daemon::host_mcp::serve_stdio(&qz_home, stdin.lock(), stdout.lock());
    Ok(())
}

/// 找到本机的 Claude Code 并拼出接入所需的全部位置；找不到时返回 `None`。
fn locate_claude_code_target(qz_home: &Path) -> Result<Option<ClaudeCodeTarget>> {
    // 这是用户主动执行的命令，不在热路径上：给宿主的版本探测留足时间。
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    let Some(agent) = report
        .agents
        .iter()
        .find(|agent| agent.kind == CodingAgentKind::ClaudeCode)
    else {
        return Ok(None);
    };
    let qz_bin = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法确定 qz 自身的路径: {e}"),
        })?;
    let claude_config_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude")))
        .ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: String::from("无法确定 Claude Code 的配置目录（缺少 HOME）"),
        })?;
    Ok(Some(ClaudeCodeTarget {
        qz_home: qz_home.to_path_buf(),
        qz_bin,
        claude_bin: agent.binary_path.clone(),
        claude_config_dir,
    }))
}

fn locate_codex_target(
    qz_home: &Path,
) -> Result<Option<quetzalcoatl_daemon::host_connect_codex::CodexTarget>> {
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    let Some(agent) = report
        .agents
        .iter()
        .find(|agent| agent.kind == CodingAgentKind::Codex)
    else {
        return Ok(None);
    };
    let qz_bin = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法确定 qz 自身的路径: {e}"),
        })?;
    let Some(codex_home) = quetzalcoatl_daemon::host_connect_codex::codex_home_dir() else {
        return Ok(None);
    };
    Ok(Some(quetzalcoatl_daemon::host_connect_codex::CodexTarget {
        qz_home: qz_home.to_path_buf(),
        qz_bin,
        codex_bin: agent.binary_path.clone(),
        codex_home,
    }))
}

fn locate_opencode_target(
    qz_home: &Path,
) -> Result<Option<quetzalcoatl_daemon::host_connect_opencode::OpenCodeTarget>> {
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    if !report
        .agents
        .iter()
        .any(|agent| agent.kind == CodingAgentKind::OpenCode)
    {
        return Ok(None);
    }
    let qz_bin = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法确定 qz 自身的路径: {e}"),
        })?;
    let Some(config_dir) = quetzalcoatl_daemon::host_connect_opencode::opencode_config_dir() else {
        return Ok(None);
    };
    Ok(Some(
        quetzalcoatl_daemon::host_connect_opencode::OpenCodeTarget {
            qz_home: qz_home.to_path_buf(),
            qz_bin,
            config_dir,
        },
    ))
}

fn locate_dsh_target(
    qz_home: &Path,
    profile: &str,
) -> Result<Option<quetzalcoatl_daemon::host_connect_dsh::DshTarget>> {
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    let Some(agent) = report
        .agents
        .iter()
        .find(|agent| agent.kind == CodingAgentKind::Dsh)
    else {
        return Ok(None);
    };
    let dsh_bin = agent.binary_path.clone();
    let qz_bin = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法确定 qz 自身的路径: {e}"),
        })?;
    let Some(dsh_home) = quetzalcoatl_daemon::host_connect_dsh::dsh_home_dir() else {
        return Ok(None);
    };
    Ok(Some(quetzalcoatl_daemon::host_connect_dsh::DshTarget {
        qz_home: qz_home.to_path_buf(),
        qz_bin,
        dsh_home,
        dsh_bin,
        profile: profile.to_owned(),
    }))
}

/// Velopack 安装器与卸载器在生命周期的几个点调用主程序（见 `velopack` 的 App Hooks 文档）。
#[derive(Debug, PartialEq, Eq)]
enum VelopackHook {
    /// 解包之后、安装结束之前。参数是新版本号。
    Install(String),
    /// 卸载之前。
    Uninstall,
    /// 更新前后的通知；这里没有要做的事。
    Ignored,
}

/// 只认 Velopack 的参数形态；普通子命令返回 `None`，交给常规分发。
fn velopack_hook(args: &[String]) -> Option<VelopackHook> {
    match args.first().map(String::as_str)? {
        "--veloapp-install" => Some(VelopackHook::Install(
            args.get(1).cloned().unwrap_or_default(),
        )),
        "--veloapp-uninstall" => Some(VelopackHook::Uninstall),
        "--veloapp-updated" | "--veloapp-obsolete" => Some(VelopackHook::Ignored),
        _ => None,
    }
}

/// 执行 Velopack 钩子。钩子必须在时限内退出，且不能弹界面，所以：只做登记与接上，
/// 失败只打印，永远以成功码退出——否则安装器会把一次可用的安装当作失败。
fn run_velopack_hook(hook: VelopackHook) -> Result<()> {
    match hook {
        VelopackHook::Ignored => Ok(()),
        VelopackHook::Install(version) => {
            let exe = std::env::current_exe().and_then(fs::canonicalize).ok();
            let exe_dir = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
            // Velopack 装在 `<程序目录>\current\qz.exe`；程序目录是 current 的上一层。
            let runtime_root = exe_dir
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            let daemon = exe_dir
                .as_ref()
                .map(|d| d.join("bin").join("quetzalcoatld.exe"));
            if let (Some(root), Some(daemon)) = (runtime_root, daemon) {
                let mut args = vec![
                    String::from("--runtime-root"),
                    root.to_string_lossy().into_owned(),
                    String::from("--version"),
                    version.clone(),
                    String::from("--entry"),
                    String::from("installer"),
                    String::from("--register"),
                    String::from("--daemon"),
                    daemon.to_string_lossy().into_owned(),
                ];
                let tray = exe_dir
                    .as_ref()
                    .map(|d| {
                        d.join("bin").join(if cfg!(windows) {
                            "quetzalcoatl-tray.exe"
                        } else {
                            "quetzalcoatl-tray"
                        })
                    })
                    .filter(|p| p.is_file());
                if let Some(tray) = tray {
                    args.push(String::from("--tray"));
                    args.push(tray.to_string_lossy().into_owned());
                }
                if let Err(err) = run_install(&args) {
                    eprintln!("登记安装失败：{err}");
                }
            } else {
                eprintln!("无法确定程序目录，跳过登记");
            }
            if let Err(err) = run_connect(&[]) {
                eprintln!("接上宿主失败：{err}");
            }
            // 守护进程不在这里等待就绪；拉起后立刻返回，钩子不能超过 30 秒。
            if let Some(d) = exe_dir.map(|d| d.join("qz.exe")) {
                let _ = d;
            }
            if let Ok(exe) = std::env::current_exe()
                && let Some(dir) = exe.parent()
            {
                let daemon = dir.join(if cfg!(windows) {
                    "quetzalcoatld.exe"
                } else {
                    "quetzalcoatld"
                });
                let _ = std::process::Command::new(daemon)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
            Ok(())
        }
        VelopackHook::Uninstall => {
            #[cfg(windows)]
            {
                for task in ["Quetzalcoatl Daemon", "Quetzalcoatl Tray"] {
                    if let Err(err) = quetzalcoatl_install::remove_logon_task(task) {
                        eprintln!("删除自启任务失败：{err}");
                    }
                }
                let _ = std::process::Command::new("taskkill")
                    .args(["/IM", "quetzalcoatl-tray.exe", "/F"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            if let Err(err) = run_connect(&[String::from("--undo")]) {
                eprintln!("撤下宿主失败：{err}");
            }
            // 数据目录（海）保留；只停止守护进程。
            let _ = run_down(&[]);
            Ok(())
        }
    }
}

#[cfg(test)]
mod velopack_hook_tests {
    use super::{VelopackHook, velopack_hook};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn velopack_install_carries_the_new_version() {
        assert_eq!(
            velopack_hook(&args(&["--veloapp-install", "2.1.3"])),
            Some(VelopackHook::Install(String::from("2.1.3")))
        );
    }

    #[test]
    fn uninstall_and_update_notifications_are_recognised() {
        assert_eq!(
            velopack_hook(&args(&["--veloapp-uninstall", "2.1.3"])),
            Some(VelopackHook::Uninstall)
        );
        assert_eq!(
            velopack_hook(&args(&["--veloapp-updated", "2.1.3"])),
            Some(VelopackHook::Ignored)
        );
        assert_eq!(
            velopack_hook(&args(&["--veloapp-obsolete", "2.1.2"])),
            Some(VelopackHook::Ignored)
        );
    }

    #[test]
    fn ordinary_subcommands_are_not_hooks() {
        assert_eq!(velopack_hook(&args(&["doctor"])), None);
        assert_eq!(velopack_hook(&args(&[])), None);
    }
}

/// `qz install`：把已经解包的完整运行时登记成一次正式安装。
///
/// dsh 首启引导在后台下载并验签完整发布、解包之后调用它。它写入 `install/receipt.json`
/// （含 `qz_bin`），并在 Windows 上登记登录自启。它不下载、不验签——那两步由调用方完成，
/// 避免把信任根分散到两个入口。
fn run_install(args: &[String]) -> Result<()> {
    let mut runtime_root: Option<PathBuf> = None;
    let mut version: Option<String> = None;
    let mut entry = String::from("installer");
    let mut daemon: Option<PathBuf> = None;
    let mut tray: Option<PathBuf> = None;
    let mut register = false;
    let mut home: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--runtime-root" => {
                runtime_root = Some(PathBuf::from(parse_flag_value(
                    args,
                    &mut i,
                    "--runtime-root",
                )?))
            }
            "--version" => version = Some(parse_flag_value(args, &mut i, "--version")?.to_owned()),
            "--entry" => entry = parse_flag_value(args, &mut i, "--entry")?.to_owned(),
            "--daemon" => daemon = Some(PathBuf::from(parse_flag_value(args, &mut i, "--daemon")?)),
            "--tray" => tray = Some(PathBuf::from(parse_flag_value(args, &mut i, "--tray")?)),
            "--register" => register = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz install 不认识参数 `{other}`"),
                });
            }
        }
        i += 1;
    }
    let runtime_root = runtime_root.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("qz install 需要 --runtime-root <目录>"),
    })?;
    let version = version.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("qz install 需要 --version <版本>"),
    })?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let qz_bin = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法确定 qz 自身的路径: {e}"),
        })?;
    let entry = match entry.as_str() {
        "installer" => quetzalcoatl_install::Entry::Installer,
        "dsh-bootstrap" => quetzalcoatl_install::Entry::DshBootstrap,
        "both" => quetzalcoatl_install::Entry::Both,
        other => {
            return Err(QuetzalcoatlError::StorageError {
                detail: format!("未知安装入口 `{other}`"),
            });
        }
    };
    #[allow(unused_mut)]
    let mut daemon_task: Option<String> = None;
    if register {
        let daemon = daemon.ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: String::from("--register 需要 --daemon <quetzalcoatld>"),
        })?;
        #[cfg(windows)]
        {
            let name = String::from("Quetzalcoatl Daemon");
            quetzalcoatl_install::register_logon_task(&name, &daemon, &[]).map_err(|e| {
                QuetzalcoatlError::StorageError {
                    detail: e.to_string(),
                }
            })?;
            daemon_task = Some(name);
            if let Some(tray) = tray.as_deref() {
                quetzalcoatl_install::register_logon_task("Quetzalcoatl Tray", tray, &[]).map_err(
                    |e| QuetzalcoatlError::StorageError {
                        detail: e.to_string(),
                    },
                )?;
            }
        }
        #[cfg(target_os = "linux")]
        {
            let config_home = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .unwrap_or_else(|| qz_home.join(".config"));
            quetzalcoatl_install::install_linux_user_services(
                &config_home,
                &qz_home,
                &daemon,
                tray.as_deref(),
            )
            .map_err(|e| QuetzalcoatlError::StorageError {
                detail: e.to_string(),
            })?;
        }
        #[cfg(all(not(windows), not(target_os = "linux")))]
        {
            let _ = daemon;
            let _ = tray;
        }
    }
    let receipt = quetzalcoatl_install::Receipt {
        version,
        entry,
        install_root: runtime_root,
        data_root: qz_home.clone(),
        daemon_task,
        dsh_profile: std::env::var("QUETZALCOATL_DSH_PROFILE").ok(),
        qz_bin: Some(qz_bin),
        installed_at: chrono::Utc::now().to_rfc3339(),
    };
    quetzalcoatl_install::write_receipt(&qz_home.join("install").join("receipt.json"), &receipt)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: e.to_string(),
        })?;
    println!("已登记安装：{}", receipt.version);
    // 启动失败必须让调用方失败；dsh 引导据此只写 failed，绝不假装 ready。
    // 保留调用方给的 home，不能在这里退回默认家目录。
    run_up(&[
        String::from("--home"),
        qz_home.to_string_lossy().into_owned(),
    ])?;
    if let Some(tray) = tray {
        // Linux 的托盘由刚启用的 systemd 用户服务启动；这里只负责 Windows。
        if cfg!(windows) && tray.is_file() {
            let mut command = Command::new(tray);
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                command.creation_flags(0x0800_0000);
            }
            let _ = command.spawn();
        }
    }
    Ok(())
}

/// `qz connect`：把他接进本机已有的宿主。`--undo` 撤下。
fn run_connect(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut undo = false;
    let mut profile = std::env::var("QUETZALCOATL_DSH_PROFILE")
        .unwrap_or_else(|_| String::from(quetzalcoatl_daemon::host_connect_dsh::DEFAULT_PROFILE));
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--undo" => undo = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--profile" => profile = parse_flag_value(args, &mut i, "--profile")?.to_owned(),
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!(
                        "qz connect 不认识参数 `{other}`（可用：--undo、--home <目录>、--profile <dsh profile>）"
                    ),
                });
            }
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    let claude = locate_claude_code_target(&qz_home)?;
    let codex = locate_codex_target(&qz_home)?;
    let opencode = locate_opencode_target(&qz_home)?;
    let dsh = locate_dsh_target(&qz_home, &profile)?;
    if claude.is_none() && codex.is_none() && opencode.is_none() && dsh.is_none() {
        return Err(QuetzalcoatlError::StorageError {
            detail: String::from(
                "本机没有找到 Claude Code、Codex、OpenCode 或 DeepSeek Harness。装好并登录其中一个之后，再执行 `qz connect`。",
            ),
        });
    }

    if undo {
        if let Some(target) = &claude {
            disconnect_claude_code(target)?;
            println!("已从 Claude Code 撤下。它的配置里不再有 GleanIt 的任何东西。");
        }
        if let Some(target) = &codex {
            quetzalcoatl_daemon::host_connect_codex::disconnect_codex(target)?;
            println!("已从 Codex 撤下。");
        }
        if let Some(target) = &opencode {
            quetzalcoatl_daemon::host_connect_opencode::disconnect_opencode(target)?;
            println!("已从 OpenCode 撤下。");
        }
        if let Some(target) = &dsh {
            quetzalcoatl_daemon::host_connect_dsh::disconnect_dsh(target)?;
            println!("已从 DeepSeek Harness 撤下。它的 profile 里不再有 GleanIt。");
        }
        return Ok(());
    }

    if let Some(target) = &dsh {
        match quetzalcoatl_daemon::host_connect_dsh::connect_dsh(target) {
            Ok(()) => {
                println!("已接上 DeepSeek Harness。");
                println!("  适配包已列入 dsh 的 profile；已经开着的 dsh 重启后生效");
            }
            Err(err) => println!(
                "DeepSeek Harness 没有接上：{}",
                err.detail().unwrap_or("写补丁失败")
            ),
        }
    }

    if let Some(target) = &opencode {
        match quetzalcoatl_daemon::host_connect_opencode::connect_opencode(target) {
            Ok(()) => {
                println!("已接上 OpenCode。");
                println!("  它的后台服务会自己加载；没生效就执行 opencode service restart");
            }
            Err(err) => println!(
                "OpenCode 没有接上：{}",
                err.detail().unwrap_or("写插件目录失败")
            ),
        }
    }

    if let Some(target) = &codex {
        match quetzalcoatl_daemon::host_connect_codex::connect_codex(target) {
            Ok(()) => {
                println!("已接上 Codex。");
                println!(
                    "  第一次打开 Codex 时，在 /hooks 里信任 GleanIt 的钩子；工具通道不需要这一步"
                );
            }
            Err(err) => println!(
                "Codex 没有接上：{}",
                err.detail().unwrap_or("宿主的插件命令失败")
            ),
        }
    }
    let Some(target) = claude else {
        println!("打开你的宿主，他在了。想确认每一步都通，执行 `qz doctor`。");
        return Ok(());
    };
    let report = connect_claude_code(&target)?;
    println!("已接上 Claude Code。");
    match report.status_line {
        StatusLineOutcome::Written | StatusLineOutcome::AlreadyOurs => {
            println!("  状态栏  会显示他的名字和这一轮带入了几条往事");
        }
        StatusLineOutcome::KeptUserOwn => {
            println!("  状态栏  你已经有自己的状态栏，没有改动");
        }
        StatusLineOutcome::SettingsUntouched => {
            println!("  状态栏  设置文件读不懂，没有改动");
        }
    }
    println!("打开你的 Claude Code，他在了。想确认每一步都通，执行 `qz doctor`。");
    Ok(())
}

/// `qz doctor`：按宿主体检。
fn run_doctor(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let target = locate_claude_code_target(&qz_home)?;
    let lines = doctor_claude_code(&qz_home, target.as_ref());
    if json_mode {
        let encoded = serde_json::to_string_pretty(&lines).map_err(|e| {
            QuetzalcoatlError::SerializationError {
                detail: e.to_string(),
            }
        })?;
        println!("{encoded}");
        return Ok(());
    }
    println!("Claude Code");
    for item in &lines {
        // 实心点 = 通；空心点 = 需要你看一眼。颜色之外另有文字，不靠颜色区分。
        let mark = if item.ok { "●" } else { "○" };
        println!("  {mark} {}  {}", item.label, item.detail);
    }
    if let Some(codex) = locate_codex_target(&qz_home)?
        && codex.plugin_source_dir().exists()
    {
        println!("Codex");
        for item in quetzalcoatl_daemon::host_connect_codex::doctor_codex(&qz_home, &codex) {
            let mark = if item.ok { "●" } else { "○" };
            println!("  {mark} {}  {}", item.label, item.detail);
        }
    }
    if let Some(opencode) = locate_opencode_target(&qz_home)?
        && opencode.plugin_dir().exists()
    {
        println!("OpenCode");
        for item in quetzalcoatl_daemon::host_connect_opencode::doctor_opencode(&qz_home, &opencode)
        {
            let mark = if item.ok { "●" } else { "○" };
            println!("  {mark} {}  {}", item.label, item.detail);
        }
    }
    if let Some(dsh) = locate_dsh_target(
        &qz_home,
        &std::env::var("QUETZALCOATL_DSH_PROFILE").unwrap_or_else(|_| {
            String::from(quetzalcoatl_daemon::host_connect_dsh::DEFAULT_PROFILE)
        }),
    )? && dsh.profile_manifest_exists()
    {
        println!("DeepSeek Harness");
        for item in quetzalcoatl_daemon::host_connect_dsh::doctor_dsh(&qz_home, &dsh) {
            let mark = if item.ok { "●" } else { "○" };
            println!("  {mark} {}  {}", item.label, item.detail);
        }
    }
    Ok(())
}

fn map_ipc_error_code(code: &str, detail: String) -> QuetzalcoatlError {
    match code {
        "SANDBOX_VIOLATION" => QuetzalcoatlError::SandboxViolation { detail },
        "CREDENTIAL_REJECTED" => QuetzalcoatlError::CredentialRejected { detail },
        "MODEL_NOT_CONFIGURED" => QuetzalcoatlError::ModelNotConfigured { detail },
        "PERMISSION_DENIED" => QuetzalcoatlError::PermissionDenied { detail },
        "VERIFICATION_FAILED" => QuetzalcoatlError::VerificationFailed { detail },
        "CONSCIENCE_VIOLATION" => QuetzalcoatlError::ConscienceViolation { detail },
        "SERIALIZATION_ERROR" => QuetzalcoatlError::SerializationError { detail },
        "INTEGRITY_VIOLATION" => QuetzalcoatlError::IntegrityViolation { detail },
        "STALE_LEASE_EPOCH" => QuetzalcoatlError::StaleLeaseEpoch {
            provided: 0,
            current: 0,
        },
        _ => QuetzalcoatlError::StorageError { detail },
    }
}

fn print_channel_health_text(rows: &[quetzalcoatl_channels::ChannelHealth]) {
    if rows.is_empty() {
        println!("channels: none");
        return;
    }
    println!("channels:");
    for row in rows {
        let state = if row.enabled { "enabled" } else { "disabled" };
        let binding = match (row.bound_witness_epoch, row.holder_device_id.as_deref()) {
            (Some(epoch), Some(holder)) => format!("epoch={epoch} holder={holder}"),
            _ => String::from("unbound"),
        };
        println!(
            "  - {} [{}] transport_local={} credentials={} {}",
            row.channel, state, row.local_only, row.requires_credentials, binding
        );
    }
}

fn run_channel(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut action: Option<String> = None;
    let mut channel: Option<String> = None;
    let mut text: Option<String> = None;
    let mut destination: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--text" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--text 缺少正文"),
                })?;
                text = Some(v.clone());
            }
            "--to" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--to 缺少目标"),
                })?;
                destination = Some(v.clone());
            }
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--name" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--name 缺少通道名"),
                })?;
                channel = Some(v.clone());
            }
            other if matches!(other, "list" | "status" | "enable" | "disable" | "send") => {
                action = Some(String::from(other));
            }
            other if !other.starts_with('-') && channel.is_none() => {
                channel = Some(String::from(other));
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("未知选项: {other}"),
                });
            }
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    let client = require_daemon(&qz_home)?;
    let action = action.unwrap_or_else(|| String::from("list"));
    let response = match action.as_str() {
        "list" | "status" => client.call(&IpcRequest::ChannelList)?,
        "enable" | "disable" => {
            let name = channel.ok_or_else(|| {
                QuetzalcoatlError::invalid_id(
                    "ChannelId",
                    String::from("必须提供通道名，例如 `qz channel enable feishu`"),
                )
            })?;
            if action == "enable" {
                client.call(&IpcRequest::ChannelEnable { channel: name })?
            } else {
                client.call(&IpcRequest::ChannelDisable { channel: name })?
            }
        }
        "send" => {
            let name = channel.ok_or_else(|| {
                QuetzalcoatlError::invalid_id(
                    "ChannelId",
                    String::from(
                        "必须提供通道名，例如 `qz channel send telegram --text hi --to 123`",
                    ),
                )
            })?;
            let text = text.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("ChannelText", String::from("必须提供 --text <正文>"))
            })?;
            client.call(&IpcRequest::ChannelDeliver {
                channel: name,
                destination,
                text,
            })?
        }
        other => {
            return Err(QuetzalcoatlError::StorageError {
                detail: format!("未知 channel 子命令 `{other}`"),
            });
        }
    };
    match response {
        IpcResponse::Channels(rows) => {
            if json_mode {
                print_json(&rows)?;
            } else {
                print_channel_health_text(&rows);
            }
            Ok(())
        }
        IpcResponse::ChannelUpdate(row) => {
            if json_mode {
                print_json(&row)?;
            } else {
                print_channel_health_text(std::slice::from_ref(&row));
            }
            Ok(())
        }
        IpcResponse::ChannelDelivery(report) => {
            if json_mode {
                print_json(&report)?;
            } else {
                println!(
                    "delivered channel={} destination={} parts={} truncated={}",
                    report.channel, report.destination, report.parts, report.truncated
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

const DOMAIN_USAGE_TEXT: &str = "\
Usage: qz domain <list | show <id> | use <id>> [--json] [--home <dir>]

本版本仅完成领域包的声明、校验与切换审计；
实机执行（紧急告警、引用强制、答案拦截）随 Runner 接入生效。
";

#[derive(Clone, Debug, PartialEq, Eq)]
enum DomainCommand {
    List,
    Show(String),
    Use(String),
}

/// 严格解析 `qz domain` 参数：`list` 不接受额外位置参数（避免静默忽略用户输入）。
fn parse_domain_command(args: &[String]) -> Result<(DomainCommand, bool, Option<PathBuf>)> {
    let mut home: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut action: Option<String> = None;
    let mut pack: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--home" => {
                i += 1;
                let value = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(value));
            }
            other if matches!(other, "list" | "show" | "use") => {
                action = Some(String::from(other));
            }
            other if !other.starts_with('-') && pack.is_none() => {
                pack = Some(String::from(other));
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz domain 未知参数: {other}"),
                });
            }
        }
        i += 1;
    }

    let action = action.unwrap_or_else(|| String::from("list"));
    let command = match action.as_str() {
        "list" => {
            if let Some(extra) = pack {
                return Err(QuetzalcoatlError::invalid_id(
                    "DomainPackId",
                    format!(
                        "qz domain list 不接受额外参数 `{extra}`；查看单个领域包请用 `qz domain show {extra}`"
                    ),
                ));
            }
            DomainCommand::List
        }
        "show" => DomainCommand::Show(pack.ok_or_else(|| {
            QuetzalcoatlError::invalid_id(
                "DomainPackId",
                String::from("必须提供领域包 ID，例如 `qz domain show eldercare-guardian`"),
            )
        })?),
        "use" => DomainCommand::Use(pack.ok_or_else(|| {
            QuetzalcoatlError::invalid_id(
                "DomainPackId",
                String::from("必须提供领域包 ID，例如 `qz domain use eldercare-guardian`"),
            )
        })?),
        other => {
            return Err(QuetzalcoatlError::StorageError {
                detail: format!("qz domain 未知子命令: {other}（支持 list / show / use）"),
            });
        }
    };
    Ok((command, json_mode, home))
}

fn run_domain(args: &[String]) -> Result<()> {
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help" | "help"))
    {
        print!("{DOMAIN_USAGE_TEXT}");
        return Ok(());
    }

    let (command, json_mode, home) = parse_domain_command(args)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let client = require_daemon(&qz_home)?;

    let response = match command {
        DomainCommand::List => client.call(&IpcRequest::DomainList)?,
        DomainCommand::Show(id) => client.call(&IpcRequest::DomainShow { id })?,
        DomainCommand::Use(id) => client.call(&IpcRequest::DomainUse { id })?,
    };

    match response {
        IpcResponse::DomainPacks {
            packs,
            repair_report,
        } => {
            if json_mode {
                print_json(&serde_json::json!({
                    "packs": packs,
                    "repairReport": repair_report,
                }))?;
            } else {
                println!("domain packs ({}):", packs.len());
                for row in &packs {
                    println!(
                        "  {} {} v{} {}{}",
                        if row.active { "*" } else { "-" },
                        row.id,
                        row.version,
                        row.display_name,
                        if row.active { "  [active]" } else { "" }
                    );
                    println!(
                        "      guardian={} locales={} verifier={}",
                        row.guardian_label,
                        row.locales.join(","),
                        row.verifier_rule_kinds.join(",")
                    );
                }
                if let Some(report) = repair_report {
                    println!("audit repaired from spine: {report}");
                }
                println!(
                    "note: 本版本仅完成领域包的声明、校验与切换审计；实机执行（紧急告警、引用强制、答案拦截）随 Runner 接入生效"
                );
            }
            Ok(())
        }
        IpcResponse::DomainPack(view) => {
            if json_mode {
                print_json(view.as_ref())?;
            } else {
                let summary = &view.summary;
                println!(
                    "domain {} ({}) v{}",
                    summary.id, summary.display_name, summary.version
                );
                println!("  description: {}", summary.description);
                println!("  guardian: {}", summary.guardian_label);
                println!("  locales: {}", summary.locales.join(","));
                println!("  role tools: {}", view.role_tool_whitelist.join(","));
                println!("  capabilities: {}", view.required_capabilities.join(","));
                println!("  sinks: {}", view.required_sinks.join(","));
                println!("  verifier: {}", summary.verifier_rule_kinds.join(","));
                println!("  conscience seed:");
                for entry in &view.conscience_seed.entries {
                    println!(
                        "    [{}] {} — {}",
                        entry.tier.as_str(),
                        entry.id,
                        entry.title
                    );
                }
                println!(
                    "  quiet hours: {}->{}",
                    view.envelope.outbound.quiet_hours.start_local_hour,
                    view.envelope.outbound.quiet_hours.end_local_hour
                );
                println!(
                    "  budget ceiling (micros): {}",
                    view.envelope.budget.ceiling_micros
                );
                println!(
                    "  emergency: enabled={} contacts={} bypass_sleep={} partition_local={}",
                    view.envelope.emergency.enabled,
                    view.envelope.emergency.contacts.len(),
                    view.envelope.emergency.bypass_sleep_inhibition,
                    view.envelope.emergency.allow_local_alert_under_partition
                );
                println!(
                    "  immutable fields: {}",
                    view.envelope.immutable_fields.join(",")
                );
                println!(
                    "note: 本版本仅完成领域包的声明、校验与切换审计；实机执行（紧急告警、引用强制、答案拦截）随 Runner 接入生效"
                );
            }
            Ok(())
        }
        IpcResponse::DomainActivated(outcome) => {
            if json_mode {
                print_json(outcome.as_ref())?;
            } else {
                match outcome.as_ref() {
                    quetzalcoatl_domains::PackSwitchOutcome::Activated(audit) => println!(
                        "domain activated: {} -> {} (guardian={}, at={})",
                        audit.from_pack_id, audit.to_pack_id, audit.guardian_label, audit.at_ms
                    ),
                    quetzalcoatl_domains::PackSwitchOutcome::Unchanged { active_pack_id } => {
                        println!("domain unchanged: {active_pack_id} (no audit appended)")
                    }
                }
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

fn jellit_code(
    consent: quetzalcoatl_fabric::jellit::Consent,
    purpose: &str,
) -> Result<quetzalcoatl_fabric::jellit::CodeProof> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use rand_core::{OsRng, RngCore};
    use sha2::{Digest, Sha256};
    let mut entropy = [0u8; 32];
    OsRng.fill_bytes(&mut entropy);
    let verifier = URL_SAFE_NO_PAD.encode(entropy);
    let state = uuid::Uuid::new_v4().to_string();
    let url = quetzalcoatl_fabric::jellit::consent_url(
        consent,
        &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        &state,
    )?;
    eprintln!(
        "{purpose}。在系统浏览器打开：\n{url}\n只粘贴本次 xyz.causally.gleanit://auth 回调地址到下面的隐藏输入，不要作为命令参数。若显示 invalid_scope，停止：生产 Luwu 未登记只读授权。"
    );
    let callback = zeroize::Zeroizing::new(read_passphrase(false, "回调地址：")?);
    quetzalcoatl_fabric::jellit::callback_proof(&callback, &state, verifier)
}

fn run_jellit(args: &[String]) -> Result<()> {
    use quetzalcoatl_daemon::jellit_behavior::{Binding, Command};
    use quetzalcoatl_fabric::jellit::Consent;
    let usage = || {
        QuetzalcoatlError::invalid_id(
            "qz jellit",
            "connect [--history] | pull | status | reauthorize | disconnect | check-deletion；必须 --agent-id UUID；已有连接必须 --connection-id UUID",
        )
    };
    let action = args.first().map(String::as_str).ok_or_else(usage)?;
    let (mut home, mut agent, mut connection, mut history) = (None, None, None, false);
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--agent-id" if agent.is_none() => {
                agent = Some(
                    parse_flag_value(args, &mut i, "--agent-id")?
                        .parse::<AgentId>()
                        .map_err(|_| usage())?,
                )
            }
            "--connection-id" if connection.is_none() => {
                connection = Some(
                    parse_flag_value(args, &mut i, "--connection-id")?
                        .parse::<uuid::Uuid>()
                        .map_err(|_| usage())?,
                )
            }
            "--history" if action == "connect" => history = true,
            "--home" if home.is_none() => {
                home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?))
            }
            _ => return Err(usage()),
        }
        i += 1;
    }
    let agent_id = agent.ok_or_else(usage)?;
    let connection_id = match (action, connection) {
        ("connect", None) => uuid::Uuid::new_v4(),
        ("connect", Some(_)) | (_, None) => return Err(usage()),
        (_, Some(id)) => id,
    };
    let binding = Binding {
        agent_id,
        connection_id,
    };
    let client =
        require_daemon(&resolve_quetzalcoatl_home(home))?.with_timeout(Duration::from_secs(300));
    let command = match action {
        "connect" | "reauthorize" => {
            eprintln!(
                "目标 Agent: {agent_id}，本机连接 ID: {connection_id}。{}",
                if history {
                    "包含保留窗口内历史。"
                } else {
                    "不额外导入旧历史。"
                }
            );
            Command::Authorize {
                owner: jellit_code(Consent::Owner, "确认本机绑定的 GleanIt 所有者身份")?,
                behavior: jellit_code(Consent::Reader, "向同一账号单独请求 JellIt 行为只读权限")?,
                renew: action == "reauthorize",
                history,
            }
        }
        "pull" => Command::Pull,
        "status" => Command::Status,
        "disconnect" => Command::Disconnect,
        "check-deletion" => Command::CheckDeletion,
        _ => return Err(usage()),
    };
    match client.call(&IpcRequest::JellitBehavior { binding, command })? {
        IpcResponse::JellitBehavior(status) => {
            println!("{connection_id}: {status}");
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(usage()),
    }
}

/// `qz sayit connect|pull|disconnect`：SayIt 自动流入。
fn run_sayit_link(action: &str, args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut url: Option<String> = None;
    let mut from_stdin = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--url" => url = Some(parse_flag_value(args, &mut i, "--url")?.clone()),
            "--token-stdin" => from_stdin = true,
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz sayit {action} 不认识参数 {other}"),
                });
            }
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    match action {
        "connect" => {
            let token = read_passphrase(
                from_stdin,
                "SayIt 个人令牌（在 SayIt 的「我的东西」里创建）: ",
            )?;
            let account =
                quetzalcoatl_daemon::sayit_pull::connect(&qz_home, url.as_deref(), &token)?;
            println!(
                "已接上 SayIt（{account}）。你在 SayIt 里记下的会自动流进他的海；qz sayit pull 立刻拉一次。"
            );
            Ok(())
        }
        "disconnect" => {
            quetzalcoatl_daemon::sayit_pull::disconnect(&qz_home)?;
            println!("已断开 SayIt。已经流进来的往事留着，要删就在治理面里抹除。");
            Ok(())
        }
        _ => {
            let client = require_daemon(&qz_home)?.with_timeout(Duration::from_secs(300));
            match client.call(&IpcRequest::SayItPull)? {
                IpcResponse::SayItPull(report) if !report.connected => {
                    println!("还没接上 SayIt：先 qz sayit connect。");
                    Ok(())
                }
                IpcResponse::SayItPull(report) => {
                    println!(
                        "从 SayIt 流入：新增 {}，更新 {}，抹除 {}（游标 {}）。",
                        report.added, report.updated, report.erased, report.cursor
                    );
                    Ok(())
                }
                IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
                other => Err(QuetzalcoatlError::StorageError {
                    detail: format!("未知的 IPC 响应: {other:?}"),
                }),
            }
        }
    }
}

fn run_sayit(args: &[String]) -> Result<()> {
    let Some(action) = args.first().map(String::as_str) else {
        return Err(QuetzalcoatlError::invalid_id(
            "qz sayit",
            "sayit 需要子命令: connect | pull | disconnect",
        ));
    };
    if !matches!(action, "connect" | "pull" | "disconnect") {
        return Err(QuetzalcoatlError::invalid_id(
            "qz sayit",
            format!("未知 sayit 子命令 {action}（支持 connect / pull / disconnect）"),
        ));
    }
    run_sayit_link(action, &args[1..])
}

fn run_webhook(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut action: Option<String> = None;
    let mut after = 0i64;
    let mut limit = 100u32;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--after" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--after 缺少游标"),
                })?;
                after = v
                    .parse::<i64>()
                    .map_err(|e| QuetzalcoatlError::StorageError {
                        detail: format!("非法 --after: {e}"),
                    })?;
            }
            "--limit" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--limit 缺少数量"),
                })?;
                limit = v
                    .parse::<u32>()
                    .map_err(|e| QuetzalcoatlError::StorageError {
                        detail: format!("非法 --limit: {e}"),
                    })?;
            }
            "pull" | "status" | "register" | "rotate" => {
                action = Some(String::from(args[i].as_str()))
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("未知选项: {other}"),
                });
            }
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    let client = require_daemon(&qz_home)?;
    match action.as_deref().unwrap_or("status") {
        "pull" => match client.call(&IpcRequest::WebhookPull { after, limit })? {
            IpcResponse::WebhookPull(report) => {
                if json_mode {
                    print_json(&report)?;
                } else {
                    println!(
                        "pulled={} persisted={} acked={} queue_depth={} next_cursor={}",
                        report.pulled,
                        report.persisted,
                        report.acked,
                        report.queue_depth,
                        report.next_cursor
                    );
                    for failure in &report.failures {
                        println!(
                            "  - {} [{}] {}",
                            failure.event_id, failure.error_code, failure.detail
                        );
                    }
                }
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            other => Err(QuetzalcoatlError::StorageError {
                detail: format!("未知的 IPC 响应: {other:?}"),
            }),
        },
        "register" | "rotate" => {
            match client.call(&IpcRequest::WebhookRegisterKey {
                rotate: action.as_deref() == Some("rotate"),
            })? {
                IpcResponse::WebhookQueueStatus(status) => {
                    if json_mode {
                        print_json(&status)?;
                    } else {
                        println!(
                            "registered={} key_id={} device_id={} queue_depth={}",
                            status.registered, status.key_id, status.device_id, status.queue_depth
                        );
                    }
                    Ok(())
                }
                IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
                other => Err(QuetzalcoatlError::StorageError {
                    detail: format!("未知的 IPC 响应: {other:?}"),
                }),
            }
        }
        "status" => match client.call(&IpcRequest::WebhookStatus)? {
            IpcResponse::WebhookQueueStatus(status) => {
                if json_mode {
                    print_json(&status)?;
                } else {
                    println!(
                        "registered={} key_id={} device_id={} queue_depth={} max_queue={}",
                        status.registered,
                        status.key_id,
                        status.device_id,
                        status.queue_depth,
                        status.max_queue
                    );
                }
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            other => Err(QuetzalcoatlError::StorageError {
                detail: format!("未知的 IPC 响应: {other:?}"),
            }),
        },
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知 webhook 子命令 `{other}`"),
        }),
    }
}

/// 读口令：`--passphrase-stdin` 时读标准输入的第一行；否则在终端上提示输入（不回显）。
///
/// 交互式输入统一走 `rpassword`（Unix 与 Windows 共用同一条路径）。绝不调用 `stty`：
/// Windows 上它静默失败，会把口令明文回显在终端里。
fn read_passphrase(from_stdin: bool, prompt: &str) -> Result<String> {
    use std::io::{BufRead, IsTerminal};
    let stdin = std::io::stdin();
    let interactive = !from_stdin && stdin.is_terminal();
    let line = if interactive {
        rpassword::prompt_password(prompt).map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("读口令失败: {e}"),
        })?
    } else {
        let mut line = String::new();
        stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| QuetzalcoatlError::StorageError {
                detail: format!("读口令失败: {e}"),
            })?;
        line
    };
    let passphrase = line.trim_end_matches(['\r', '\n']).to_owned();
    if passphrase.is_empty() {
        return Err(QuetzalcoatlError::PermissionDenied {
            detail: String::from("没有输入口令。"),
        });
    }
    Ok(passphrase)
}

/// `qz recovery-code`：生成（或换掉）应急码；`--status` 只看现状。
fn run_recovery_code(args: &[String]) -> Result<()> {
    let status_only = args.iter().any(|a| a == "--status");
    let rest: Vec<String> = args.iter().filter(|a| *a != "--status").cloned().collect();
    let qz_home = resolve_quetzalcoatl_home(parse_optional_home(&rest)?);
    let client = require_daemon(&qz_home)?.with_timeout(Duration::from_secs(120));
    let request = if status_only {
        IpcRequest::RecoveryCodeStatus
    } else {
        IpcRequest::RecoveryCodeCreate
    };
    match client.call(&request)? {
        IpcResponse::RecoveryCode(status) => {
            if let Some(code) = &status.code {
                println!("应急码（只显示这一次，抄在安全的地方）：\n\n    {code}\n");
                println!(
                    "所有设备都丢了时，在新机器上执行 qz recover，输入它与登录口令，就能把他找回来。"
                );
                println!(
                    "Hub 上只存用它封好的密文。再执行一次 qz recovery-code 会换一个新码，旧的作废。"
                );
            } else if !status.has_code {
                println!("还没有应急码：执行 qz recovery-code 生成一个。");
            }
            if status.uploaded {
                println!("恢复包已经交给 Hub，之后每次同步都会更新。");
            } else if status.has_code {
                println!("恢复包还没交给 Hub：接上 Hub（qz login）之后，下一次同步就会交。");
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

/// `qz recover`：所有设备都丢了时，在新机器的空目录里用应急码与登录口令找回他。
fn run_recover(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut hub: Option<String> = None;
    let mut ca_file: Option<PathBuf> = None;
    let mut from_stdin = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--hub" => hub = Some(parse_flag_value(args, &mut i, "--hub")?.clone()),
            "--ca-file" => {
                ca_file = Some(PathBuf::from(parse_flag_value(args, &mut i, "--ca-file")?))
            }
            "--stdin" => from_stdin = true,
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!(
                        "qz recover 不认识参数 {other}（可用：--hub <地址>、--ca-file <证书>、--home <目录>、--stdin）"
                    ),
                });
            }
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    if IpcClient::connect_from_home(&qz_home)?.is_some() {
        return Err(QuetzalcoatlError::PermissionDenied {
            detail: String::from(
                "守护进程正在运行：找回只放进一个空目录。先 qz down，或者用 --home 指向一个新目录。",
            ),
        });
    }
    let hub = hub
        .or_else(|| {
            std::env::var("QUETZALCOATL_HUB_URL")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
        .unwrap_or_else(|| String::from(quetzalcoatl_daemon::OFFICIAL_HUB_URL));
    let code = read_visible_line(from_stdin, "应急码: ")?;
    let pin = read_passphrase(from_stdin, "登录口令: ")?;
    let ca_file = ca_file.or_else(|| {
        std::env::var_os("QUETZALCOATL_FABRIC_HUB_CA_FILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    });
    let report = quetzalcoatl_daemon::recovery_kit::recover(
        &qz_home,
        &hub,
        ca_file.as_deref(),
        &code,
        &pin,
    )?;
    println!(
        "找回了（{}）。现在执行 qz up --fabric-hub {hub}，同步会把他的海拉回来。",
        report.agent_id
    );
    Ok(())
}

/// 读一行看得见的输入（应急码）。
fn read_visible_line(from_stdin: bool, prompt: &str) -> Result<String> {
    use std::io::{BufRead, IsTerminal};
    let stdin = std::io::stdin();
    if !from_stdin && stdin.is_terminal() {
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
    }
    let mut line = String::new();
    stdin
        .lock()
        .read_line(&mut line)
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("读输入失败: {e}"),
        })?;
    Ok(line.trim().to_owned())
}

/// `qz approve`：列出等你拍板的事；`qz approve <编号>` 合进去，加 `--deny` 不要。
fn run_approve(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut deny = false;
    let mut id: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--deny" => deny = true,
            other if !other.starts_with('-') && id.is_none() => id = Some(String::from(other)),
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz approve 不认识参数 {other}"),
                });
            }
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    let client = require_daemon(&qz_home)?.with_timeout(Duration::from_secs(120));
    let Some(id) = id else {
        return match client.call(&IpcRequest::Approvals)? {
            IpcResponse::Approvals(items) if items.is_empty() => {
                println!("没有等你拍板的事。");
                Ok(())
            }
            IpcResponse::Approvals(items) => {
                for item in &items {
                    println!("{}  {}", item.id, item.task);
                    for file in &item.files {
                        println!("      {file}");
                    }
                }
                println!("合进去：qz approve <编号>；不要：qz approve <编号> --deny");
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            other => Err(QuetzalcoatlError::StorageError {
                detail: format!("未知的 IPC 响应: {other:?}"),
            }),
        };
    };
    match client.call(&IpcRequest::ApprovalDecide { id, approve: !deny })? {
        IpcResponse::ApprovalDecide(outcome) if outcome.approved => {
            println!(
                "已合进你的目录：{}",
                if outcome.applied_files.is_empty() {
                    String::from("（没有文件变化）")
                } else {
                    outcome.applied_files.join("、")
                }
            );
            Ok(())
        }
        IpcResponse::ApprovalDecide(outcome) => {
            println!("不要了：{} 的改动已丢掉，你的目录没动。", outcome.id);
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

/// `qz bring <文件或目录>...`：把已有的笔记、规则与对话导出带进来；`--undo <批次>` 整批撤回。
fn run_bring(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut undo: Option<String> = None;
    let mut watch: Option<(PathBuf, bool)> = None;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--undo" => undo = Some(parse_flag_value(args, &mut i, "--undo")?.clone()),
            "--watch" => {
                watch = Some((
                    PathBuf::from(parse_flag_value(args, &mut i, "--watch")?),
                    false,
                ));
            }
            "--unwatch" => {
                watch = Some((
                    PathBuf::from(parse_flag_value(args, &mut i, "--unwatch")?),
                    true,
                ));
            }
            other => paths.push(PathBuf::from(other)),
        }
        i += 1;
    }
    let qz_home = resolve_quetzalcoatl_home(home);
    let client = require_daemon(&qz_home)?.with_timeout(Duration::from_secs(600));
    if let Some((dir, stop)) = watch {
        let dir = fs::canonicalize(&dir).unwrap_or(dir);
        return match client.call(&IpcRequest::ImportWatch {
            path: Some(dir.clone()),
            stop,
        })? {
            IpcResponse::ImportWatch(report) => {
                if stop {
                    println!("不再看 {}。已经带进来的留着。", dir.display());
                } else {
                    println!(
                        "会一直看着 {}：每五分钟重读一次，新增的带进来，改了的接替，删了的抹除。",
                        dir.display()
                    );
                }
                println!(
                    "这一次：新增 {} 个文件，更新 {} 个，抹除 {} 个。",
                    report.added, report.updated, report.erased
                );
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            other => Err(QuetzalcoatlError::StorageError {
                detail: format!("未知的 IPC 响应: {other:?}"),
            }),
        };
    }
    if let Some(batch_id) = undo {
        return match client.call(&IpcRequest::ImportUndo { batch_id })? {
            IpcResponse::ImportUndo(report) => {
                println!(
                    "已撤回批次 {}：抹除了 {} 条。",
                    report.batch_id, report.erased
                );
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            other => Err(QuetzalcoatlError::StorageError {
                detail: format!("未知的 IPC 响应: {other:?}"),
            }),
        };
    }
    if paths.is_empty() {
        return Err(QuetzalcoatlError::StorageError {
            detail: String::from(
                "用法: qz bring <文件或目录>...（Markdown、纯文本、对话导出的 conversations.json、角色卡 JSON 或 PNG）；qz bring --undo <批次>；qz bring --watch <目录> 一直看着一个笔记目录（--unwatch 取消）",
            ),
        });
    }
    let paths = paths
        .into_iter()
        .map(|p| fs::canonicalize(&p).unwrap_or(p))
        .collect();
    match client.call(&IpcRequest::ImportNotes { paths })? {
        IpcResponse::ImportNotes(report) => {
            println!(
                "带进来 {} 条（来自 {} 个文件），批次 {}。不想要了：qz bring --undo {}",
                report.added, report.files, report.batch_id, report.batch_id
            );
            if !report.skipped_files.is_empty() {
                println!(
                    "没有读的文件（格式不认识或太大）：{}",
                    report.skipped_files.len()
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知的 IPC 响应: {other:?}"),
        }),
    }
}

/// `qz reflect`：让他现在就回想一次最近的相处（平时在你不在场时自己进行）。
fn run_reflect(args: &[String]) -> Result<()> {
    let quiet = args.iter().any(|a| a == "--quiet");
    let speak = args.iter().any(|a| a == "--speak-first");
    let explore = args.iter().any(|a| a == "--explore");
    let quiet_hours = args
        .iter()
        .position(|a| a == "--quiet-hours")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let rest: Vec<String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            !matches!(
                a.as_str(),
                "--quiet" | "--speak-first" | "--explore" | "--quiet-hours"
            ) && !(quiet_hours.is_some()
                && *i > 0
                && args.get(i - 1).map(String::as_str) == Some("--quiet-hours"))
        })
        .map(|(_, a)| a.clone())
        .collect();
    let home = parse_optional_home(&rest)?;
    let qz_home = resolve_quetzalcoatl_home(home);
    if let Some(window) = quiet_hours {
        let parsed = if window == "off" {
            None
        } else {
            let (start, end) = window
                .split_once('-')
                .and_then(|(a, b)| Some((a.parse::<u8>().ok()?, b.parse::<u8>().ok()?)))
                .filter(|(a, b)| *a < 24 && *b <= 24)
                .ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("用法: qz reflect --quiet-hours 23-8（或 off）"),
                })?;
            Some((start, end))
        };
        quetzalcoatl_daemon::reflection::set_quiet_hours(&qz_home, parsed)?;
        match parsed {
            Some((start, end)) => println!("{start} 点到 {end} 点之间他不回想、也不出去读。"),
            None => println!("不再设不打扰的时段。"),
        }
        return Ok(());
    }
    if quiet || speak {
        quetzalcoatl_daemon::reflection::set_quiet(&qz_home, quiet)?;
        println!(
            "{}",
            if quiet {
                "他不再先开口。用 qz reflect --speak-first 恢复。"
            } else {
                "他会在有话想说时，在下次见面开场提一句（一天至多一次）。"
            }
        );
        return Ok(());
    }
    let client = require_daemon(&qz_home)?.with_timeout(Duration::from_secs(300));
    let request = if explore {
        IpcRequest::ExploreNow
    } else {
        IpcRequest::ReflectNow
    };
    match client.call(&request)? {
        IpcResponse::Reflection(report) => {
            if report.ran {
                println!(
                    "{}：提出 {} 条，留下 {} 条，{} 条等更多证据。",
                    report.note, report.proposed, report.accepted, report.pending
                );
            } else {
                println!("这次没有回想：{}。", report.note);
            }
            Ok(())
        }
        IpcResponse::Error { detail, .. } => Err(QuetzalcoatlError::StorageError { detail }),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("意外的回答: {other:?}"),
        }),
    }
}

/// `qz import <导出包>`：把导出恢复进一个空的家目录。
fn run_import(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut zip_path: Option<PathBuf> = None;
    let mut from_stdin = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--passphrase-stdin" => from_stdin = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            other if zip_path.is_none() => zip_path = Some(PathBuf::from(other)),
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz import 多余或未知参数: {other}"),
                });
            }
        }
        i += 1;
    }
    let zip_path = zip_path.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("用法: qz import <导出包> [--passphrase-stdin]"),
    })?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let passphrase = read_passphrase(from_stdin, "导出时的口令: ")?;
    let report = restore_offline(&qz_home, &zip_path, &passphrase)?;
    println!(
        "{} 回来了：{} 条往事，{} 条记录。运行 qz up 启动，然后打开你的宿主。",
        report.agent_name, report.memories, report.events_imported
    );
    Ok(())
}

fn run_export(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut include_sealed_spine = true;
    let mut zip_path: Option<PathBuf> = None;
    let mut recoverable = true;
    let mut from_stdin = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--no-sealed-spine" => include_sealed_spine = false,
            "--readable-only" => recoverable = false,
            "--passphrase-stdin" => from_stdin = true,
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            other if zip_path.is_none() => zip_path = Some(PathBuf::from(other)),
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz export 多余或未知参数: {other}"),
                });
            }
        }
        i += 1;
    }

    let target_zip = zip_path.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("用法: qz export <zip_path>"),
    })?;
    let qz_home = resolve_quetzalcoatl_home(home);
    // 没有终端、也没有用 --passphrase-stdin 时，问不了口令：只导出能读的那一份。
    let can_ask = from_stdin || std::io::IsTerminal::is_terminal(&std::io::stdin());
    let passphrase = if recoverable && can_ask {
        Some(read_passphrase(
            from_stdin,
            "口令（用来封存恢复包；第一次输入即设定）: ",
        )?)
    } else {
        None
    };
    let (_via_ipc, can_restore) = export_offline_or_via_ipc(
        &qz_home,
        &target_zip,
        ZipExportOptions {
            include_spine_packs: include_sealed_spine,
        },
        passphrase.as_deref(),
    )?;
    if can_restore {
        println!(
            "已导出到 {}。在另一台机器上用 qz import 和这个口令恢复。",
            target_zip.display()
        );
    } else {
        println!("已导出到 {}（只能阅读，不能恢复）。", target_zip.display());
    }
    Ok(())
}

fn run_import_v1(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut soul_dir: Option<PathBuf> = None;
    let mut db_paths = Vec::<PathBuf>::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--soul-dir" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--soul-dir 缺少目录参数"),
                })?;
                soul_dir = Some(PathBuf::from(v));
            }
            "--db" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--db 缺少数据库路径参数"),
                })?;
                db_paths.push(PathBuf::from(v));
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("qz import-v1 未知参数: {other}"),
                });
            }
        }
        i += 1;
    }

    let soul = soul_dir.ok_or_else(|| QuetzalcoatlError::StorageError {
        detail: String::from("用法: qz import-v1 --soul-dir <dir> [--db <path>...]"),
    })?;
    let qz_home = resolve_quetzalcoatl_home(home);
    let (report, via_ipc) = import_v1_offline_or_via_ipc(&qz_home, Path::new(&soul), &db_paths)?;
    println!(
        "import-v1 complete (mode={}): events={}, memories={}, threads={}, messages={}, skipped_duplicates={}",
        if via_ipc { "ipc" } else { "offline" },
        report.imported_events,
        report.memories_imported,
        report.threads_imported,
        report.messages_imported,
        report.skipped_duplicates
    );
    Ok(())
}

fn parse_optional_home(args: &[String]) -> Result<Option<PathBuf>> {
    let mut home = None;
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--home" {
            i += 1;
            let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                detail: String::from("--home 缺少目录参数"),
            })?;
            home = Some(PathBuf::from(v));
        } else {
            return Err(QuetzalcoatlError::StorageError {
                detail: format!("未知选项: {}", args[i]),
            });
        }
        i += 1;
    }
    Ok(home)
}

fn parse_home_and_json_flags(args: &[String]) -> Result<(Option<PathBuf>, bool)> {
    let mut home = None;
    let mut json_mode = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            other => {
                return Err(QuetzalcoatlError::StorageError {
                    detail: format!("未知选项: {other}"),
                });
            }
        }
        i += 1;
    }
    Ok((home, json_mode))
}

fn dispatch_cli(raw_args: Vec<String>) -> Result<()> {
    let Some((subcmd, rest)) = raw_args.split_first() else {
        print!("{USAGE_TEXT}");
        return Ok(());
    };
    if let Some(hook) = velopack_hook(&raw_args) {
        return run_velopack_hook(hook);
    }
    match subcmd.as_str() {
        "-h" | "--help" | "help" => {
            print!("{USAGE_TEXT}");
            Ok(())
        }
        "-V" | "--version" | "version" => {
            println!("{VERSION_BANNER}");
            Ok(())
        }
        "up" => run_up(rest),
        "down" => run_down(rest),
        "open" => run_open(rest),
        "status" => run_status(rest),
        "agents" => run_agents(rest),
        "delegate" => run_delegate(rest),
        "connect" => run_connect(rest),
        "install" => run_install(rest),
        "doctor" => run_doctor(rest),
        "hook" => run_host_hook(rest),
        "mcp" => run_host_mcp(rest),
        "statusline" => run_host_status_line(rest),
        "export" => run_export(rest),
        "import-v1" => run_import_v1(rest),
        "login" => run_login(rest),
        "pair" => run_pair(rest),
        "nodes" => run_nodes(rest),
        "group" => run_group(rest),
        "channel" => run_channel(rest),
        "sayit" => run_sayit(rest),
        "jellit" => run_jellit(rest),
        "import" => run_import(rest),
        "reflect" => run_reflect(rest),
        "bring" => run_bring(rest),
        "approve" => run_approve(rest),
        "recovery-code" => run_recovery_code(rest),
        "recover" => run_recover(rest),
        "webhook" => run_webhook(rest),
        "domain" => run_domain(rest),
        other => Err(QuetzalcoatlError::StorageError {
            detail: format!("未知子命令 `{other}`\n{USAGE_TEXT}"),
        }),
    }
}

fn parse_uuid_agent(raw: &str, flag: &str) -> Result<AgentId> {
    raw.parse::<AgentId>()
        .map_err(|err| QuetzalcoatlError::invalid_id(flag, format!("非法 Agent ID `{raw}`: {err}")))
}

/// 从守护进程的 `WatermarkConflict` 展示文本里还原 (last_seen, head)。
fn parse_watermark_seqs(detail: &str) -> (u64, u64) {
    let extract = |key: &str| -> u64 {
        detail
            .split(key)
            .nth(1)
            .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|digits| digits.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (extract("last_seen="), extract("head="))
}

fn group_ipc_error(code: &str, detail: &str) -> QuetzalcoatlError {
    match code {
        "FLOOR_SILENCED" => QuetzalcoatlError::FloorSilenced {
            detail: String::from(detail),
        },
        "WATERMARK_CONFLICT" => {
            // 保留守护进程回报的真实序号，绝不退化成 (0,0)。
            let (last_seen_seq, head_seq) = parse_watermark_seqs(detail);
            QuetzalcoatlError::WatermarkConflict {
                last_seen_seq,
                head_seq,
            }
        }
        "PERMISSION_DENIED" => QuetzalcoatlError::PermissionDenied {
            detail: String::from(detail),
        },
        "CONSCIENCE_VIOLATION" => QuetzalcoatlError::ConscienceViolation {
            detail: String::from(detail),
        },
        "DELIVERY_REFUSED" => QuetzalcoatlError::DeliveryRefused {
            detail: String::from(detail),
        },
        "INTEGRITY_VIOLATION" => QuetzalcoatlError::IntegrityViolation {
            detail: String::from(detail),
        },
        other => QuetzalcoatlError::StorageError {
            detail: format!("{other}: {detail}"),
        },
    }
}

fn require_group_room(room: Option<String>) -> Result<String> {
    room.ok_or_else(|| QuetzalcoatlError::invalid_id("qz group", "缺少 --room <room_id>"))
}

#[allow(clippy::too_many_lines)]
fn run_group(args: &[String]) -> Result<()> {
    let Some((subcmd, rest)) = args.split_first() else {
        return Err(QuetzalcoatlError::invalid_id(
            "qz group",
            "group 需要子命令: create | invite | join | leave | list | send | members | revoke-steward",
        ));
    };
    let mut home: Option<PathBuf> = None;
    let mut room: Option<String> = None;
    let mut level: u8 = 1;
    let mut key_package: Option<String> = None;
    let mut agent: Option<AgentId> = None;
    let mut welcome: Option<String> = None;
    let mut ratchet_tree: Option<String> = None;
    let mut text = String::new();
    let mut identity: Option<String> = None;
    let mut mentions: Vec<Mention> = Vec::new();
    let mut kind = String::from("message");
    let mut parent_seq: u64 = 0;
    let mut ciphertext: Option<String> = None;
    let mut peek = false;
    let mut delivered_seq: Option<u64> = None;
    let mut after: u64 = 0;
    let mut limit: u32 = 50;
    let mut reason: Option<String> = None;
    let mut human_typing = false;
    let mut sender_kind = GroupSenderWire::Owner;
    let mut as_steward = false;
    let mut json_mode = false;

    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--home" => {
                i += 1;
                let v = rest.get(i).ok_or_else(|| QuetzalcoatlError::StorageError {
                    detail: String::from("--home 缺少目录参数"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--room" => {
                i += 1;
                room = Some(
                    rest.get(i)
                        .ok_or_else(|| QuetzalcoatlError::invalid_id("--room", "缺少房间 ID"))?
                        .clone(),
                );
            }
            "--level" => {
                i += 1;
                level = rest
                    .get(i)
                    .ok_or_else(|| QuetzalcoatlError::invalid_id("--level", "缺少保密等级"))?
                    .parse::<u8>()
                    .map_err(|err| QuetzalcoatlError::invalid_id("--level", err.to_string()))?;
            }
            "--key-package" => {
                i += 1;
                key_package = Some(
                    rest.get(i)
                        .ok_or_else(|| {
                            QuetzalcoatlError::invalid_id("--key-package", "缺少 base64")
                        })?
                        .clone(),
                );
            }
            "--agent" => {
                i += 1;
                agent = Some(parse_uuid_agent(
                    rest.get(i)
                        .ok_or_else(|| QuetzalcoatlError::invalid_id("--agent", "缺少 Agent ID"))?,
                    "--agent",
                )?);
            }
            "--welcome" => {
                i += 1;
                welcome = Some(
                    rest.get(i)
                        .ok_or_else(|| QuetzalcoatlError::invalid_id("--welcome", "缺少 base64"))?
                        .clone(),
                );
            }
            "--ratchet-tree" => {
                i += 1;
                ratchet_tree = Some(
                    rest.get(i)
                        .ok_or_else(|| {
                            QuetzalcoatlError::invalid_id("--ratchet-tree", "缺少 base64")
                        })?
                        .clone(),
                );
            }
            "--text" => {
                i += 1;
                text = rest
                    .get(i)
                    .ok_or_else(|| QuetzalcoatlError::invalid_id("--text", "缺少文本"))?
                    .clone();
            }
            "--identity" => {
                i += 1;
                identity = Some(
                    rest.get(i)
                        .ok_or_else(|| {
                            QuetzalcoatlError::invalid_id("--identity", "缺少 MLS 身份")
                        })?
                        .clone(),
                );
            }
            "--to" => {
                i += 1;
                mentions.push(Mention {
                    kind: MentionKind::Addressee,
                    target_agent_id: Some(parse_uuid_agent(
                        rest.get(i).ok_or_else(|| {
                            QuetzalcoatlError::invalid_id("--to", "缺少 Agent ID")
                        })?,
                        "--to",
                    )?),
                });
            }
            "--cc" => {
                i += 1;
                mentions.push(Mention {
                    kind: MentionKind::Cc,
                    target_agent_id: Some(parse_uuid_agent(
                        rest.get(i).ok_or_else(|| {
                            QuetzalcoatlError::invalid_id("--cc", "缺少 Agent ID")
                        })?,
                        "--cc",
                    )?),
                });
            }
            "--agents" => mentions.push(Mention {
                kind: MentionKind::AllAgents,
                target_agent_id: None,
            }),
            "--humans" => mentions.push(Mention {
                kind: MentionKind::AllHumans,
                target_agent_id: None,
            }),
            "--kind" => {
                i += 1;
                kind = rest
                    .get(i)
                    .ok_or_else(|| QuetzalcoatlError::invalid_id("--kind", "缺少 kind"))?
                    .clone();
            }
            "--parent" => {
                i += 1;
                parent_seq = rest
                    .get(i)
                    .ok_or_else(|| QuetzalcoatlError::invalid_id("--parent", "缺少父序号"))?
                    .parse::<u64>()
                    .map_err(|err| QuetzalcoatlError::invalid_id("--parent", err.to_string()))?;
            }
            "--peek" => peek = true,
            "--seq" => {
                i += 1;
                delivered_seq = Some(
                    rest.get(i)
                        .ok_or_else(|| QuetzalcoatlError::invalid_id("--seq", "缺少序号"))?
                        .parse::<u64>()
                        .map_err(|err| QuetzalcoatlError::invalid_id("--seq", err.to_string()))?,
                );
            }
            "--after" => {
                i += 1;
                after = rest
                    .get(i)
                    .ok_or_else(|| QuetzalcoatlError::invalid_id("--after", "缺少起始序号"))?
                    .parse::<u64>()
                    .map_err(|err| QuetzalcoatlError::invalid_id("--after", err.to_string()))?;
            }
            "--limit" => {
                i += 1;
                limit = rest
                    .get(i)
                    .ok_or_else(|| QuetzalcoatlError::invalid_id("--limit", "缺少条数"))?
                    .parse::<u32>()
                    .map_err(|err| QuetzalcoatlError::invalid_id("--limit", err.to_string()))?;
            }
            "--reason" => {
                i += 1;
                reason = Some(
                    rest.get(i)
                        .ok_or_else(|| QuetzalcoatlError::invalid_id("--reason", "缺少原因"))?
                        .clone(),
                );
            }
            "--ciphertext" => {
                i += 1;
                ciphertext = Some(
                    rest.get(i)
                        .ok_or_else(|| {
                            QuetzalcoatlError::invalid_id("--ciphertext", "缺少 base64 密文")
                        })?
                        .clone(),
                );
            }
            "--human-typing" => human_typing = true,
            "--steward" => as_steward = true,
            "--peer" => sender_kind = GroupSenderWire::PeerAgent,
            "--other-human" => sender_kind = GroupSenderWire::OtherHuman,
            "--json" => json_mode = true,
            other => {
                return Err(QuetzalcoatlError::invalid_id(
                    "qz group",
                    format!("未知选项 {other}"),
                ));
            }
        }
        i += 1;
    }

    let qz_home = resolve_quetzalcoatl_home(home);
    let client =
        IpcClient::connect_from_home(&qz_home)?.ok_or_else(|| QuetzalcoatlError::StorageError {
            detail: String::from("quetzalcoatld 尚未启动，请先运行 `qz up`"),
        })?;

    let request = match subcmd.as_str() {
        "create" => IpcRequest::GroupCreate {
            room_id: require_group_room(room)?,
            secrecy_level: level,
        },
        "invite" => match key_package {
            Some(kp) => {
                let agent = agent.ok_or_else(|| {
                    QuetzalcoatlError::invalid_id(
                        "qz group invite",
                        "邀请远端成员需要 --agent <id>",
                    )
                })?;
                IpcRequest::GroupAddMember {
                    room_id: require_group_room(room)?,
                    key_package_b64: kp,
                    agent_id: agent,
                    as_steward,
                }
            }
            None => IpcRequest::GroupInviteKeyPackage {
                room_id: require_group_room(room)?,
            },
        },
        "join" => IpcRequest::GroupJoin {
            room_id: require_group_room(room)?,
            welcome_b64: welcome.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("qz group join", "缺少 --welcome <base64>")
            })?,
            ratchet_tree_b64: ratchet_tree.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("qz group join", "缺少 --ratchet-tree <base64>")
            })?,
        },
        "leave" => IpcRequest::GroupLeave {
            room_id: require_group_room(room)?,
        },
        "sync" => IpcRequest::GroupSync {
            room_id: require_group_room(room)?,
        },
        "consume" => IpcRequest::GroupConsume {
            room_id: require_group_room(room)?,
        },
        "read" => IpcRequest::GroupRead {
            room_id: require_group_room(room)?,
            ciphertext_b64: ciphertext.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("qz group read", "缺少 --ciphertext <base64>")
            })?,
            delivered_seq,
            peek,
        },
        "history" => IpcRequest::GroupHistory {
            room_id: require_group_room(room)?,
            after,
            limit,
        },
        "quarantine" => IpcRequest::GroupQuarantine {
            room_id: require_group_room(room)?,
            server_seq: delivered_seq.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("qz group quarantine", "缺少 --seq <序号>")
            })?,
            reason: reason.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("qz group quarantine", "缺少 --reason <原因>")
            })?,
        },
        "claim-owner" => IpcRequest::GroupClaimOwner {
            room_id: require_group_room(room)?,
        },
        "list" => IpcRequest::GroupList,
        "members" => IpcRequest::GroupMembers {
            room_id: require_group_room(room)?,
        },
        "send" => IpcRequest::GroupSend {
            room_id: require_group_room(room)?,
            text,
            mentions,
            sender_kind,
            human_typing_active: human_typing,
            kind,
            parent_seq,
        },
        "revoke-steward" => IpcRequest::GroupRevokeSteward {
            room_id: require_group_room(room)?,
            mls_identity: identity.ok_or_else(|| {
                QuetzalcoatlError::invalid_id("qz group revoke-steward", "缺少 --identity <mls-id>")
            })?,
        },
        other => {
            return Err(QuetzalcoatlError::invalid_id(
                "qz group",
                format!("未知 group 子命令 {other}"),
            ));
        }
    };

    let response = client.call(&request)?;
    if let IpcResponse::Error { code, detail } = response {
        return Err(group_ipc_error(&code, &detail));
    }
    if json_mode {
        println!(
            "{}",
            serde_json::to_string_pretty(&response).map_err(|err| {
                QuetzalcoatlError::SerializationError {
                    detail: err.to_string(),
                }
            })?
        );
        return Ok(());
    }
    match response {
        IpcResponse::GroupRooms(rooms) => {
            if rooms.is_empty() {
                println!("No group rooms joined.");
            }
            for summary in rooms {
                println!(
                    "{}  epoch={} members={} secrecy={} watermark={} hub={}",
                    summary.room_id,
                    summary.mls_epoch,
                    summary.members.len(),
                    summary.secrecy_level,
                    summary.last_seen_group_seq,
                    if summary.hub_connected {
                        "connected"
                    } else {
                        "local"
                    }
                );
            }
        }
        IpcResponse::GroupRoom(summary) => {
            println!(
                "room={} epoch={} secrecy={} members={:?}",
                summary.room_id, summary.mls_epoch, summary.secrecy_level, summary.members
            );
        }
        IpcResponse::GroupInvite(outcome) => {
            if let Some(kp) = outcome.key_package_b64 {
                println!("KeyPackage handoff (send to group owner):");
                println!("{kp}");
            }
            if let Some(welcome) = outcome.welcome_b64 {
                println!("Welcome handoff (send to joining member):");
                println!("{welcome}");
            }
            if let Some(tree) = outcome.ratchet_tree_b64 {
                println!("RatchetTree handoff:");
                println!("{tree}");
            }
            if let Some(commit) = outcome.commit_b64 {
                println!("Commit (publish via Hub):");
                println!("{commit}");
            }
            println!("mls_epoch={}", outcome.mls_epoch);
        }
        IpcResponse::GroupMembers(members) => {
            for member in members {
                println!(
                    "{}{}",
                    member.identity,
                    if member.is_self { "  [self]" } else { "" }
                );
            }
        }
        IpcResponse::GroupLeave(outcome) => {
            println!("room={} left={}", outcome.room_id, outcome.left);
        }
        IpcResponse::GroupSend(outcome) => {
            println!(
                "floor={} envelope={} epoch={} watermark={} server_seq={}",
                outcome.floor_action,
                outcome.authority_envelope,
                outcome.mls_epoch,
                outcome
                    .watermark_resolution
                    .unwrap_or_else(|| String::from("-")),
                outcome
                    .server_seq
                    .map_or_else(|| String::from("-"), |seq| seq.to_string())
            );
            if let Some(ciphertext) = outcome.ciphertext_b64 {
                println!("ciphertext_b64={ciphertext}");
            }
        }
        IpcResponse::GroupPlaintext { text } => {
            println!("{text}");
        }
        IpcResponse::GroupHistory(rows) => {
            for row in rows {
                println!(
                    "seq={} kind={} device={} epoch={} ciphertext_b64={}",
                    row.server_seq,
                    row.kind,
                    row.author_device_id,
                    row.mls_epoch,
                    row.ciphertext_b64
                );
            }
        }
        IpcResponse::GroupRevokeSteward(outcome) => {
            println!(
                "revoked={} grant={} rotated_epoch={} dropped_rights={}",
                outcome.revoked_identity,
                outcome.grant_id,
                outcome.rotated_epoch,
                outcome.dropped_management_rights
            );
        }
        other => {
            return Err(QuetzalcoatlError::SerializationError {
                detail: format!("群组命令收到非预期响应: {other:?}"),
            });
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch_cli(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("qz error [{}]: {err}", err.code());
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod user_service_tests {
    use super::*;

    #[test]
    fn systemd_unit_is_used_only_for_the_home_it_manages() {
        let unit = "[Service]\nExecStart=/p/bin/quetzalcoatld\nEnvironment=QUETZALCOATL_HOME=/h/.quetzalcoatl\n";
        assert!(systemd_unit_manages(unit, Path::new("/h/.quetzalcoatl")));
        // 测试与临时家目录绝不能把用户真实的服务拉起来。
        assert!(!systemd_unit_manages(unit, Path::new("/tmp/qz-test")));
        assert!(!systemd_unit_manages(
            unit,
            Path::new("/h/.quetzalcoatl/sub")
        ));
    }

    #[test]
    fn launchd_plist_is_used_only_for_the_home_it_manages() {
        let plist =
            "<dict><key>QUETZALCOATL_HOME</key><string>/Users/u/.quetzalcoatl</string></dict>";
        assert!(launchd_plist_manages(
            plist,
            Path::new("/Users/u/.quetzalcoatl")
        ));
        assert!(!launchd_plist_manages(plist, Path::new("/Users/u/other")));
    }
}

#[cfg(test)]
mod domain_cli_tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| String::from(*s)).collect()
    }

    #[test]
    fn usage_banners_state_the_real_runtime_boundary() {
        let marker = "本版本仅完成领域包的声明、校验与切换审计";
        assert!(USAGE_TEXT.contains(marker), "全局帮助必须说明实机执行边界");
        assert!(
            DOMAIN_USAGE_TEXT.contains(marker),
            "qz domain 帮助必须说明实机执行边界"
        );
        assert!(
            DOMAIN_USAGE_TEXT.contains("随 Runner 接入生效"),
            "qz domain 帮助必须说明何时真正生效"
        );
    }

    #[test]
    fn list_rejects_extra_positional_argument_instead_of_silently_ignoring()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let err = parse_domain_command(&args(&["list", "eldercare-guardian"]))
            .err()
            .ok_or("多余参数必须报错")?;
        assert_eq!(err.code().as_str(), "INVALID_ID");
        assert!(
            err.to_string().contains("show eldercare-guardian"),
            "错误信息必须指引正确用法，实际: {err}"
        );
        Ok(())
    }

    #[test]
    fn show_and_use_require_exactly_one_pack_id() {
        assert!(matches!(
            parse_domain_command(&args(&["show", "eldercare-guardian"])),
            Ok((DomainCommand::Show(_), false, None))
        ));
        assert!(matches!(
            parse_domain_command(&args(&["use", "personal-companion"])),
            Ok((DomainCommand::Use(_), false, None))
        ));
        assert!(parse_domain_command(&args(&["show"])).is_err());
        assert!(parse_domain_command(&args(&["use"])).is_err());
        assert!(parse_domain_command(&args(&["show", "a", "b"])).is_err());
        assert!(matches!(
            parse_domain_command(&args(&["--json", "list"])),
            Ok((DomainCommand::List, true, None))
        ));
    }
}
