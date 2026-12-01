#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

fn main() {
    if std::env::var_os("QUETZALCOATL_TRAY_NO_UI").is_some() {
        // CI 自检：不接触桌面会话，只验证状态与动作映射可以构造。
        println!("{}", quetzalcoatl_tray::model::status_text(false));
        println!("{}", quetzalcoatl_tray::model::status_text(true));
        return;
    }
    #[cfg(target_os = "linux")]
    if let Err(error) = linux::run() {
        eprintln!("Quetzalcoatl 托盘未启动：{error}");
    }
    #[cfg(windows)]
    if let Err(error) = windows::run() {
        eprintln!("Quetzalcoatl 托盘未启动：{error}");
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    eprintln!("Quetzalcoatl 托盘目前只支持 Linux 与 Windows");
}
