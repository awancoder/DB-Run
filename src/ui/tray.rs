use std::sync::Arc;

use dbrun::{
    core::config::EngineId,
    i18n::{self, Language, t},
    tf,
};
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::mpsc::UnboundedSender;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{SW_HIDE, SW_RESTORE, ShowWindowAsync},
};

use super::worker::Event;

const OPEN: &str = "dbrun-tray-open";
const QUIT: &str = "dbrun-tray-quit";
const TOGGLE: &str = "dbrun-tray-toggle:";

/// Satu baris database di menu tray.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub id: EngineId,
    pub label: String,
    pub running: bool,
    pub enabled: bool,
}

/// Ikon tray yang selalu ada. Menunya mengikuti database yang terpasang dan status jalannya.
pub struct Tray {
    icon: TrayIcon,
    shown: Option<Vec<Entry>>,
    /// Bahasa saat menu terakhir dibangun; menu dibangun ulang bila bahasa berubah.
    language: Language,
}

impl Tray {
    pub fn new() -> Result<Self, String> {
        let icon = Icon::from_rgba(include_bytes!("tray.rgba").to_vec(), 32, 32)
            .map_err(|error| error.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("DB Run")
            .with_icon(icon)
            .with_menu(Box::new(build_menu(&[])?))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            shown: None,
            language: i18n::current(),
        })
    }

    /// Bangun ulang menu hanya bila isi atau bahasanya berubah.
    pub fn sync(&mut self, entries: Vec<Entry>) {
        let language = i18n::current();
        if self.shown.as_ref() == Some(&entries) && self.language == language {
            return;
        }
        if let Ok(menu) = build_menu(&entries) {
            self.icon.set_menu(Some(Box::new(menu)));
            let running = entries.iter().filter(|entry| entry.running).count();
            let _ = self
                .icon
                .set_tooltip(Some(tf!("DB Run · {running} running", running = running)));
            self.shown = Some(entries);
            self.language = language;
        }
    }
}

fn build_menu(entries: &[Entry]) -> Result<Menu, String> {
    let error = |error: tray_icon::menu::Error| error.to_string();
    let menu = Menu::new();
    if entries.is_empty() {
        menu.append(&MenuItem::new(t("No databases installed"), false, None))
            .map_err(error)?;
    }
    for entry in entries {
        let id = format!("{TOGGLE}{}", entry.id.as_str());
        menu.append(&CheckMenuItem::with_id(
            id,
            &entry.label,
            entry.enabled,
            entry.running,
            None,
        ))
        .map_err(error)?;
    }
    menu.append(&PredefinedMenuItem::separator())
        .map_err(error)?;
    menu.append(&MenuItem::with_id(OPEN, t("Open DB Run"), true, None))
        .map_err(error)?;
    menu.append(&MenuItem::with_id(QUIT, t("Quit"), true, None))
        .map_err(error)?;
    Ok(menu)
}

pub fn bind(events: UnboundedSender<Event>) {
    let menu_events = events.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let id = event.id.as_ref();
        let _ = match id {
            OPEN => menu_events.send(Event::TrayOpen),
            QUIT => menu_events.send(Event::TrayQuit),
            _ => match id
                .strip_prefix(TOGGLE)
                .and_then(|name| EngineId::ALL.into_iter().find(|id| id.as_str() == name))
            {
                Some(engine) => menu_events.send(Event::TrayToggle(engine)),
                None => return,
            },
        };
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = events.send(Event::TrayOpen);
        }
    }));
}

/// Sembunyikan jendela. Ikon tray tetap ada dan menjadi satu-satunya jalan kembali.
pub fn hide(window: &Window) -> Result<(), String> {
    let handle = hwnd(window).ok_or(t("The DB Run window is unavailable"))?;
    // The handle belongs to the live GPUI window on the application thread.
    if unsafe { ShowWindowAsync(handle, SW_HIDE) } == 0 {
        return Err(t("The DB Run window could not be hidden").into());
    }
    Ok(())
}

pub fn restore(window: &Window) {
    if let Some(handle) = hwnd(window) {
        // The handle belongs to the live GPUI window on the application thread.
        unsafe { ShowWindowAsync(handle, SW_RESTORE) };
    }
    window.activate_window();
}

fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}
