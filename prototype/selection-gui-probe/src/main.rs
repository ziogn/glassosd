use iced::widget::{column, text};
use iced::{Alignment, Element, Event, Length, Task};
use iced_layershell::reexport::{
    Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::{daemon, to_layer_message};
use std::time::{Duration, Instant};

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    Input(Event),
}

#[derive(Default)]
struct State {
    t0: Option<Instant>,
    opened: bool,
    second: Option<IcedId>,
    ticks: u32,
}

fn namespace() -> String {
    "notihub-gui-probe".into()
}

fn subscription(_: &State) -> iced::Subscription<Message> {
    iced::Subscription::batch(vec![
        iced::time::every(Duration::from_millis(700)).map(|_| Message::Tick),
        iced::event::listen().map(Message::Input),
    ])
}

fn update(state: &mut State, message: Message) -> Task<Message> {
    match message {
        Message::Input(ev) => {
            if let Event::Keyboard(k) = &ev {
                eprintln!("gui-probe: KEYBOARD EVENT {k:?}");
            }
            Task::none()
        }
        Message::Tick => {
            state.ticks += 1;
            if state.t0.is_none() {
                state.t0 = Some(Instant::now());
                eprintln!("gui-probe: first tick");
            }
            if !state.opened {
                state.opened = true;
                let (id, task) = Message::layershell_open(NewLayerShellSettings {
                    size: Some((220, 60)),
                    layer: Layer::Overlay,
                    anchor: Anchor::Top | Anchor::Left,
                    exclusive_zone: Some(0),
                    margin: Some((10, 10, 10, 10)),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::Active,
                    events_transparent: false,
                    namespace: Some("notihub-gui-probe-2".into()),
                });
                state.second = Some(id);
                eprintln!("gui-probe: opened second window id={id:?}");
                return task;
            }
            if state.ticks >= 5 {
                eprintln!("gui-probe: exiting after {:?}", state.t0.unwrap().elapsed());
                return iced::exit();
            }
            Task::none()
        }
        _ => Task::none(),
    }
}

fn view(state: &State, window: IcedId) -> Element<'_, Message> {
    let which = if Some(window) == state.second { "second" } else { "main" };
    column![text(format!("notiHub gui probe {which}")).size(18)]
        .padding(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .into()
}

fn main() -> Result<(), iced_layershell::Error> {
    let t0 = Instant::now();
    let res = daemon(State::default, namespace, update, view)
        .settings(Settings {
            layer_settings: LayerShellSettings {
                size: Some((320, 100)),
                anchor: Anchor::Bottom | Anchor::Right,
                margin: (20, 20, 20, 20),
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                start_mode: StartMode::Active,
                ..Default::default()
            },
            ..Default::default()
        })
        .subscription(subscription)
        .run();
    eprintln!("gui-probe: exited after {:?}", t0.elapsed());
    res
}
