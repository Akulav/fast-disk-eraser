//! Drawing the window: sidebar, the four pages, the running-job and result screens, dialogs and
//! toasts. Keys: Ctrl+O add files, Ctrl+Shift+O add a folder, Ctrl+V add copied paths, Ctrl+1…4
//! pages, Ctrl+Enter erase / wipe, Enter confirm, Esc close a dialog or the result.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, img, prelude::*, px, AnyElement, ClickEvent, Context, Div, ExternalPaths, FontWeight, Image, ImageFormat, KeyDownEvent,
    MouseButton, Rgba, SharedString, Stateful, Window,
};

use super::app::{plural, short_path, Confirm, Eraser, Page, Tone, UpdateState, HOLD_FOR, TOAST_LIFE};
use super::theme::*;
use crate::app::install::{self, Offer};
use crate::app::settings::JobKind;
use crate::app::update;
use crate::core::media::{MediaKind, Strategy};
use crate::core::method::Method;
use crate::core::{format_bytes, format_duration};

fn app_icon() -> Arc<Image> {
    static ICON: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/icon.png").to_vec()))).clone()
}

fn s(text: impl Into<String>) -> SharedString {
    SharedString::from(text.into())
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

fn tone_color(t: &Theme, tone: Tone) -> Rgba {
    match tone {
        Tone::Good => t.good,
        Tone::Info => t.accent,
        Tone::Warn => t.warn,
        Tone::Bad => t.bad,
    }
}

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

/// The main action: the brand gradient's blue, white text.
fn primary(t: &Theme, id: &'static str, glyph: Option<&'static str>, label: String, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .h(px(42.))
        .px(px(18.))
        .rounded(px(R_SM))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(enabled, |d| d.bg(t.accent).text_color(t.on_accent).cursor_pointer().hover(|s| s.bg(t.accent_hover)))
        .when(!enabled, |d| d.bg(t.surface3).text_color(t.text3))
        .when_some(glyph, |d, g| d.child(icon(g, 16., if enabled { t.on_accent } else { t.text3 })))
        .child(label)
}

/// Destructive action: red.
fn danger(t: &Theme, id: &'static str, glyph: &'static str, label: &str, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .h(px(40.))
        .px(px(16.))
        .rounded(px(R_SM))
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .when(enabled, |d| d.bg(alpha(t.bad, 0.12)).text_color(t.bad).border_1().border_color(alpha(t.bad, 0.35)).cursor_pointer().hover(|s| s.bg(alpha(t.bad, 0.2))))
        .when(!enabled, |d| d.bg(t.surface3).text_color(t.text3))
        .child(icon(glyph, 15., if enabled { t.bad } else { t.text3 }))
        .child(s(label))
}

/// Secondary action: surface with a hairline.
fn ghost(t: &Theme, id: impl Into<gpui::ElementId>, glyph: Option<&'static str>, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(7.))
        .h(px(34.))
        .px(px(12.))
        .rounded(px(R_SM))
        .bg(t.surface)
        .border_1()
        .border_color(t.line_strong)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text)
        .cursor_pointer()
        .hover(|s| s.bg(t.surface2))
        .when_some(glyph, |d, g| d.child(icon(g, 15., t.text2)))
        .child(s(label))
}

fn toggle(t: &Theme, on: bool) -> Div {
    div()
        .flex_shrink_0()
        .w(px(40.))
        .h(px(22.))
        .rounded(px(11.))
        .p(px(3.))
        .flex()
        .when(on, |d| d.bg(t.accent).justify_end())
        .when(!on, |d| d.bg(t.surface3).justify_start())
        .child(div().size(px(16.)).rounded(px(8.)).bg(rgb_white()))
}

fn rgb_white() -> Rgba {
    gpui::rgb(0xffffff)
}

/// A setting row: title, explanation, switch on the right. The whole row is clickable.
fn toggle_row(t: &Theme, id: &'static str, title: &str, text: &str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(14.))
        .py(px(6.))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(s(title)))
                .child(div().text_size(px(12.)).line_height(px(17.)).text_color(t.text3).child(s(text))),
        )
        .child(toggle(t, on))
}

// ---------------------------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------------------------

impl Render for Eraser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark));
        let root = div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .bg(t.bg)
            .text_color(t.text)
            .font_family(FONT)
            .text_size(px(14.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key));

        if self.install_offer != Offer::None {
            return root.child(self.install_screen(&t, cx)).child(self.toasts_view(&t)).into_any_element();
        }

        let job_here = self.job.as_ref().is_some_and(|j| matches!((j.kind, self.page), (JobKind::Files, Page::Erase) | (JobKind::FreeSpace, Page::FreeSpace)));
        let result_here = self.result.as_ref().is_some_and(|r| matches!((r.kind, self.page), (JobKind::Files, Page::Erase) | (JobKind::FreeSpace, Page::FreeSpace)));
        let content: AnyElement = if job_here {
            self.job_view(&t, cx).into_any_element()
        } else if result_here {
            self.result_view(&t, cx).into_any_element()
        } else {
            match self.page {
                Page::Erase => self.erase_page(&t, cx).into_any_element(),
                Page::FreeSpace => self.free_space_page(&t, cx).into_any_element(),
                Page::History => self.history_page(&t, cx).into_any_element(),
                Page::Settings => self.settings_page(&t, cx).into_any_element(),
            }
        };
        let max_w = match self.page {
            Page::History => 1100.,
            Page::Settings => 900.,
            _ => 1400.,
        };

        root.child(self.sidebar(&t, cx))
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .justify_center()
                    .px(px(30.))
                    .pt(px(26.))
                    .pb(px(20.))
                    // Files dropped anywhere on the pages go to the erase list.
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        this.dragging_files = false;
                        if this.job.is_none() {
                            this.add_paths(paths.paths().to_vec(), cx);
                        }
                    }))
                    .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(alpha(t.accent, 0.06)))
                    .child(div().w_full().max_w(px(max_w)).h_full().flex().flex_col().min_h(px(0.)).child(content)),
            )
            .when(self.confirm.is_some(), |d| d.child(self.confirm_view(&t, cx)))
            .when(self.show_update_dialog, |d| d.child(self.update_dialog(&t, cx)))
            .child(self.toasts_view(&t))
            .into_any_element()
    }
}

impl Eraser {
    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        if self.confirm.is_some() {
            match k.key.as_str() {
                "escape" => self.cancel_confirm(cx),
                "enter" if !self.hold_applies() => self.run_confirmed(cx),
                _ => {}
            }
            return;
        }
        if self.show_update_dialog {
            if k.key == "escape" {
                self.show_update_dialog = false;
                cx.notify();
            }
            return;
        }
        let busy = self.job.is_some();
        match (ctrl, shift, k.key.as_str()) {
            (false, _, "escape") if self.result.is_some() && !busy => {
                self.result = None;
                cx.notify();
            }
            (true, false, "o") if !busy => self.pick_files(cx),
            (true, true, "o") if !busy => self.pick_folders(cx),
            (true, false, "v") if !busy => self.paste_paths(cx),
            (true, false, "1") => self.go(Page::Erase, cx),
            (true, false, "2") => self.go(Page::FreeSpace, cx),
            (true, false, "3") => self.go(Page::History, cx),
            (true, false, "4") => self.go(Page::Settings, cx),
            (true, false, "enter") if !busy => match self.page {
                Page::Erase if !self.queue.is_empty() => self.ask(Confirm::Erase, cx),
                Page::FreeSpace => {
                    if let Some(d) = self.selected_drive().cloned().filter(|d| !d.read_only && d.available > 0) {
                        self.ask(Confirm::FreeSpace(d), cx);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    // -----------------------------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------------------------

    fn sidebar(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let busy_kind = self.job.as_ref().map(|j| j.kind);
        let items = [
            (Page::Erase, ph::FILE_X, "Erase files", "nav-erase"),
            (Page::FreeSpace, ph::HARD_DRIVES, "Wipe free space", "nav-free"),
            (Page::History, ph::CLOCK_COUNTER_CLOCKWISE, "History", "nav-history"),
            (Page::Settings, ph::GEAR_SIX, "Settings", "nav-settings"),
        ];
        let nav = items.into_iter().map(|(page, glyph, label, id)| {
            let active = self.page == page;
            let running = matches!((busy_kind, page), (Some(JobKind::Files), Page::Erase) | (Some(JobKind::FreeSpace), Page::FreeSpace));
            let badge = match page {
                Page::Erase if !self.queue.is_empty() => Some(self.queue.len().min(99).to_string()),
                Page::Settings if matches!(self.update, UpdateState::Available(_) | UpdateState::Ready { .. }) => Some("1".into()),
                _ => None,
            };
            div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(40.))
                .px(px(12.))
                .rounded(px(R_SM))
                .cursor_pointer()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .when(active, |d| d.bg(alpha(t.accent, 0.12)).text_color(t.accent))
                .when(!active, |d| d.text_color(t.text2).hover(|s| s.bg(t.surface2)))
                .when(active, |d| d.child(div().absolute().left(px(0.)).top(px(12.)).w(px(3.)).h(px(16.)).rounded(px(2.)).bg(t.accent)))
                .child(icon(glyph, 18., if active { t.accent } else { t.text3 }))
                .child(div().flex_1().child(s(label)))
                .when(running, |d| d.child(div().size(px(8.)).rounded(px(4.)).bg(t.accent)))
                .when_some(badge.filter(|_| !running), |d, b| {
                    d.child(div().px(px(7.)).h(px(20.)).rounded(px(10.)).bg(t.accent).text_color(t.on_accent).text_size(px(11.)).font_weight(FontWeight::BOLD).flex().items_center().child(b))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go(page, cx)))
        });

        let chip = match &self.update {
            UpdateState::Available(i) => Some((format!("Update {} available", i.version), t.warn)),
            UpdateState::Downloading { done, total } => Some((if *total > 0 { format!("Downloading {:.0}%", *done as f32 * 100.0 / *total as f32) } else { "Downloading update…".into() }, t.accent)),
            UpdateState::Ready { .. } => Some(("Restart to update".into(), t.good)),
            _ => None,
        };

        div()
            .flex_shrink_0()
            .w(px(244.))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(14.))
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(4.))
                    .pb(px(14.))
                    .mb(px(8.))
                    .border_b_1()
                    .border_color(t.line)
                    .child(img(app_icon()).size(px(34.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).text_color(t.text).child("Fast Disk Eraser"))
                            .child(div().text_size(px(11.5)).text_color(t.text3).child("made by Akulav")),
                    ),
            )
            .children(nav)
            .child(div().flex_1())
            .when_some(chip, |d, (text, color)| {
                d.child(
                    div()
                        .id("update-chip")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(R_SM))
                        .bg(alpha(color, 0.12))
                        .text_color(color)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child(icon(ph::ARROW_CIRCLE_UP, 15., color))
                        .child(text)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.show_update_dialog = true;
                            cx.notify();
                        })),
                )
            })
            .child(div().px(px(4.)).pt(px(8.)).text_size(px(11.5)).text_color(t.text3).child(s(format!("Version {}  ·  Ctrl+1–4 pages", update::CURRENT_VERSION))))
    }

    // -----------------------------------------------------------------------------------------
    // Shared bits
    // -----------------------------------------------------------------------------------------

    /// The method list on both erase pages. `flash`: the drive is an SSD (extra passes = wear).
    fn method_card(&self, t: &Theme, free: bool, flash: bool, cx: &mut Context<Self>) -> Div {
        let current = if free { self.settings.free_method } else { self.settings.method };
        let rows = Method::ALL.into_iter().enumerate().map(|(i, m)| {
            let selected = current == m;
            let passes = if m.pass_count() == 1 { "1 pass".to_string() } else { format!("{} passes", m.pass_count()) };
            let title = if m == Method::Random { format!("{}  ·  recommended", m.name()) } else { m.name().to_string() };
            let worn = flash && m.pass_count() > 1;
            div()
                .id(("method", i + if free { 100 } else { 0 }))
                .flex()
                .gap(px(12.))
                .p(px(10.))
                .rounded(px(R_SM))
                .cursor_pointer()
                .when(selected, |d| d.bg(alpha(t.accent, 0.1)).border_1().border_color(alpha(t.accent, 0.45)))
                .when(!selected, |d| d.border_1().border_color(gpui::transparent_black()).hover(|s| s.bg(t.surface2)))
                .child(
                    div()
                        .mt(px(2.))
                        .size(px(18.))
                        .flex_shrink_0()
                        .rounded(px(9.))
                        .border_2()
                        .border_color(if selected { t.accent } else { t.line_strong })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |d| d.child(div().size(px(8.)).rounded(px(4.)).bg(t.accent))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().flex_1().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(title))
                                .child(div().text_size(px(11.5)).text_color(if worn { t.warn } else { t.text3 }).child(passes)),
                        )
                        .child(div().text_size(px(12.)).text_color(t.text3).child(s(m.description())))
                        .when(worn && selected, |d| d.child(div().text_size(px(12.)).text_color(t.warn).child("On this SSD the extra passes only add wear; one random pass erases just as well."))),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if free {
                        this.settings.free_method = m;
                    } else {
                        this.settings.method = m;
                    }
                    this.save_settings();
                    cx.notify();
                }))
        });
        card(t).child(card_title(t, ph::SLIDERS, "Method")).child(div().flex().flex_col().gap(px(2.)).children(rows))
    }

    fn two_columns(&self, left: impl IntoElement, right: impl IntoElement) -> Div {
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .gap(px(22.))
            .child(div().flex_1().min_w(px(0.)).h_full().flex().flex_col().child(left))
            .child(div().id("side").w(px(400.)).flex_shrink_0().h_full().overflow_y_scroll().child(div().flex().flex_col().gap(px(12.)).pb(px(8.)).child(right)))
    }

    // -----------------------------------------------------------------------------------------
    // Erase files
    // -----------------------------------------------------------------------------------------

    fn erase_page(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let toolbar = div()
            .flex()
            .gap(px(8.))
            .mb(px(10.))
            .child(ghost(t, "add-files", Some(ph::FILE_PLUS), "Add files").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx))))
            .child(ghost(t, "add-folder", Some(ph::FOLDER_PLUS), "Add folder").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_folders(cx))))
            .child(ghost(t, "paste", Some(ph::CLIPBOARD_TEXT), "Paste path").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.paste_paths(cx))))
            .child(div().flex_1())
            .when(!self.queue.is_empty(), |d| d.child(ghost(t, "clear", Some(ph::X), "Clear list").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_queue(cx)))));

        let list: AnyElement = if self.queue.is_empty() {
            div()
                .id("dropzone")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(R_LG))
                .border_2()
                .border_dashed()
                .border_color(t.line_strong)
                .bg(t.surface)
                .cursor_pointer()
                .hover(|s| s.bg(t.surface2).border_color(alpha(t.accent, 0.6)))
                .drag_over::<ExternalPaths>({
                    let a = t.accent;
                    move |s, _, _, _| s.border_color(a).bg(alpha(a, 0.08))
                })
                .child(div().size(px(68.)).rounded(px(34.)).bg(alpha(t.accent, 0.12)).flex().items_center().justify_center().mb(px(10.)).child(icon(ph::FILE_ARROW_DOWN, 32., t.accent)))
                .px(px(24.))
                .text_center()
                .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).child("Drop files and folders here"))
                .child(div().text_size(px(13.)).text_color(t.text2).child("or click to choose files"))
                .child(div().text_size(px(12.)).text_color(t.text3).child("Ctrl+O files  ·  Ctrl+Shift+O a folder  ·  Ctrl+V a copied path"))
                .child(div().mt(px(6.)).text_size(px(12.)).text_color(t.text3).child("Nothing is erased until you confirm"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)))
                .into_any_element()
        } else {
            let rows = self.queue.iter().enumerate().map(|(i, item)| {
                let glyph = if item.is_dir { ph::FOLDER_SIMPLE } else { ph::FILE };
                let color = if item.is_dir { t.warn } else { t.accent };
                let name = item.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| item.path.display().to_string());
                let parent = item.path.parent().map(short_path).unwrap_or_default();
                let size = match item.size {
                    Some((b, f)) if item.is_dir => format!("{} · {}", format_bytes(b), plural(f, "file")),
                    Some((b, _)) => format_bytes(b),
                    None => "measuring…".into(),
                };
                div()
                    .id(("q", i))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(54.))
                    .px(px(10.))
                    .rounded(px(R_SM))
                    .hover(|s| s.bg(t.surface2))
                    .child(div().size(px(34.)).flex_shrink_0().rounded(px(8.)).bg(alpha(color, 0.14)).flex().items_center().justify_center().child(icon(glyph, 18., color)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(name))
                            .child(div().text_size(px(11.5)).text_color(t.text3).truncate().child(parent)),
                    )
                    .child(div().flex_shrink_0().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.text2).child(size))
                    .child(
                        div()
                            .id(("rm", i))
                            .size(px(28.))
                            .flex_shrink_0()
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(t.bad, 0.15)))
                            .child(icon(ph::X, 14., t.text3))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.remove_from_queue(i, cx))),
                    )
            });
            div()
                .id("queue")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .p(px(6.))
                .rounded(px(R_LG))
                .bg(t.surface)
                .border_1()
                .border_color(t.line)
                .drag_over::<ExternalPaths>({
                    let a = t.accent;
                    move |s, _, _, _| s.border_color(a)
                })
                .child(div().flex().flex_col().children(rows))
                .into_any_element()
        };

        let bytes: u64 = self.queue.iter().filter_map(|q| q.size.map(|s| s.0)).sum();
        let files: u64 = self.queue.iter().filter_map(|q| q.size.map(|s| s.1)).sum();
        let measuring = self.queue.iter().any(|q| q.size.is_none());
        let strategy = self.queue_strategy();
        let flash = self.queue_media.as_ref().is_some_and(|(_, m)| m.kind.is_flash() || m.removable_bus);
        let n = self.queue.len();
        let dots = || "…".to_string();

        let options = card(t)
            .child(card_title(t, ph::GEAR_SIX, "Options"))
            .child(toggle_row(t, "verify", "Verify", "Read the last pass back to make sure the disk really stored it.", self.settings.verify).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.settings.verify = !this.settings.verify;
                this.save_settings();
                cx.notify();
            })))
            .child(toggle_row(t, "rename", "Scramble names", "Rename to random names before deleting, so the old name can't be recovered either.", self.settings.rename).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.settings.rename = !this.settings.rename;
                    this.save_settings();
                    cx.notify();
                },
            )));

        let summary = card(t)
            .child(
                div()
                    .flex()
                    .gap(px(18.))
                    .child(stat(t, "Selected", if measuring { dots() } else { format_bytes(bytes) }))
                    .child(stat(t, "Files", if measuring { dots() } else { files.to_string() }))
                    .child(stat(t, "Written", if measuring { dots() } else { format_bytes(crate::core::erase::span(bytes) * self.settings.method.pass_count() as u64) })),
            )
            .child(
                primary(t, "erase", (n > 0).then_some(ph::LIGHTNING), if n == 0 { "Add something to erase".into() } else { format!("Erase {}", plural(n as u64, "item")) }, n > 0)
                    .w_full()
                    .h(px(46.))
                    .when(n > 0, |d| d.bg(gpui::linear_gradient(135., gpui::linear_color_stop(t.brand_a, 0.), gpui::linear_color_stop(t.brand_b, 1.))))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if !this.queue.is_empty() {
                            this.ask(Confirm::Erase, cx);
                        }
                    })),
            );

        let drive_note = match (&self.queue_media, &strategy) {
            (Some((_, m)), Some(st)) => Some(callout(t, if m.kind == MediaKind::Hdd { ph::HARD_DRIVE } else { ph::LIGHTNING }, t.accent, format!("{} {}", st.note, threads_text(st)))),
            _ => None,
        };

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(header(t, "Erase files & folders", "Shred files for good", "Each byte is overwritten, the name is scrambled, then the file is deleted. Nothing is left to recover."))
            .child(self.two_columns(
                div().flex_1().min_h(px(0.)).flex().flex_col().child(toolbar).child(list),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.method_card(t, false, flash, cx))
                    .child(options)
                    .child(summary)
                    .children(drive_note)
                    .child(callout(
                        t,
                        ph::INFO,
                        t.accent,
                        "On SSDs and USB sticks the drive itself decides where data lands, so an overwrite can't be guaranteed to hit every old copy. Erasing still removes the file, and TRIM clears the blocks. For whole SSDs, full-disk encryption is the safest choice.".into(),
                    )),
            ))
    }

    // -----------------------------------------------------------------------------------------
    // Wipe free space
    // -----------------------------------------------------------------------------------------

    fn free_space_page(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let cards = self.drives.iter().enumerate().map(|(i, d)| {
            let selected = self.selected_drive.as_ref() == Some(&d.mount);
            let glyph = if d.removable || d.media.removable_bus { ph::USB } else { ph::HARD_DRIVE };
            let mut meta = vec![d.mount.display().to_string(), d.fs.clone(), d.media.kind.label().to_string()];
            if d.media.trim == Some(true) {
                meta.push("TRIM".into());
            }
            if d.system {
                meta.push("system drive".into());
            }
            if d.removable {
                meta.push("removable".into());
            }
            if d.read_only {
                meta.push("read-only".into());
            }
            let used = d.used_fraction();
            let mount = d.mount.clone();
            div()
                .id(("drive", i))
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(16.))
                .rounded(px(R_LG))
                .border_1()
                .cursor_pointer()
                .when(selected, |x| x.bg(alpha(t.accent, 0.08)).border_color(t.accent))
                .when(!selected, |x| x.bg(t.surface).border_color(t.line).hover(|s| s.bg(t.surface2)))
                .child(div().size(px(48.)).flex_shrink_0().rounded(px(12.)).bg(alpha(t.accent, if selected { 0.18 } else { 0.1 })).flex().items_center().justify_center().child(icon(glyph, 26., t.accent)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).truncate().child(d.label.clone()))
                                .when(d.system, |x| x.child(div().px(px(7.)).py(px(1.)).rounded(px(8.)).bg(alpha(t.warn, 0.15)).text_color(t.warn).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child("System"))),
                        )
                        .child(div().text_size(px(12.)).text_color(t.text3).truncate().child(meta.join("  ·  ")))
                        .child(bar(t, used, 6., if used > 0.9 { t.bad } else { t.accent }))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text2).child(format!("{} free of {}", format_bytes(d.available), format_bytes(d.total)))),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected_drive = Some(mount.clone());
                    cx.notify();
                }))
        });
        let left = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .mb(px(10.))
                    .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text2).child(plural(self.drives.len() as u64, "drive")))
                    .child(ghost(t, "refresh", Some(ph::ARROW_CLOCKWISE), "Refresh").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.refresh_drives();
                        this.ensure_polling(cx);
                    }))),
            )
            .child(
                div()
                    .id("drives")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(div().flex().flex_col().gap(px(8.)).children(cards).when(self.drives.is_empty(), |d| d.child(div().text_color(t.text3).child("No drives found.")))),
            );

        let drive = self.selected_drive().cloned();
        let flash = drive.as_ref().is_some_and(|d| d.media.kind.is_flash() || d.media.removable_bus);
        let enabled = drive.as_ref().is_some_and(|d| !d.read_only && d.available > 0);
        let options = card(t).child(card_title(t, ph::GEAR_SIX, "Options")).child(
            toggle_row(t, "mft", "Clean the file table", "Also overwrite leftovers of small deleted files, which NTFS keeps inside its file table where a normal fill never reaches.", self.settings.clean_file_table)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.settings.clean_file_table = !this.settings.clean_file_table;
                    this.save_settings();
                    cx.notify();
                })),
        );
        let summary = card(t)
            .when_some(drive.as_ref(), |c, d| {
                c.child(
                    div()
                        .flex()
                        .gap(px(18.))
                        .child(stat(t, "Free space", format_bytes(d.available)))
                        .child(stat(t, "To write", format_bytes(d.available * self.settings.free_method.pass_count() as u64)))
                        .child(stat(t, "Drive", d.media.kind.label().to_string())),
                )
            })
            .child(
                primary(t, "wipe", enabled.then_some(ph::BROOM), match &drive {
                    Some(d) => format!("Wipe free space on {}", d.mount.display()),
                    None => "Choose a drive".into(),
                }, enabled)
                .w_full()
                .h(px(46.))
                .when(enabled, |d| d.bg(gpui::linear_gradient(135., gpui::linear_color_stop(t.brand_a, 0.), gpui::linear_color_stop(t.brand_b, 1.))))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(d) = this.selected_drive().cloned().filter(|d| !d.read_only && d.available > 0) {
                        this.ask(Confirm::FreeSpace(d), cx);
                    }
                })),
            );
        let strategy = drive.as_ref().map(|d| Strategy::for_media(&d.media, 1));
        let right = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.method_card(t, true, flash, cx))
            .child(options)
            .child(summary)
            .when(drive.as_ref().is_some_and(|d| d.system), |c| {
                c.child(callout(t, ph::SHIELD_WARNING, t.warn, "This is your system drive. You can wipe its free space, but you'll be asked to confirm it separately, because programs may fail to save while it is full.".into()))
            })
            .when_some(strategy.filter(|_| flash), |c, st| {
                let trim = if st.retrim { " Afterwards the drive is asked to TRIM the freed space." } else { "" };
                c.child(callout(t, ph::LIGHTNING, t.accent, format!("This is a flash drive: its controller keeps spare blocks no program can reach, and TRIM wipes deleted blocks on its own. One random pass is plenty; more passes only wear it.{trim}")))
            })
            .child(callout(t, ph::INFO, t.accent, "Temporary fill files go into a hidden .fde-wipe folder on the drive and are deleted as soon as the wipe finishes or is cancelled. The drive is full in the meantime.".into()));

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(header(t, "Wipe free space", "Clean up what was deleted before", "Overwrites every unused block of a drive, so files deleted earlier (by any program) can't be recovered. Your files stay untouched."))
            .child(self.two_columns(left, right))
    }

    // -----------------------------------------------------------------------------------------
    // Running job and result
    // -----------------------------------------------------------------------------------------

    fn job_view(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let Some(job) = &self.job else { return div() };
        let prog = &job.progress;
        let done = prog.bytes_done.load(Relaxed);
        let total = prog.bytes_total.load(Relaxed);
        let frac = prog.fraction();
        let eta = (job.speed > 1.0 && total > done).then(|| Duration::from_secs_f64((total - done) as f64 / job.speed));
        let is_free = job.kind == JobKind::FreeSpace;
        let title = match (&job.drive, is_free) {
            (Some(d), true) => format!("Wiping {d}"),
            _ => format!("{} · {}", job.method.name(), plural(job.method.pass_count() as u64, "pass")),
        };
        let items = if is_free {
            format!("{} / {}", prog.pass.load(Relaxed).max(1), prog.passes.load(Relaxed).max(1))
        } else {
            format!("{} / {}", prog.items_done.load(Relaxed), prog.items_total.load(Relaxed))
        };
        let current = prog.current();
        let cancelling = prog.cancelled();
        div().flex_1().flex().items_center().justify_center().child(
            card(t)
                .w(px(580.))
                .p(px(28.))
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.accent).child(if is_free { "WIPING FREE SPACE" } else { "ERASING" }))
                        .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).text_center().child(title))
                        .child(div().mt(px(8.)).text_size(px(44.)).line_height(px(50.)).font_weight(FontWeight::BOLD).child(frac.map(|f| format!("{:.0}%", f * 100.0)).unwrap_or_else(|| "…".into())))
                        .child(div().text_size(px(13.)).text_color(t.text2).child(format!("{} written", format_bytes(done)))),
                )
                .child(bar(t, frac.unwrap_or(0.0), 8., t.accent))
                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.accent).text_center().child(prog.phase()))
                .when(!current.is_empty() && !is_free, |d| d.child(div().font_family(MONO).text_size(px(11.5)).text_color(t.text3).text_center().truncate().child(truncate(&short_path(std::path::Path::new(&current)), 80))))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(12.))
                        .pt(px(6.))
                        .child(stat(t, "Speed", format!("{}/s", format_bytes(job.speed as u64))))
                        .child(stat(t, "Elapsed", format_duration(job.started.elapsed())))
                        .child(stat(t, "Remaining", eta.map(format_duration).unwrap_or_else(|| "—".into())))
                        .child(stat(t, if is_free { "Pass" } else { "Items" }, items)),
                )
                .when(is_free, |d| d.child(callout(t, ph::WARNING, t.warn, "Your drive is temporarily full. That's expected: the space comes back as soon as the wipe finishes or you cancel.".into())))
                .child(div().flex().justify_center().pt(px(4.)).child(if cancelling {
                    div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text2).child("Stopping and cleaning up…").into_any_element()
                } else {
                    danger(t, "cancel-job", ph::STOP, "Cancel", true).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_job(cx))).into_any_element()
                })),
        )
    }

    fn result_view(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let Some(r) = &self.result else { return div() };
        let (glyph, color) = if r.cancelled {
            (ph::X_CIRCLE, t.warn)
        } else if r.ok {
            (ph::CHECK_CIRCLE, t.good)
        } else {
            (ph::WARNING_CIRCLE, t.bad)
        };
        let failures = (!r.failures.is_empty()).then(|| {
            let header = div()
                .id("failures")
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.bad)
                .child(icon(if self.show_failures { ph::CARET_DOWN } else { ph::CARET_RIGHT }, 14., t.bad))
                .child(format!("{} that could not be erased", plural(r.failures.len() as u64, "item")))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.show_failures = !this.show_failures;
                    cx.notify();
                }));
            let list = div().id("failure-list").max_h(px(170.)).overflow_y_scroll().p(px(10.)).rounded(px(R_SM)).bg(t.surface2).child(div().flex().flex_col().gap(px(6.)).children(r.failures.iter().map(|f| {
                div()
                    .flex()
                    .flex_col()
                    .child(div().font_family(MONO).text_size(px(11.5)).child(f.path.display().to_string()))
                    .child(div().text_size(px(11.5)).text_color(t.text3).child(f.error.clone()))
            })));
            div().flex().flex_col().gap(px(8.)).child(header).when(self.show_failures, |d| d.child(list))
        });
        let retry = r.kind == JobKind::Files && !r.failures.is_empty();
        div().flex_1().flex().items_center().justify_center().child(
            card(t)
                .w(px(580.))
                .p(px(28.))
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .child(div().size(px(84.)).rounded(px(42.)).bg(alpha(color, 0.14)).flex().items_center().justify_center().child(icon(glyph, 46., color)))
                        .child(div().mt(px(4.)).text_size(px(21.)).font_weight(FontWeight::BOLD).text_center().child(r.title.clone()))
                        .child(div().text_size(px(13.5)).text_color(t.text2).text_center().child(r.subtitle.clone())),
                )
                .children(r.stats.chunks(4).map(|row| div().flex().justify_center().gap(px(28.)).pt(px(6.)).children(row.iter().map(|(k, v)| stat(t, k, v.clone())))))
                .when_some(r.note.clone(), |d, note| d.child(callout(t, ph::INFO, t.accent, note)))
                .children(failures)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .pt(px(6.))
                        .when(retry, |d| d.child(ghost(t, "retry", Some(ph::ARROW_CLOCKWISE), "Try the failed items again").h(px(42.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry_failed(cx)))))
                        .child(primary(t, "done", None, "Done".into(), true).w(px(130.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.result = None;
                            cx.notify();
                        }))),
                ),
        )
    }

    // -----------------------------------------------------------------------------------------
    // History
    // -----------------------------------------------------------------------------------------

    fn history_page(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let total_bytes: u64 = self.history.iter().map(|h| h.bytes).sum();
        let files: u64 = self.history.iter().map(|h| h.items).sum();
        let wipes = self.history.iter().filter(|h| h.kind == JobKind::FreeSpace).count() as u64;
        let tiles = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .mb(px(14.))
            .children([("Destroyed in total", format_bytes(total_bytes)), ("Files erased", files.to_string()), ("Free-space wipes", wipes.to_string())].map(|(k, v)| card(t).w(px(200.)).py(px(14.)).child(stat(t, k, v))))
            .child(div().flex_1())
            .when(!self.history.is_empty(), |d| d.child(danger(t, "clear-history", ph::TRASH, "Clear history", true).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask(Confirm::ClearHistory, cx)))));
        let body: AnyElement = if self.history.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(icon(ph::CLOCK_COUNTER_CLOCKWISE, 42., t.text3))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text2).child(if self.settings.keep_history { "Nothing erased yet." } else { "History is turned off in Settings." }))
                .into_any_element()
        } else {
            let rows = self.history.iter().rev().enumerate().map(|(i, h)| {
                let (glyph, col) = match h.kind {
                    JobKind::Files => (ph::FILE_X, t.accent),
                    JobKind::FreeSpace => (ph::HARD_DRIVES, t.brand_b),
                };
                let title = match h.kind {
                    JobKind::Files => format!("{} erased", plural(h.items, "file")),
                    JobKind::FreeSpace => format!("Free space wiped on {}", h.drive.as_deref().unwrap_or("a drive")),
                };
                let sub = format!("{}  ·  {}  ·  {}", h.when.format("%d %b %Y, %H:%M"), h.method.name(), format_duration(Duration::from_secs_f64(h.seconds)));
                let (status, sc) = if h.cancelled {
                    ("Cancelled", t.warn)
                } else if h.failures > 0 {
                    ("With errors", t.bad)
                } else {
                    ("Completed", t.good)
                };
                div()
                    .id(("h", i))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(60.))
                    .px(px(12.))
                    .rounded(px(R_SM))
                    .bg(t.surface)
                    .hover(|s| s.bg(t.surface2))
                    .child(div().size(px(36.)).flex_shrink_0().rounded(px(8.)).bg(alpha(col, 0.14)).flex().items_center().justify_center().child(icon(glyph, 19., col)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                            .child(div().text_size(px(12.)).text_color(t.text3).truncate().child(sub)),
                    )
                    .child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).child(format_bytes(h.bytes)))
                    .child(div().px(px(8.)).py(px(3.)).rounded(px(10.)).bg(alpha(sc, 0.14)).text_color(sc).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(status))
            });
            div().id("history").flex_1().min_h(px(0.)).overflow_y_scroll().child(div().flex().flex_col().gap(px(4.)).children(rows)).into_any_element()
        };
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(header(t, "History", "What you've erased", "Only counts and sizes are kept, never file names. A list of what you shredded would defeat the point."))
            .child(tiles)
            .child(body)
    }

    // -----------------------------------------------------------------------------------------
    // Settings
    // -----------------------------------------------------------------------------------------

    fn settings_page(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let tabs = [(ph::SLIDERS, "Erasing"), (ph::ARROW_CIRCLE_UP, "Updates"), (ph::FOLDER_OPEN, "Storage"), (ph::HEART, "About")];
        let strip = div().flex().gap(px(4.)).p(px(4.)).mb(px(14.)).rounded(px(R_SM)).bg(t.surface2).children(tabs.into_iter().enumerate().map(|(i, (g, label))| {
            let active = self.settings_tab == i;
            div()
                .id(("tab", i))
                .flex()
                .items_center()
                .gap(px(7.))
                .h(px(34.))
                .px(px(14.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .when(active, |d| d.bg(t.surface).text_color(t.text).shadow_sm())
                .when(!active, |d| d.text_color(t.text2).hover(|s| s.text_color(t.text)))
                .child(icon(g, 15., if active { t.accent } else { t.text3 }))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.settings_tab = i;
                    cx.notify();
                }))
        }));

        let body: Div = match self.settings_tab {
            0 => {
                let stepper = div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(6.))
                    .child(ghost(t, "threads-down", Some(ph::MINUS), "").w(px(34.)).justify_center().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.settings.threads = this.settings.threads.saturating_sub(1).max(1);
                        this.save_settings();
                        cx.notify();
                    })))
                    .child(div().w(px(34.)).text_center().text_size(px(15.)).font_weight(FontWeight::BOLD).child(self.settings.threads.to_string()))
                    .child(ghost(t, "threads-up", Some(ph::PLUS), "").w(px(34.)).justify_center().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.settings.threads = (this.settings.threads + 1).min(16);
                        this.save_settings();
                        cx.notify();
                    })));
                card(t)
                    .child(card_title(t, ph::SLIDERS, "Erasing"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .py(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child("Files at the same time (at most)"))
                                    .child(div().text_size(px(12.)).text_color(t.text3).child("Fast Disk Eraser picks the number per drive: one on hard disks, up to 4 on SSDs and 8 on NVMe drives. This is the upper limit.")),
                            )
                            .child(stepper),
                    )
                    .child(toggle_row(t, "hold", "Hold to confirm", "Hold the erase button for a moment instead of clicking it, so nothing is erased by accident.", self.settings.hold_to_confirm).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.settings.hold_to_confirm = !this.settings.hold_to_confirm;
                            this.save_settings();
                            cx.notify();
                        },
                    )))
                    .child(toggle_row(t, "keep-history", "Keep history", "Remember what was erased (counts and sizes only) on the History page.", self.settings.keep_history).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.settings.keep_history = !this.settings.keep_history;
                            this.save_settings();
                            cx.notify();
                        },
                    )))
            }
            1 => {
                let status = match &self.update {
                    UpdateState::None => "Updates come from GitHub and are verified with SHA-256.".to_string(),
                    UpdateState::Checking => "Checking for updates…".into(),
                    UpdateState::UpToDate => "You have the latest version.".into(),
                    UpdateState::Available(i) => format!("Version {} is available.", i.version),
                    UpdateState::Downloading { done, total } => format!("Downloading… {} of {}", format_bytes(*done), format_bytes(*total)),
                    UpdateState::Ready { version, .. } => format!("Version {version} is ready to install."),
                    UpdateState::Failed(e) => format!("Update failed: {e}"),
                };
                let action: AnyElement = match &self.update {
                    UpdateState::Available(_) | UpdateState::Ready { .. } | UpdateState::Downloading { .. } => primary(t, "open-update", Some(ph::ARROW_CIRCLE_UP), "Update".into(), true)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.show_update_dialog = true;
                            cx.notify();
                        }))
                        .into_any_element(),
                    UpdateState::Checking => div().text_size(px(13.)).text_color(t.text3).child("Checking…").into_any_element(),
                    _ => ghost(t, "check-updates", Some(ph::ARROW_CLOCKWISE), "Check for updates").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.check_updates(true, cx))).into_any_element(),
                };
                card(t)
                    .child(card_title(t, ph::ARROW_CIRCLE_UP, "Updates"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(format!("Version {}", update::CURRENT_VERSION)))
                                    .child(div().text_size(px(12.5)).text_color(if matches!(self.update, UpdateState::Failed(_)) { t.bad } else { t.text3 }).child(status)),
                            )
                            .child(action),
                    )
                    .when(!install::running_installed(), |c| {
                        c.child(callout(t, ph::INFO, t.accent, "This copy isn't installed, so it can't update itself. Install it with the Windows setup, or on macOS and Linux by running the downloaded file.".into()))
                    })
                    .child(toggle_row(t, "auto-update", "Check automatically", "Look for a new version when the app starts and every few hours.", self.settings.check_updates).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.settings.check_updates = !this.settings.check_updates;
                            this.save_settings();
                            cx.notify();
                        },
                    )))
            }
            2 => card(t)
                .child(card_title(t, ph::FOLDER_OPEN, "Storage"))
                .child(div().text_size(px(12.5)).text_color(t.text2).child("Everything the app saves stays in its own folder: settings, history and downloaded updates. Nothing goes to AppData, ~/Library or the temp folder."))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().min_w(px(0.)).font_family(MONO).text_size(px(12.)).truncate().child(self.paths.root.display().to_string()))
                        .child(ghost(t, "open-folder", Some(ph::ARROW_SQUARE_OUT), "Open").on_click(cx.listener(|this, _: &ClickEvent, _, _| {
                            let _ = open::that(&this.paths.root);
                        }))),
                )
                .when(install::running_installed(), |c| {
                    c.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .pt(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child("Uninstall"))
                                    .child(div().text_size(px(12.)).text_color(t.text3).child("Removes the app, its shortcuts and what it saved.")),
                            )
                            .child(danger(t, "uninstall", ph::SIGN_OUT, "Uninstall", true).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask(Confirm::Uninstall, cx)))),
                    )
                }),
            _ => card(t).child(card_title(t, ph::HEART, "About")).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(img(app_icon()).size(px(54.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child("Fast Disk Eraser"))
                            .child(div().text_size(px(12.5)).text_color(t.text2).child("Made with ♥ by Akulav. No telemetry, no ads, no accounts."))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(14.))
                                    .pt(px(4.))
                                    .text_size(px(12.5))
                                    .text_color(t.accent)
                                    .child(div().id("gh").cursor_pointer().child("GitHub").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(update::REPO_URL))))
                                    .child(div().id("rel").cursor_pointer().child("Releases").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(&format!("{}/releases", update::REPO_URL)))))
                                    .child(div().id("iss").cursor_pointer().child("Report a problem").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(&format!("{}/issues", update::REPO_URL))))),
                            ),
                    ),
            ),
        };

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(header(t, "Settings", "Make it yours", "Defaults, updates and where the app keeps its files."))
            .child(strip)
            .child(div().id("settings-body").flex_1().min_h(px(0.)).overflow_y_scroll().child(body))
    }

    // -----------------------------------------------------------------------------------------
    // Dialogs, toasts, install screen
    // -----------------------------------------------------------------------------------------

    fn modal(t: &Theme, id: &'static str, content: Div) -> Stateful<Div> {
        div()
            .id(id)
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .bg(t.scrim)
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .child(card(t).w(px(480.)).p(px(24.)).gap(px(12.)).shadow_lg().child(content))
    }

    fn confirm_view(&self, t: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(kind) = &self.confirm else { return div().id("none") };
        let (title, body, action, glyph): (String, String, String, &'static str) = match kind {
            Confirm::Erase => {
                let bytes: u64 = self.queue.iter().filter_map(|q| q.size.map(|s| s.0)).sum();
                let files: u64 = self.queue.iter().filter_map(|q| q.size.map(|s| s.1)).sum();
                (
                    format!("Erase {}?", plural(self.queue.len() as u64, "item")),
                    format!(
                        "{} in {} will be overwritten with {} ({}), renamed and deleted.\n\nThis can't be undone. Nothing, including Fast Disk Eraser, can bring them back.",
                        format_bytes(bytes),
                        plural(files, "file"),
                        self.settings.method.name(),
                        plural(self.settings.method.pass_count() as u64, "pass")
                    ),
                    "Erase permanently".into(),
                    ph::FILE_X,
                )
            }
            Confirm::FreeSpace(d) => (
                format!("Wipe free space on {}?", d.label),
                format!(
                    "About {} of free space will be overwritten with {} ({}). Your files stay untouched.\n\nThe drive is completely full while this runs, so other programs may complain about low disk space. Close programs that are writing to it.",
                    format_bytes(d.available),
                    self.settings.free_method.name(),
                    plural(self.settings.free_method.pass_count() as u64, "pass")
                ),
                "Wipe free space".into(),
                ph::HARD_DRIVES,
            ),
            Confirm::ClearHistory => ("Clear history?".into(), "All entries on the History page are deleted.".into(), "Clear history".into(), ph::TRASH),
            Confirm::Uninstall => (
                "Uninstall Fast Disk Eraser?".into(),
                if install::UNINSTALL_ASKS_ABOUT_DATA { "The uninstaller opens and asks whether to keep your settings and history." } else { "The app, its menu entries and its settings and history are removed from the install folder." }.into(),
                "Uninstall".into(),
                ph::SIGN_OUT,
            ),
        };
        let ack_needed = self.needs_ack();
        let ready = !ack_needed || self.confirm_ack;
        let hold = self.hold_applies();
        let held = self.hold_since.map(|s| (s.elapsed().as_secs_f32() / HOLD_FOR.as_secs_f32()).min(1.0)).unwrap_or(0.0);
        let system_warning = match kind {
            Confirm::FreeSpace(d) if d.system => crate::core::freespace::system_drive_warning(&d.mount),
            _ => None,
        };

        let action_button: AnyElement = if hold {
            let label = if held > 0.0 { "Keep holding…".to_string() } else { format!("Hold to {}", action.to_lowercase()) };
            div()
                .id("hold")
                .relative()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .h(px(42.))
                .w(px(240.))
                .rounded(px(R_SM))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .when(ready, |d| d.bg(t.bad).text_color(t.on_accent).cursor_pointer())
                .when(!ready, |d| d.bg(t.surface3).text_color(t.text3))
                .child(div().absolute().top(px(0.)).left(px(0.)).h_full().w(gpui::relative(held)).bg(gpui::rgba(0x00000040)))
                .child(div().relative().child(label))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.start_hold(cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.stop_hold(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.stop_hold(cx)))
                .into_any_element()
        } else {
            let destructive = matches!(kind, Confirm::Erase | Confirm::FreeSpace(_) | Confirm::ClearHistory | Confirm::Uninstall);
            div()
                .id("go")
                .flex()
                .items_center()
                .justify_center()
                .h(px(42.))
                .px(px(18.))
                .rounded(px(R_SM))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .when(ready, |d| d.bg(if destructive { t.bad } else { t.accent }).text_color(t.on_accent).cursor_pointer())
                .when(!ready, |d| d.bg(t.surface3).text_color(t.text3))
                .child(action)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run_confirmed(cx)))
                .into_any_element()
        };

        let content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().items_center().gap(px(10.)).child(icon(glyph, 26., t.bad)).child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).child(title)))
            .children(body.split("\n\n").map(|p| div().text_size(px(13.5)).line_height(px(20.)).text_color(t.text2).child(p.to_string())))
            .when_some(system_warning, |d, w| {
                d.child(callout(t, ph::SHIELD_WARNING, t.warn, w.to_string())).child(
                    div()
                        .id("ack")
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .child(
                            div()
                                .size(px(20.))
                                .flex_shrink_0()
                                .rounded(px(6.))
                                .border_2()
                                .border_color(if self.confirm_ack { t.accent } else { t.line_strong })
                                .when(self.confirm_ack, |b| b.bg(t.accent))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(self.confirm_ack, |b| b.child(icon(ph::CHECK, 13., t.on_accent))),
                        )
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("I understand: wipe the free space of my system drive"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.confirm_ack = !this.confirm_ack;
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(8.))
                    .child(ghost(t, "cancel-confirm", None, "Cancel").h(px(42.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_confirm(cx))))
                    .child(action_button),
            );
        Self::modal(t, "confirm", content)
    }

    fn update_dialog(&self, t: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.job.is_some();
        let text: Div = match &self.update {
            UpdateState::Available(info) => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_color(t.text2).child(format!("Version {} is available (you have {}).", info.version, update::CURRENT_VERSION)))
                .when(!info.notes_url.is_empty(), |d| {
                    let url = info.notes_url.clone();
                    d.child(div().id("notes").cursor_pointer().text_color(t.accent).child("What's new").on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url))))
                }),
            UpdateState::Downloading { done, total } => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_color(t.text2).child(format!("Downloading… {} of {}", format_bytes(*done), format_bytes(*total))))
                .child(bar(t, if *total > 0 { *done as f32 / *total as f32 } else { 0.0 }, 6., t.accent)),
            UpdateState::Ready { version, .. } => div().text_color(t.text2).child(format!("Version {version} is downloaded and verified (SHA-256). Restart to install it into the same folder.")),
            UpdateState::Failed(e) => div().text_color(t.bad).child(format!("The update failed: {e}")),
            _ => div().text_color(t.text2).child("No update is available right now."),
        };
        let action: Option<AnyElement> = match &self.update {
            UpdateState::Available(_) => Some(primary(t, "download", Some(ph::DOWNLOAD_SIMPLE), "Download".into(), true).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.download_update(cx))).into_any_element()),
            UpdateState::Ready { .. } => Some(
                primary(t, "restart", Some(ph::ARROW_CLOCKWISE), if busy { "Wait for the erase to finish".into() } else { "Restart & update".into() }, !busy)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if this.job.is_none() {
                            this.apply_update(cx);
                        }
                    }))
                    .into_any_element(),
            ),
            _ => None,
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().items_center().gap(px(10.)).child(icon(ph::ARROW_CIRCLE_UP, 26., t.warn)).child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).child("Update Fast Disk Eraser")))
            .child(text.text_size(px(13.5)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(8.))
                    .child(ghost(t, "later", None, "Later").h(px(42.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_update_dialog = false;
                        cx.notify();
                    })))
                    .children(action),
            );
        Self::modal(t, "update-dialog", content)
    }

    fn toasts_view(&self, t: &Theme) -> Div {
        div().absolute().bottom(px(18.)).right(px(18.)).w(px(380.)).flex().flex_col().gap(px(8.)).children(self.toasts.iter().map(|toast| {
            let color = tone_color(t, toast.tone);
            let age = toast.born.elapsed().as_secs_f32();
            let fade = ((TOAST_LIFE.as_secs_f32() - age) / 0.4).clamp(0.0, 1.0);
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(11.))
                .rounded(px(R_SM))
                .bg(t.surface)
                .border_1()
                .border_color(alpha(color, 0.4))
                .shadow_lg()
                .opacity(fade)
                .child(icon(toast.glyph, 17., color))
                .child(div().flex_1().min_w(px(0.)).text_size(px(13.)).child(toast.text.clone()))
        }))
    }

    fn install_screen(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let updating = matches!(self.install_offer, Offer::Update { .. });
        let text = match &self.install_offer {
            Offer::Update { root, installed } => format!(
                "Fast Disk Eraser {} is installed in {}. Update it to {}? Your settings and history stay where they are.",
                installed.as_deref().map(|v| format!("version {v}")).unwrap_or_else(|| "an older version".into()),
                root.display(),
                update::CURRENT_VERSION
            ),
            _ => "Choose a folder. The app and everything it saves (settings, history, updates) go there, and updates keep using it.".into(),
        };
        div().size_full().flex().items_center().justify_center().child(
            card(t)
                .w(px(540.))
                .p(px(28.))
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(img(app_icon()).size(px(46.)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(12.)).text_color(t.text3).child(format!("Version {}  ·  made by {}", update::CURRENT_VERSION, update::AUTHOR)))
                                .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child(if updating { "Update Fast Disk Eraser" } else { "Install Fast Disk Eraser" })),
                        ),
                )
                .child(div().text_size(px(13.5)).text_color(t.text2).child(text))
                .when(!updating, |c| {
                    c.child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Install folder")).child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().min_w(px(0.)).px(px(10.)).py(px(9.)).rounded(px(R_SM)).bg(t.surface2).border_1().border_color(t.line).font_family(MONO).text_size(px(12.5)).truncate().child(self.install_dir.clone()))
                            .child(ghost(t, "browse", Some(ph::FOLDER_OPEN), "Browse").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.browse_install_dir(cx)))),
                    )
                })
                .when_some(self.install_error.clone(), |c, e| c.child(div().text_size(px(12.5)).text_color(t.bad).child(e)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .pt(px(6.))
                        .child(ghost(t, "just-run", None, "Just run it").h(px(42.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.install_offer = Offer::None;
                            cx.notify();
                        })))
                        .child(primary(t, "install", Some(if updating { ph::ARROW_CIRCLE_UP } else { ph::DOWNLOAD_SIMPLE }), if updating { "Update".into() } else { "Install".into() }, true).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run_install(cx)))),
                ),
        )
    }
}

fn threads_text(st: &Strategy) -> String {
    if st.threads == 1 {
        "(1 file at a time)".into()
    } else {
        format!("(up to {} files at a time)", st.threads)
    }
}
