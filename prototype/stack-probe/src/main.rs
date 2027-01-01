use iced::widget::{column, text};
use iced::{Alignment, Element, Length, Task};
use iced_layershell::application;
use iced_layershell::reexport::Anchor;
use iced_layershell::settings::{LayerShellSettings, Settings};
use iced_layershell::to_layer_message;
use std::time::{Duration, Instant};

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Tick,
}

fn main() -> Result<(), iced_layershell::Error> {
    let t0 = Instant::now();
    let result = application(State::default, namespace, update, view)
        .settings(Settings {
            layer_settings: LayerShellSettings {
                size: Some((360, 120)),
                anchor: Anchor::Bottom | Anchor::Right,
                margin: (20, 20, 20, 20),
                ..Default::default()
            },
            ..Default::default()
        })
        .subscription(subscription)
        .run();
    eprintln!("probe: exited after {:?}", t0.elapsed());
    result
}

#[derive(Default)]
struct State { t0: Option<Instant> }

fn namespace() -> String { "notihub-probe".into() }

fn subscription(_: &State) -> iced::Subscription<Message> {
    iced::time::every(Duration::from_millis(1500)).map(|_| Message::Tick)
}

fn update(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::Tick => {
            if state.t0.is_none() { state.t0 = Some(Instant::now()); eprintln!("probe: first tick"); }
            else { eprintln!("probe: second tick, closing"); return iced::exit(); }
        }
        _ => {}
    }
    Task::none()
}

fn view(_: &State) -> Element<'_, Message> {
    column![text("notiHub probe").size(24)].padding(20).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).into()
}
