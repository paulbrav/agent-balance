use crate::panel::{AccountView, Limit, Panel, Signal};
use crate::{Message, Meter};
use cosmic::iced::{Alignment, Length, Rectangle};
use cosmic::widget::{self, column, container, divider, row, space, text};
use cosmic::{Element, theme};

const METER: &[u8] = br#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M3 18a10 10 0 1 1 18 0H3Zm9-4 5-6" stroke="black" fill="none" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/><circle cx="12" cy="14" r="2"/></svg>"#;
const CHECK: &[u8] = br#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path d="M12 3 2 20h20ZM12 9v4m0 3v.5" stroke="black" fill="none" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/></svg>"#;
const MISSING: &[u8] = br#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><circle cx="12" cy="12" r="9" stroke="black" fill="none" stroke-width="2"/><path d="M8 12h8" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;

fn limit(w: &Limit) -> Element<'_, Message> {
    let value = match w.fraction {
        Some(0.) => text::heading("0% · Exhausted"),
        Some(_) => text::heading(&w.value).class(theme::Text::Accent),
        None => text::heading(&w.value),
    };
    let mut line = row([])
        .spacing(9)
        .align_y(Alignment::Center)
        .push(text::body(&w.label).width(Length::Fixed(90.)));
    if let Some(fraction) = w.fraction {
        line = line.push(
            widget::determinate_linear(fraction)
                .width(Length::Fill)
                .girth(6),
        );
    } else {
        line = line.push(space::horizontal());
    }
    column([])
        .spacing(1)
        .push(line.push(value))
        .push(text::caption(&w.detail))
        .into()
}

fn account(a: &AccountView) -> Element<'_, Message> {
    let mut block = column([]).spacing(8).push(
        row([])
            .align_y(Alignment::Center)
            .spacing(6)
            .push(text::heading(&a.title))
            .push(space::horizontal())
            .push(text::caption(a.plan)),
    );
    if let Some(problem) = a.problem {
        block = block.push(text::body(problem));
    }
    for window in &a.windows {
        block = block.push(limit(window));
    }
    block
        .push(
            row([])
                .spacing(8)
                .push(text::caption_heading("Routing"))
                .push(text::caption(&a.routing).width(Length::Fill)),
        )
        .into()
}

impl Panel {
    // Estimate once at open. Longer text or new rows scroll inside the same
    // surface instead of forcing the compositor to reposition the popup.
    pub fn popup_height(&self) -> u32 {
        if self.accounts.is_empty() {
            return 144;
        }
        let header_and_padding = 110;
        let separators = 25 * (self.accounts.len() - 1);
        let rows = self
            .accounts
            .iter()
            .map(|a| {
                let problem = if a.problem.is_some() { 29 } else { 0 };
                46 + 47 * a.windows.len() + problem
            })
            .sum::<usize>();
        (header_and_padding + separators + rows).min(584) as u32
    }
}

impl Meter {
    pub fn indicator(&self) -> Element<'_, Message> {
        let svg = match self.panel.signal {
            Signal::Normal => METER,
            Signal::Attention => CHECK,
            Signal::Unavailable => MISSING,
        };
        self.core
            .applet
            .icon_button_from_handle(widget::icon::from_svg_bytes(svg).symbolic(true))
            .on_press_with_rectangle(|offset, bounds| {
                Message::Toggle(Rectangle {
                    x: (bounds.x - offset.x).round() as i32,
                    y: (bounds.y - offset.y).round() as i32,
                    width: bounds.width.round() as i32,
                    height: bounds.height.round() as i32,
                })
            })
            .into()
    }

    fn content(&self) -> Element<'_, Message> {
        let header = column([])
            .spacing(2)
            .padding([12, 16])
            .push(text::title4("Remaining capacity"))
            .push(text::body(&self.panel.summary));
        let mut rows = column([]).spacing(12).padding(16).width(Length::Fill);
        if self.panel.accounts.is_empty() {
            rows = rows.push(text::body("Waiting for a valid read-only snapshot."));
        }
        for (i, a) in self.panel.accounts.iter().enumerate() {
            if i != 0 {
                rows = rows.push(divider::horizontal::default());
            }
            rows = rows.push(account(a));
        }
        column([])
            .width(360)
            .push(header)
            .push(divider::horizontal::default())
            .push(container(widget::scrollable(rows)).max_height(506))
            .into()
    }

    pub fn popup_view(&self) -> Element<'_, Message> {
        container(self.content())
            .class(theme::Container::Background)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    // Exercise the panel button and popup content without a live panel or account.
    pub fn preview(&self, name: &'static str) -> Element<'_, Message> {
        let strip = row([])
            .spacing(8)
            .width(360)
            .align_y(Alignment::Center)
            .push(text::heading("Meter"))
            .push(text::caption(format!("Synthetic preview · {name}")))
            .push(space::horizontal())
            .push(self.indicator());
        let mut body = column([]).spacing(8).push(strip);
        if self.preview_open {
            body = body.push(container(self.content()).class(theme::Container::Primary));
        }
        container(body)
            .padding(12)
            .center_x(Length::Fill)
            .height(Length::Fill)
            .class(theme::Container::WindowBackground)
            .into()
    }
}
