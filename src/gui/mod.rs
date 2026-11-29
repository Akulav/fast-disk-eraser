//! The window on Windows and macOS: Zed's GPUI with the system's own title bar, so the minimise,
//! maximise and close buttons are the full-size Windows 11 ones (with snap layouts) and macOS's
//! traffic lights. Light or dark like the system, in the tokens shared by Akulav's apps.

mod app;
mod theme;
mod view;

use std::borrow::Cow;

use gpui::{px, size, App, AppContext, Application, Bounds, Point, TitlebarOptions, WindowBounds, WindowOptions};

use crate::app::install::StartupInfo;
use crate::app::paths::Paths;

/// Window position and size, kept in the app folder (`window.json`) like everything else.
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedBounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    maximized: bool,
}

fn bounds_file() -> Option<std::path::PathBuf> {
    Paths::detect().ok().map(|p| p.window_file())
}

fn load_bounds(cx: &App) -> WindowBounds {
    let saved = bounds_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<SavedBounds>(&t).ok());
    match saved {
        Some(b) if b.w >= 900.0 && b.h >= 600.0 => {
            let r = Bounds { origin: Point::new(px(b.x), px(b.y)), size: size(px(b.w), px(b.h)) };
            if b.maximized {
                WindowBounds::Maximized(r)
            } else {
                WindowBounds::Windowed(r)
            }
        }
        _ => WindowBounds::Windowed(Bounds::centered(None, size(px(1120.), px(720.)), cx)),
    }
}

fn save_bounds(b: WindowBounds) {
    let (r, maximized) = match b {
        WindowBounds::Windowed(r) => (r, false),
        WindowBounds::Maximized(r) | WindowBounds::Fullscreen(r) => (r, true),
    };
    let saved = SavedBounds { x: f32::from(r.origin.x), y: f32::from(r.origin.y), w: f32::from(r.size.width), h: f32::from(r.size.height), maximized };
    if let (Some(f), Ok(json)) = (bounds_file(), serde_json::to_string(&saved)) {
        let _ = crate::app::paths::write_atomic(&f, json.as_bytes());
    }
}

pub fn run(startup: StartupInfo) {
    Application::new().run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![Cow::Borrowed(include_bytes!("../../assets/fonts/Phosphor.ttf").as_slice())]);
        let options = WindowOptions {
            window_bounds: Some(load_bounds(cx)),
            titlebar: Some(TitlebarOptions { title: Some("Fast Disk Eraser".into()), ..Default::default() }),
            window_min_size: Some(size(px(900.), px(600.))),
            app_id: Some("fast-disk-eraser".into()),
            focus: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| app::Eraser::new(startup.clone(), window, cx));
            let weak = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let may_close = weak.update(cx, |app, cx| app.on_close_requested(cx)).unwrap_or(true);
                if may_close {
                    save_bounds(window.window_bounds());
                }
                may_close
            });
            view
        });
        if let Err(e) = opened {
            eprintln!("Fast Disk Eraser could not open its window: {e:#}");
            cx.quit();
            return;
        }
        // Closing the (only) window ends the app.
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
