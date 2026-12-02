//! 自訂標題列的視窗操作（視窗沒有系統外框）：拖曳、縮小、放大／還原、關閉、從邊緣調整大小。

use slint::ComponentHandle;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::window::ResizeDirection;
use slint::winit_030::{EventResult, WinitWindowAccessor};

use crate::{AppWindow, WindowCtl};

pub fn init(ui: &AppWindow) {
    let ctl = ui.global::<WindowCtl>();


    let w = ui.as_weak();
    ctl.on_drag(move || {
        if let Some(ui) = w.upgrade() {
            ui.window().with_winit_window(|win| {
                let _ = win.drag_window();
            });
        }
    });

    let w = ui.as_weak();
    ctl.on_minimize(move || {
        if let Some(ui) = w.upgrade() {
            ui.window().set_minimized(true);
        }
    });

    let w = ui.as_weak();
    ctl.on_toggle_maximize(move || {
        if let Some(ui) = w.upgrade() {
            let maximized = !ui.window().is_maximized();
            ui.window().set_maximized(maximized);
            ui.global::<WindowCtl>().set_maximized(maximized);
        }
    });

    ctl.on_close(|| {
        let _ = slint::quit_event_loop();
    });

    let w = ui.as_weak();
    ctl.on_resize(move |direction| {
        let Some(direction) = resize_direction(direction) else {
            return;
        };
        if let Some(ui) = w.upgrade() {
            ui.window().with_winit_window(|win| {
                let _ = win.drag_resize_window(direction);
            });
        }
    });

    // 用系統操作（Win+↑、拖到螢幕頂端）放大或還原時，同步按鈕圖示與邊框。
    // 沒有系統外框的視窗預設是直角；Windows 11 可以請 DWM 畫成圓角（舊版 Windows 會忽略）。
    // winit 視窗在顯示時才建立，所以在收到第一個視窗事件時設定。
    let rounded = std::cell::Cell::new(false);
    let w = ui.as_weak();
    ui.window().on_winit_window_event(move |window, event| {
        if !rounded.replace(true) {
            round_corners(window);
        }
        if let WindowEvent::Resized(_) = event
            && let Some(ui) = w.upgrade()
        {
            let maximized = ui.window().is_maximized();
            let ctl = ui.global::<WindowCtl>();
            if ctl.get_maximized() != maximized {
                ctl.set_maximized(maximized);
            }
        }
        EventResult::Propagate
    });
}

#[cfg(windows)]
fn round_corners(window: &slint::Window) {
    use slint::winit_030::winit::platform::windows::{CornerPreference, WindowExtWindows};
    window.with_winit_window(|win| win.set_corner_preference(CornerPreference::Round));
}

#[cfg(not(windows))]
fn round_corners(_: &slint::Window) {}

fn resize_direction(index: i32) -> Option<ResizeDirection> {
    Some(match index {
        0 => ResizeDirection::North,
        1 => ResizeDirection::South,
        2 => ResizeDirection::West,
        3 => ResizeDirection::East,
        4 => ResizeDirection::NorthWest,
        5 => ResizeDirection::NorthEast,
        6 => ResizeDirection::SouthWest,
        7 => ResizeDirection::SouthEast,
        _ => return None,
    })
}
