//! Colours, type and the small building blocks every page uses. The tokens are the ones AutoNode and
//! AkulavBox use (`auto-node/public/app.css`): light and dark, following the system.

use gpui::{div, prelude::*, px, rgb, rgba, Div, FontWeight, Rgba, SharedString};

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface2: Rgba,
    pub surface3: Rgba,
    pub line: Rgba,
    pub line_strong: Rgba,
    pub text: Rgba,
    pub text2: Rgba,
    pub text3: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub on_accent: Rgba,
    pub brand_a: Rgba,
    pub brand_b: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    pub scrim: Rgba,
}

pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            bg: rgb(0x0a0c11),
            surface: rgb(0x13161d),
            surface2: rgb(0x1b1f28),
            surface3: rgb(0x262b36),
            line: rgba(0xffffff14),
            line_strong: rgba(0xffffff26),
            text: rgb(0xf2f4f8),
            text2: rgb(0xc3c8d3),
            text3: rgb(0x868d9c),
            accent: rgb(0x5b9dff),
            accent_hover: rgb(0x7cb1ff),
            on_accent: rgb(0xffffff),
            brand_a: rgb(0x3a8dff),
            brand_b: rgb(0x5e5ce6),
            good: rgb(0x30d158),
            warn: rgb(0xffb340),
            bad: rgb(0xff6961),
            scrim: rgba(0x000000a6),
        }
    } else {
        Theme {
            bg: rgb(0xf4f6fa),
            surface: rgb(0xffffff),
            surface2: rgb(0xf0f2f7),
            surface3: rgb(0xe5e8ef),
            line: rgba(0x141e3c14),
            line_strong: rgba(0x141e3c26),
            text: rgb(0x141821),
            text2: rgb(0x4b5261),
            text3: rgb(0x7d8494),
            accent: rgb(0x2d6fe8),
            accent_hover: rgb(0x3b7cf2),
            on_accent: rgb(0xffffff),
            brand_a: rgb(0x3a8dff),
            brand_b: rgb(0x5e5ce6),
            good: rgb(0x1f9d3e),
            warn: rgb(0xb25e00),
            bad: rgb(0xd70015),
            scrim: rgba(0x0a102066),
        }
    }
}

/// The same colour, more transparent.
pub fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a: c.a * a, ..c }
}

pub const FONT: &str = if cfg!(windows) { "Segoe UI Variable Text" } else { ".SystemUIFont" };
pub const MONO: &str = if cfg!(windows) { "Cascadia Mono" } else { "Menlo" };
pub const ICONS: &str = "Phosphor";

pub const R_LG: f32 = 16.0;
pub const R_SM: f32 = 10.0;

/// Phosphor glyphs (regular weight) used by the window.
pub mod ph {
    pub const ARROW_CIRCLE_UP: &str = "\u{E030}";
    pub const ARROW_CLOCKWISE: &str = "\u{E036}";
    pub const ARROW_SQUARE_OUT: &str = "\u{E5DE}";
    pub const BROOM: &str = "\u{EC54}";
    pub const CARET_DOWN: &str = "\u{E136}";
    pub const CARET_RIGHT: &str = "\u{E13A}";
    pub const CHECK: &str = "\u{E182}";
    pub const CHECK_CIRCLE: &str = "\u{E184}";
    pub const CLIPBOARD_TEXT: &str = "\u{E198}";
    pub const CLOCK_COUNTER_CLOCKWISE: &str = "\u{E1A0}";
    pub const DOWNLOAD_SIMPLE: &str = "\u{E20C}";
    pub const FILE: &str = "\u{E230}";
    pub const FILE_ARROW_DOWN: &str = "\u{E232}";
    pub const FILE_PLUS: &str = "\u{E236}";
    pub const FILE_X: &str = "\u{E23C}";
    pub const FOLDER_OPEN: &str = "\u{E256}";
    pub const FOLDER_PLUS: &str = "\u{E258}";
    pub const FOLDER_SIMPLE: &str = "\u{E25A}";
    pub const GEAR_SIX: &str = "\u{E272}";
    pub const HARD_DRIVE: &str = "\u{E29E}";
    pub const HARD_DRIVES: &str = "\u{E2A0}";
    pub const HEART: &str = "\u{E2A8}";
    pub const INFO: &str = "\u{E2CE}";
    pub const LIGHTNING: &str = "\u{E2DE}";
    pub const MINUS: &str = "\u{E32A}";
    pub const PLUS: &str = "\u{E3D4}";
    pub const SHIELD_WARNING: &str = "\u{E412}";
    pub const SIGN_OUT: &str = "\u{E42A}";
    pub const SLIDERS: &str = "\u{E432}";
    pub const STOP: &str = "\u{E46C}";
    pub const TRASH: &str = "\u{E4A6}";
    pub const USB: &str = "\u{E956}";
    pub const WARNING: &str = "\u{E4E0}";
    pub const WARNING_CIRCLE: &str = "\u{E4E2}";
    pub const X: &str = "\u{E4F6}";
    pub const X_CIRCLE: &str = "\u{E4F8}";
}

pub fn icon(glyph: &'static str, size: f32, color: Rgba) -> Div {
    div().flex_shrink_0().font_family(ICONS).text_size(px(size)).line_height(px(size)).text_color(color).child(glyph)
}

/// A card: surface, hairline border, 16 px corners.
pub fn card(t: &Theme) -> Div {
    div().flex().flex_col().p(px(18.)).gap(px(10.)).bg(t.surface).border_1().border_color(t.line).rounded(px(R_LG))
}

/// Card title row.
pub fn card_title(t: &Theme, glyph: &'static str, title: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon(glyph, 16., t.accent))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text2).child(SharedString::from(title.to_string())))
}

/// Label above a value.
pub fn stat(t: &Theme, label: &str, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w(px(0.))
        .child(div().text_size(px(11.5)).text_color(t.text3).child(SharedString::from(label.to_string())))
        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).whitespace_nowrap().child(value))
}

/// A note with an icon: info (accent), warning (warn) or danger (bad).
pub fn callout(t: &Theme, glyph: &'static str, color: Rgba, text: String) -> Div {
    div()
        .flex()
        .gap(px(10.))
        .p(px(12.))
        .rounded(px(R_SM))
        .bg(alpha(color, 0.1))
        .border_1()
        .border_color(alpha(color, 0.25))
        .child(icon(glyph, 16., color).mt(px(1.)))
        .child(div().flex_1().min_w(px(0.)).text_size(px(12.5)).line_height(px(18.)).text_color(t.text2).child(text))
}

/// Page header: small accent kicker, big title, one line of explanation.
pub fn header(t: &Theme, kicker: &str, title: &str, subtitle: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .mb(px(18.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.accent).child(SharedString::from(kicker.to_uppercase())))
        .child(div().text_size(px(26.)).line_height(px(32.)).font_weight(FontWeight::BOLD).text_color(t.text).child(SharedString::from(title.to_string())))
        .child(div().text_size(px(14.)).text_color(t.text2).child(SharedString::from(subtitle.to_string())))
}

/// Horizontal progress bar, `frac` in 0..=1.
pub fn bar(t: &Theme, frac: f32, height: f32, color: Rgba) -> Div {
    let frac = frac.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(height))
        .rounded(px(height))
        .bg(t.surface3)
        .overflow_hidden()
        .child(div().h_full().rounded(px(height)).bg(color).w(gpui::relative(frac)).when(frac > 0.0, |d| d.min_w(px(height))))
}

/// Thin horizontal line between parts of a card.
pub fn rule(t: &Theme) -> Div {
    div().h(px(1.)).bg(t.line)
}
