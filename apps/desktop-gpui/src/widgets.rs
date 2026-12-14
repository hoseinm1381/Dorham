use super::*;
use call_ui::control;
use visual::icon;
pub fn row() -> Div {
    div().flex().gap_2().items_center()
}
pub fn column() -> Div {
    div().flex().flex_col().gap_2().min_w_0()
}
pub fn heading(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(18.))
        .font_weight(FontWeight::BOLD)
        .truncate()
        .child(s.into())
}
pub fn separator() -> Div {
    div().my_1().h(px(1.)).bg(rgb(0x373944)).flex_none()
}
pub fn option(
    id: impl Into<ElementId>,
    glyph: &'static str,
    title: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .py_2()
        .px_3()
        .flex_none()
        .rounded_md()
        .cursor_pointer()
        .when(selected, |d| d.bg(rgb(0x373a55)))
        .hover(|d| d.bg(rgb(0x373a46)))
        .child(icon(glyph, 17., if selected { 0xacafff } else { 0xb3b6c4 }))
        .child(div().min_w_0().flex_1().truncate().child(title.into()))
}
pub fn overlay(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x07080db8))
        .p_4()
        .flex()
        .items_center()
        .justify_center()
}

pub fn quick_menu(
    id: &'static str,
    position: Point<Pixels>,
    content: Stateful<Div>,
    cx: &Context<Desktop>,
    close: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    div().id(id).absolute().inset_0().occlude().child(
        anchored()
            .position(position)
            .snap_to_window_with_margin(px(8.))
            .child(
                content
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(px(6.))
                    .w(px(262.))
                    .max_h(px(390.))
                    .overflow_y_scroll()
                    .text_size(px(13.))
                    .text_color(rgb(0xf1f2fa))
                    .rounded_lg()
                    .bg(rgb(0x191a21))
                    .shadow_xl()
                    .border_1()
                    .border_color(rgb(0x383a45))
                    .on_mouse_down_out(cx.listener(move |v, _, w, cx| {
                        cx.stop_propagation();
                        close(v, w, cx)
                    })),
            ),
    )
}
pub fn sheet(
    title: impl Into<SharedString>,
    symbol: &'static str,
    width: f32,
    cx: &Context<Desktop>,
    close: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    column()
        .id("sheet")
        .text_color(rgb(0xf1f2fa))
        .max_h_full()
        .min_h_0()
        .w(px(width))
        .max_w_full()
        .bg(rgb(0x1d1e26))
        .border_1()
        .border_color(rgb(0x383b46))
        .rounded_xl()
        .shadow_xl()
        .p_4()
        .gap_3()
        .overflow_y_scroll()
        .child(
            row()
                .flex_none()
                .child(icon(symbol, 20., 0x9ca5fc))
                .child(heading(title).flex_1())
                .child(
                    control("dismiss", "x", "Close", false)
                        .on_click(cx.listener(move |v, _, w, cx| close(v, w, cx))),
                ),
        )
}
pub fn chip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px_3()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(rgb(if active { 0x4a4b83 } else { 0x2d303c }))
        .text_color(rgb(if active { 0xffffff } else { 0xc2c5d5 }))
        .hover(move |d| d.bg(rgb(if active { 0x535698 } else { 0x3b4050 })))
        .child(text.into())
}
pub fn danger(id: &'static str, title: &'static str) -> Stateful<Div> {
    button(id, title, false)
        .bg(rgb(0xb22f44))
        .hover(|d| d.bg(rgb(0xcb3951)))
}
pub fn safe_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
pub fn encoded(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
pub fn norm(s: &str) -> String {
    s.to_lowercase().replace(['ي', 'ى'], "ی").replace('ك', "ک")
}
pub fn summary(m: &Message) -> String {
    if m.deleted {
        "Message deleted".into()
    } else if !m.content.is_empty() {
        m.content.replace(['\r', '\n'], " ")
    } else {
        m.attachments
            .first()
            .and_then(|f| f["name"].as_str())
            .unwrap_or("Attachment")
            .to_owned()
    }
}
