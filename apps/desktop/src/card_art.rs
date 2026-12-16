//! The picture of a payment card: the bank's colour, a chip, the number and the network mark.
//! Everything is drawn from the number itself (see `cards`), offline.

use keycove_i18n::t;
use crate::cards::{self, Info, Network};
use crate::theme::{self, MONO};
use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, Hsla, Pixels, div, hsla, linear_color_stop, linear_gradient, rgb};
use crate::theme::px;

/// What is printed on the card.
pub struct Face<'a> {
    pub number: &'a str,
    pub holder: &'a str,
    pub expiry: &'a str,
    /// Show the whole number; otherwise only its last four digits.
    pub reveal: bool,
    /// Used for the colour when the bank is not known.
    pub title: &'a str,
    /// What clicking the printed values does; none for a preview.
    pub actions: Option<FrontActions>,
    /// Corrections to what the number says: the card's kind, and whether it is virtual.
    pub kind: Option<cards::Kind>,
    pub virtual_only: Option<bool>,
}

pub type Click = Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static>;

/// The card front's buttons: each printed value copies itself, and the number can be shown.
pub struct FrontActions {
    pub number: Option<Click>,
    pub holder: Option<Click>,
    pub expiry: Option<Click>,
    pub reveal: Option<AnyElement>,
}

/// A printed value that copies itself when clicked, with a copy mark appearing on hover.
fn copyable(id: &'static str, content: impl IntoElement, on_click: Option<Click>, k: f32) -> AnyElement {
    let Some(on_click) = on_click else {
        return div().min_w_0().child(content).into_any_element();
    };
    let group = gpui::SharedString::from(format!("card-copy-{id}"));
    theme::tabbable(div().id(group.clone()))
        .group(group.clone())
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6. * k))
        .mx(px(-6. * k))
        .my(px(-3. * k))
        .px(px(6. * k))
        .py(px(3. * k))
        .rounded(px(5. * k))
        .cursor_pointer()
        .hover(|style| style.bg(white(0.12)))
        .child(div().min_w_0().child(content))
        .child(
            div()
                .flex_shrink_0()
                .opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .child(gpui::svg().path("icons/Copy.svg").size(px((12. * k).max(11.))).text_color(white(0.85))),
        )
        .on_click(move |event, window, cx| on_click(event, window, cx))
        .into_any_element()
}

const RATIO: f32 = 1.586;

fn white(alpha: f32) -> Hsla {
    hsla(0., 0., 1., alpha)
}

/// The bank's colour, or one picked from the title.
fn base(issuer: Option<&str>, title: &str) -> Hsla {
    match issuer.and_then(cards::bank_color) {
        Some(color) => rgb(color).into(),
        None => hsla(theme::hue_of(title), 0.32, 0.42, 1.),
    }
}

fn shade(color: Hsla, lightness: f32) -> Hsla {
    Hsla { s: (color.s * 0.85).min(0.75), l: lightness, a: 1., ..color }
}

fn background(color: Hsla) -> gpui::Background {
    let top = shade(color, (color.l * 0.72).clamp(0.2, 0.34));
    let bottom = shade(color, (color.l * 0.32).clamp(0.08, 0.15));
    linear_gradient(135., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.))
}

/// `•••• •••• •••• 4242`, or the whole number when revealed.
fn printed_number(digits: &str, reveal: bool) -> String {
    if digits.is_empty() {
        return "•••• •••• •••• ••••".into();
    }
    let formatted = cards::format(digits);
    if reveal || digits.len() <= 4 {
        return formatted;
    }
    let keep = digits.len() - 4;
    let mut seen = 0;
    formatted
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                seen += 1;
                if seen <= keep { '•' } else { c }
            } else {
                c
            }
        })
        .collect()
}

/// What the card is, in one line: "Maximum · Kredi kartı · Ticari".
fn product_line(info: &Info) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(product) = info.product {
        parts.push(product);
    }
    if let Some(kind) = info.kind {
        parts.push(kind.label());
    }
    if info.business {
        parts.push(t("Business"));
    }
    if info.virtual_only {
        parts.push(t("Virtual"));
    }
    parts.join(" · ")
}

/// The full-size card.
pub fn face(face: Face, width: f32) -> AnyElement {
    let FrontActions { number: copy_number, holder: copy_holder, expiry: copy_expiry, reveal } =
        face.actions.unwrap_or(FrontActions { number: None, holder: None, expiry: None, reveal: None });
    let digits = cards::digits(face.number);
    let mut info = cards::lookup(&digits);
    info.kind = face.kind.or(info.kind);
    info.virtual_only = face.virtual_only.unwrap_or(info.virtual_only);
    let k = width / 360.;
    let s = move |value: f32| -> Pixels { px(value * k) };
    let color = base(info.issuer, face.title);
    let caption = |text: &'static str| div().text_size(s(8.5)).font_weight(FontWeight::MEDIUM).text_color(white(0.5)).child(text);

    let top = div()
        .flex()
        .items_start()
        .justify_between()
        .gap(s(12.))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(s(2.))
                .child(
                    div()
                        .text_size(s(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(white(0.95))
                        .child(info.issuer.unwrap_or(if digits.len() >= 6 { t("Card") } else { "" }).to_owned()),
                )
                .child(div().text_size(s(10.5)).text_color(white(0.62)).child(product_line(&info))),
        )
        .child(contactless(k));

    let groups = printed_number(&digits, face.reveal);
    let printed = div()
        .flex()
        .gap(s(11.))
        .font_family(MONO)
        .font_weight(FontWeight::MEDIUM)
        .text_size(s(18.))
        .text_color(white(0.94))
        .children(groups.split(' ').map(|group| div().child(group.to_owned())));
    let number = div()
        .flex()
        .items_center()
        .gap(s(4.))
        .child(copyable("number", printed, copy_number, k))
        .child(div().flex_1())
        .children(reveal);

    // An expired card's date is printed in red, with the caption saying so.
    let expired = cards::parse_expiry(face.expiry)
        .is_some_and(|expiry| cards::expiry_state(expiry, cards::this_month()) == cards::Expiry::Expired);
    let holder = if face.holder.is_empty() { t("FULL NAME").to_owned() } else { face.holder.to_uppercase() };
    let expiry = if face.expiry.is_empty() { t("MM/YY").to_owned() } else { face.expiry.to_owned() };
    let bottom = div()
        .flex()
        .items_end()
        .gap(s(18.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(s(3.))
                .child(caption(t("CARDHOLDER")))
                .child(
                    div().flex().child(copyable(
                        "holder",
                        theme::one_line(holder)
                            .text_size(s(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(white(if face.holder.is_empty() { 0.45 } else { 0.92 })),
                        copy_holder,
                        k,
                    )),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(s(3.))
                .child(if expired {
                    div()
                        .text_size(s(8.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(hsla(0., 0.95, 0.78, 1.))
                        .child(t("EXPIRED"))
                } else {
                    caption(t("VALID THRU"))
                })
                .child(
                    div().flex().child(copyable(
                        "expiry",
                        div()
                            .font_family(MONO)
                            .text_size(s(12.))
                            .whitespace_nowrap()
                            .when(expired, |date| {
                                date.px(s(4.)).rounded(s(3.)).bg(hsla(0., 0.85, 0.5, 0.85)).text_color(white(1.))
                            })
                            .when(!expired, |date| {
                                date.text_color(white(if face.expiry.is_empty() { 0.45 } else { 0.92 }))
                            })
                            .child(expiry),
                        copy_expiry,
                        k,
                    )),
                ),
        )
        .child(div().h(s(30.)).flex().items_end().children(info.network.map(|network| mark(network, k))));

    div()
        .w(px(width))
        .h(px(width / RATIO))
        .flex_shrink_0()
        .rounded(s(14.))
        .overflow_hidden()
        .bg(background(color))
        .border_1()
        .border_color(white(0.09))
        .px(s(22.))
        .pt(s(18.))
        .pb(s(18.))
        .flex()
        .flex_col()
        .justify_between()
        .child(top)
        .child(chip(k))
        .child(number)
        .child(bottom)
        .into_any_element()
}

/// A secret printed on the back, with its buttons (show, copy).
pub struct BackValue {
    pub label: &'static str,
    /// The value, or dots while hidden.
    pub shown: String,
    pub actions: Vec<AnyElement>,
}

/// The back of the card: magnetic stripe, signature panel with the security code, and the PIN.
pub fn back(number: &str, title: &str, values: Vec<BackValue>, width: f32) -> AnyElement {
    let info = cards::lookup(number);
    let k = width / 360.;
    let s = move |value: f32| -> Pixels { px(value * k) };
    let color = base(info.issuer, title);
    // A white box holding a secret, its caption above and its buttons beside it.
    let value_box = |value: BackValue, signature: bool| {
        let code = div()
            .min_w(s(58.))
            .h(s(28.))
            .px(s(10.))
            .rounded(s(4.))
            .bg(hsla(0., 0., 0.97, 1.))
            .flex()
            .items_center()
            .justify_center()
            .font_family(MONO)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(s(14.))
            .text_color(hsla(0., 0., 0.1, 1.))
            .child(value.shown);
        // The signature panel runs into the security code, as on printed cards.
        let field = div().flex_1().flex().items_center().when(signature, |field| {
            field.child(
                div().flex_1().h(s(28.)).rounded_l(s(4.)).bg(linear_gradient(
                    90.,
                    linear_color_stop(hsla(0., 0., 0.9, 1.), 0.),
                    linear_color_stop(hsla(0., 0., 0.8, 1.), 1.),
                )),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(s(4.))
            .child(
                div()
                    .text_size(s(8.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(white(0.55))
                    .when(signature, |caption| caption.text_right().mr(s(58.)))
                    .child(value.label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(6.))
                    .child(if signature { field.child(code).into_any_element() } else { code.into_any_element() })
                    .child(div().flex().gap(s(2.)).children(value.actions)),
            )
    };
    let mut values = values.into_iter();
    let first = values.next();
    div()
        .w(px(width))
        .h(px(width / RATIO))
        .flex_shrink_0()
        .rounded(s(14.))
        .overflow_hidden()
        .bg(background(color))
        .border_1()
        .border_color(white(0.09))
        .pt(s(18.))
        .pb(s(16.))
        .flex()
        .flex_col()
        .gap(s(12.))
        // The magnetic stripe.
        .child(div().h(s(36.)).bg(hsla(0., 0., 0.05, 0.92)))
        .child(
            div()
                .px(s(20.))
                .flex()
                .flex_col()
                .gap(s(8.))
                .children(first.map(|value| value_box(value, true)))
                .children(values.map(|value| value_box(value, false))),
        )
        .child(div().flex_1())
        .child(
            div()
                .px(s(20.))
                .flex()
                .items_end()
                .justify_between()
                .child(div().text_size(s(10.)).text_color(white(0.55)).child(info.issuer.unwrap_or("").to_owned()))
                .children(info.network.map(|network| mark(network, k * 0.8))),
        )
        .into_any_element()
}

/// A round button on the card itself.
pub fn card_button(id: impl Into<gpui::SharedString>, glyph: &str) -> gpui::Stateful<gpui::Div> {
    theme::tabbable(div().id(id.into()))
        .size(px(26.))
        .flex_shrink_0()
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(white(0.14)))
        .child(gpui::svg().path(format!("icons/{glyph}.svg")).size(px(14.)).text_color(white(0.85)))
}

/// A small card for lists: the bank's colour and the network mark.
pub fn thumbnail(issuer: Option<&str>, network: Option<Network>, title: &str, width: f32) -> AnyElement {
    let k = width / 38.;
    div()
        .w(px(width))
        .h(px(width / RATIO))
        .flex_shrink_0()
        .rounded(px(4. * k))
        .overflow_hidden()
        .bg(background(base(issuer, title)))
        .border_1()
        .border_color(white(0.1))
        .flex()
        .items_end()
        .justify_end()
        .p(px(3. * k))
        .children(network.map(|network| mark(network, 0.36 * k)))
        .into_any_element()
}

/// The contact chip.
fn chip(k: f32) -> AnyElement {
    let line = || div().h(px((1. * k).max(1.))).bg(hsla(0.11, 0.35, 0.28, 0.55));
    div()
        .w(px(36. * k))
        .h(px(27. * k))
        .rounded(px(5. * k))
        .bg(linear_gradient(
            135.,
            linear_color_stop(hsla(0.12, 0.55, 0.78, 1.), 0.),
            linear_color_stop(hsla(0.11, 0.45, 0.52, 1.), 1.),
        ))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(5. * k))
        .px(px(3. * k))
        .child(line())
        .child(line())
        .child(line())
        .into_any_element()
}

fn contactless(k: f32) -> AnyElement {
    gpui::svg()
        .path("icons/Contactless.svg")
        .size(px(20. * k))
        .flex_shrink_0()
        .text_color(white(0.7))
        .into_any_element()
}

/// The network's mark, drawn as a wordmark (and Mastercard's two circles).
pub fn mark(network: Network, k: f32) -> AnyElement {
    let word = |text: &'static str, size: f32| {
        div()
            .text_size(px(size * k))
            .font_weight(FontWeight::BOLD)
            .text_color(white(0.95))
            .line_height(px(size * k))
            .child(text)
    };
    match network {
        Network::Mastercard | Network::Maestro => {
            let size = 26. * k;
            let (left, right) = if network == Network::Mastercard { (0xeb001b, 0xf79e1b) } else { (0xeb001b, 0x00a2e5) };
            let mut second: Hsla = rgb(right).into();
            second.a = 0.88;
            div()
                .relative()
                .w(px(size * 1.62))
                .h(px(size))
                .child(div().absolute().left_0().top_0().size(px(size)).rounded_full().bg(rgb(left)))
                .child(div().absolute().right_0().top_0().size(px(size)).rounded_full().bg(second))
                .into_any_element()
        }
        Network::Visa => word("VISA", 22.).italic().into_any_element(),
        Network::Troy => word("troy", 22.).into_any_element(),
        Network::Amex => div()
            .px(px(5. * k))
            .py(px(3. * k))
            .rounded(px(3. * k))
            .bg(rgb(0x1f72cd))
            .child(word("AMEX", 12.))
            .into_any_element(),
        other => word(other.name(), 13.).into_any_element(),
    }
}
