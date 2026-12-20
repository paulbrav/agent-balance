//! A passive COSMIC indicator. Never launch a collector or run a provider command.
mod panel;
mod snapshot;
mod view;

use cosmic::app::{Core, Settings, Task};
use cosmic::iced::{self, Rectangle, Size, Subscription, window::Id};
use cosmic::surface::action::{app_popup, destroy_popup};
use cosmic::{Application, Element};
use panel::Panel;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, process::ExitCode};

enum Input {
    Runtime(Option<PathBuf>),
    Preview(&'static str, &'static [u8]),
    Demo(&'static [u8]),
}

impl Input {
    fn panel(&self) -> Panel {
        match self {
            Self::Runtime(path) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                Panel::render(path.as_deref().and_then(snapshot::read), now)
            }
            Self::Preview(_, bytes) | Self::Demo(bytes) => {
                let example = snapshot::parse(bytes);
                let now = example.as_ref().map_or(0, |s| s.generated_at);
                let mut panel = Panel::render(example, now);
                if matches!(self, Self::Demo(_)) {
                    panel.summary = format!("Demo · {}", panel.summary);
                }
                panel
            }
        }
    }

    fn parse(args: &[String]) -> Option<Self> {
        match args {
            [] => Some(Self::Runtime(
                env::var_os("XDG_RUNTIME_DIR")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join("agent-balance-meter.json")),
            )),
            [flag, name] if flag == "--preview" || flag == "--demo" => {
                let (label, bytes): (&str, &[u8]) = match name.as_str() {
                    "healthy" => ("Healthy", snapshot::HEALTHY),
                    "mixed" => ("Mixed", snapshot::MIXED),
                    "offline" => ("Offline", snapshot::OFFLINE),
                    "missing" => ("Missing", &[]),
                    _ => return None,
                };
                Some(if flag == "--preview" {
                    Self::Preview(label, bytes)
                } else {
                    Self::Demo(bytes)
                })
            }
            _ => None,
        }
    }
}

struct Meter {
    core: Core,
    input: Input,
    panel: Panel,
    popup: Option<Id>,
    preview_open: bool,
}

#[derive(Clone, Debug)]
enum Message {
    Refresh,
    Toggle(Rectangle<i32>),
    Closed(Id),
}

impl Application for Meter {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = Input;
    type Message = Message;
    const APP_ID: &'static str = "io.github.paulbrav.Meter";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, input: Input) -> (Self, Task<Message>) {
        core.window.use_template = false;
        let panel = input.panel();
        (
            Self {
                core,
                input,
                panel,
                popup: None,
                preview_open: true,
            },
            Task::none(),
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        match self.input {
            Input::Preview(..) | Input::Demo(_) => Subscription::none(),
            Input::Runtime(_) => {
                iced::time::every(Duration::from_secs(15)).map(|_| Message::Refresh)
            }
        }
    }

    fn on_escape(&mut self) -> Task<Message> {
        if matches!(self.input, Input::Preview(..)) {
            return iced::exit();
        }
        if let Some(id) = self.popup.take() {
            return Task::done(cosmic::Action::Surface(destroy_popup(id)));
        }
        Task::none()
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
        Some(Message::Closed(id))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Refresh => self.panel = self.input.panel(),
            Message::Closed(id) if self.popup == Some(id) => self.popup = None,
            Message::Closed(_) => {}
            Message::Toggle(_) if matches!(self.input, Input::Preview(..)) => {
                self.preview_open = !self.preview_open;
            }
            Message::Toggle(bounds) => {
                if let Some(id) = self.popup.take() {
                    return Task::done(cosmic::Action::Surface(destroy_popup(id)));
                }
                let Some(parent) = self.core.main_window_id() else {
                    return Task::none();
                };
                self.panel = self.input.panel();
                let id = Id::unique();
                self.popup = Some(id);
                let popup = app_popup::<Self>(
                    |_| Default::default(),
                    move |app| {
                        // Fixed Wayland popups also work with xdg-shell v2, which
                        // cannot reposition an auto-sized surface as the feed changes.
                        let height = app.panel.popup_height();
                        let mut settings = app.core.applet.get_popup_settings(
                            parent,
                            id,
                            Some((360, height)),
                            None,
                            None,
                        );
                        settings.positioner.anchor_rect = bounds;
                        settings
                    },
                    Some(Box::new(|app| app.popup_view().map(cosmic::Action::App))),
                );
                return Task::done(cosmic::Action::Surface(popup));
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        match self.input {
            Input::Runtime(_) | Input::Demo(_) => self.indicator(),
            Input::Preview(name, _) => self.preview(name),
        }
    }

    fn view_window(&self, _: Id) -> Element<'_, Message> {
        self.popup_view()
    }

    fn style(&self) -> Option<iced::theme::Style> {
        (!matches!(self.input, Input::Preview(..))).then(cosmic::applet::style)
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match Input::parse(&args) {
        Some(input @ Input::Preview(..)) => {
            let height = match input {
                Input::Preview("Missing", _) => 204.,
                Input::Preview("Mixed", _) => 660.,
                _ => 606.,
            };
            let settings = Settings::default()
                .size(Size::new(388., height))
                .resizable(None);
            cosmic::app::run::<Meter>(settings, input)
        }
        Some(input) if env::var_os("COSMIC_PANEL_NAME").is_some() => {
            cosmic::applet::run::<Meter>(input)
        }
        _ => {
            eprintln!("Use the COSMIC panel or --preview healthy|mixed|offline|missing");
            return ExitCode::FAILURE;
        }
    };
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        eprintln!("Meter could not open its Wayland surface");
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests;
