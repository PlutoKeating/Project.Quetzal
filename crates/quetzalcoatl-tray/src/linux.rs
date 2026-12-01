use std::path::PathBuf;
use std::time::Duration;

use ksni::blocking::TrayMethods as _;
use ksni::menu::StandardItem;
use ksni::{Category, Icon, MenuItem, Status, ToolTip, Tray};

use quetzalcoatl_tray::model::{TrayAction, daemon_online, perform, sibling_qz, status_text};

struct LinuxTray {
    qz: PathBuf,
    online: bool,
}

impl LinuxTray {
    fn action(&mut self, action: TrayAction) {
        if action == TrayAction::QuitTray {
            // 用户明确退出托盘；守护进程由自己的 systemd 用户服务托管，不随之停止。
            std::process::exit(0);
        }
        let _ = perform(action, &self.qz);
        self.online = daemon_online(&self.qz);
    }

    fn item(label: &str, action: TrayAction, enabled: bool) -> MenuItem<Self> {
        StandardItem {
            label: label.to_owned(),
            enabled,
            activate: Box::new(move |tray: &mut LinuxTray| tray.action(action)),
            ..Default::default()
        }
        .into()
    }
}

impl Tray for LinuxTray {
    fn id(&self) -> String {
        String::from("quetzalcoatl")
    }

    fn title(&self) -> String {
        status_text(self.online)
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn icon_name(&self) -> String {
        String::from("quetzalcoatl")
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        // ImageMagick 生成的是 RGBA；StatusNotifierItem 需要 ARGB32。
        let rgba: &[u8] = include_bytes!("../resources/quetzalcoatl-64.rgba");
        let mut data = Vec::with_capacity(rgba.len());
        for pixel in rgba.as_chunks::<4>().0 {
            data.extend_from_slice(&[pixel[3], pixel[0], pixel[1], pixel[2]]);
        }
        vec![Icon {
            width: 64,
            height: 64,
            data,
        }]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: String::from("Quetzalcoatl"),
            description: status_text(self.online),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.action(TrayAction::OpenGovernance);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            Self::item(&status_text(self.online), TrayAction::OpenGovernance, false),
            MenuItem::Separator,
            Self::item("打开治理面", TrayAction::OpenGovernance, true),
            Self::item("启动守护进程", TrayAction::StartDaemon, !self.online),
            Self::item("停止守护进程", TrayAction::StopDaemon, self.online),
            MenuItem::Separator,
            Self::item("退出托盘（守护进程继续运行）", TrayAction::QuitTray, true),
        ]
    }
}

pub fn run() -> Result<(), String> {
    let qz = sibling_qz()?;
    let tray = LinuxTray {
        online: daemon_online(&qz),
        qz,
    };
    let handle = tray.spawn().map_err(|e| format!("{e}"))?;
    loop {
        handle.update(|tray: &mut LinuxTray| {
            tray.online = daemon_online(&tray.qz);
        });
        std::thread::sleep(Duration::from_secs(5));
    }
}
