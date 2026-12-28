#[derive(Clone, Copy)]
pub enum Command {
    Open,
    Notifications,
    QuickScan,
    Quit,
}

const MENU: [(&str, Command); 4] = [
    ("Open ClamAV", Command::Open),
    ("Notifications", Command::Notifications),
    ("Quick Scan", Command::QuickScan),
    ("Quit ClamAV UI", Command::Quit),
];

const SIZE: u32 = 18;

fn icon_pixels() -> impl Iterator<Item = u8> {
    [
        "..................",
        ".......####.......",
        ".....##....##.....",
        "...##........##...",
        "..##..........##..",
        "..##..........##..",
        "..##..........##..",
        "..##........#.##..",
        "..##.......##.##..",
        "..##...#..##..##..",
        "...##..####..##...",
        "...##...##...##...",
        "....##......##....",
        ".....##....##.....",
        "......##..##......",
        ".......####.......",
        "........##........",
        "..................",
    ]
    .into_iter()
    .flat_map(str::bytes)
    .map(|pixel| if pixel == b'#' { 255 } else { 0 })
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use tray_icon::{
        Icon, TrayIcon, TrayIconBuilder,
        menu::{Menu, MenuEvent, MenuId, MenuItem},
    };

    pub struct Tray {
        count: std::cell::Cell<usize>,
        _icon: TrayIcon,
        items: Vec<(MenuId, Command)>,
    }

    impl Tray {
        pub fn new() -> anyhow::Result<Self> {
            let menu = Menu::new();
            let mut items = Vec::new();
            for (label, command) in MENU {
                let item = MenuItem::new(label, true, None);
                menu.append(&item)?;
                items.push((item.id().clone(), command));
            }
            let pixels = icon_pixels().flat_map(|alpha| [0, 0, 0, alpha]).collect();
            let icon = TrayIconBuilder::new()
                .with_tooltip("ClamAV")
                .with_icon_templated(Icon::from_rgba(pixels, SIZE, SIZE)?)
                .with_menu(Box::new(menu))
                .build()?;
            Ok(Self {
                count: Default::default(),
                _icon: icon,
                items,
            })
        }

        pub fn unread(&self, count: usize) {
            if self.count.replace(count) != count {
                self._icon.set_title((count > 0).then(|| count.to_string()));
            }
        }
        pub fn available(&self) -> bool {
            true
        }

        pub fn next_command(&self) -> Option<Command> {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if let Some((_, command)) = self.items.iter().find(|(id, _)| id == &event.id) {
                    return Some(*command);
                }
            }
            None
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use ksni::{MenuItem, blocking::TrayMethods, menu::StandardItem};
    use std::sync::mpsc;

    struct Indicator(mpsc::Sender<Command>, usize);

    impl ksni::Tray for Indicator {
        const MENU_ON_ACTIVATE: bool = true;

        fn id(&self) -> String {
            "clamd-ui".into()
        }

        fn title(&self) -> String {
            "ClamAV".into()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            vec![ksni::Icon {
                width: SIZE as i32,
                height: SIZE as i32,
                data: icon_pixels()
                    .flat_map(|alpha| [alpha, 80, 129, 240])
                    .collect(),
            }]
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            MENU.into_iter()
                .map(|(label, command)| {
                    StandardItem {
                        label: if matches!(command, Command::Notifications) && self.1 > 0 {
                            format!("Notifications ({})", self.1)
                        } else {
                            label.into()
                        },
                        activate: Box::new(move |tray: &mut Self| {
                            let _ = tray.0.send(command);
                        }),
                        ..Default::default()
                    }
                    .into()
                })
                .collect()
        }

        fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
            false
        }
    }

    pub struct Tray {
        count: std::cell::Cell<usize>,
        handle: ksni::blocking::Handle<Indicator>,
        commands: mpsc::Receiver<Command>,
    }

    impl Tray {
        pub fn new() -> anyhow::Result<Self> {
            let (sender, commands) = mpsc::channel();
            let handle = Indicator(sender, 0).spawn()?;
            Ok(Self {
                count: Default::default(),
                handle,
                commands,
            })
        }

        pub fn unread(&self, count: usize) {
            if self.count.replace(count) != count {
                let _ = self.handle.update(|tray| tray.1 = count);
            }
        }
        pub fn available(&self) -> bool {
            !self.handle.is_closed()
        }

        pub fn next_command(&self) -> Option<Command> {
            self.commands.try_recv().ok()
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            let _ = self.handle.shutdown();
        }
    }
}

pub use platform::Tray;
