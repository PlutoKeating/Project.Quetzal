use std::cell::RefCell;
use std::path::PathBuf;

use native_windows_derive::NwgUi;
use native_windows_gui as nwg;
use nwg::NativeUi as _;

use quetzalcoatl_tray::model::{TrayAction, daemon_online, perform, sibling_qz, status_text};

/// 原生 Win32 托盘：消息窗口接收鼠标事件，菜单由 Windows 自己绘制。
#[derive(Default, NwgUi)]
pub struct WindowsTray {
    qz: RefCell<PathBuf>,

    #[nwg_control]
    window: nwg::MessageWindow,

    #[nwg_resource(source_bin: Some(include_bytes!("../resources/quetzalcoatl.ico")))]
    icon: nwg::Icon,

    #[nwg_control(icon: Some(&data.icon), tip: Some("Quetzalcoatl"))]
    #[nwg_events(MousePressLeftUp: [WindowsTray::open], OnContextMenu: [WindowsTray::show_menu])]
    tray: nwg::TrayNotification,

    #[nwg_control(parent: window, popup: true)]
    menu: nwg::Menu,

    #[nwg_control(parent: menu, text: "守护进程状态见图标提示", disabled: true)]
    status_item: nwg::MenuItem,

    #[nwg_control(parent: menu, text: "打开治理面")]
    #[nwg_events(OnMenuItemSelected: [WindowsTray::open])]
    open_item: nwg::MenuItem,

    #[nwg_control(parent: menu, text: "启动守护进程")]
    #[nwg_events(OnMenuItemSelected: [WindowsTray::start])]
    start_item: nwg::MenuItem,

    #[nwg_control(parent: menu, text: "停止守护进程")]
    #[nwg_events(OnMenuItemSelected: [WindowsTray::stop])]
    stop_item: nwg::MenuItem,

    #[nwg_control(parent: menu, text: "退出托盘（守护进程继续运行）")]
    #[nwg_events(OnMenuItemSelected: [WindowsTray::quit])]
    quit_item: nwg::MenuItem,
}

impl WindowsTray {
    fn open(&self) {
        let _ = perform(TrayAction::OpenGovernance, self.qz.borrow().as_path());
    }

    fn start(&self) {
        let _ = perform(TrayAction::StartDaemon, self.qz.borrow().as_path());
        self.refresh();
    }

    fn stop(&self) {
        let _ = perform(TrayAction::StopDaemon, self.qz.borrow().as_path());
        self.refresh();
    }

    fn quit(&self) {
        // 只结束托盘进程；守护进程由登录任务托管。
        nwg::stop_thread_dispatch();
    }

    fn refresh(&self) {
        let online = daemon_online(self.qz.borrow().as_path());
        let text = status_text(online);
        self.tray.set_tip(&text);
        self.start_item.set_enabled(!online);
        self.stop_item.set_enabled(online);
    }

    fn show_menu(&self) {
        self.refresh();
        let (x, y) = nwg::GlobalCursor::position();
        self.menu.popup(x, y);
    }
}

pub fn run() -> Result<(), String> {
    nwg::init().map_err(|e| format!("初始化 Win32 托盘失败: {e}"))?;
    let app =
        WindowsTray::build_ui(Default::default()).map_err(|e| format!("创建托盘失败: {e}"))?;
    let qz = sibling_qz()?;
    *app.qz.borrow_mut() = qz;
    app.refresh();
    nwg::dispatch_thread_events();
    Ok(())
}
