# notihub-ui — Stage 2 iced interface

`notihub-ui` (lib `notihub_ui`) is the stage-2 Rust interface of notiHub 1.0.0:
popup notification stack, notification centre / history panel, seven configuration
views, OSD and lock-key hints, rendered as Wayland layer-shell surfaces with
`iced 0.14` + `iced_layershell 0.19.1` (tiny-skia software renderer). It never
talks to D-Bus directly: all state comes from a `Backend::snapshot()` and all
actions leave through `Backend::send(Command)`. The final `notihub` binary wires
the daemon `DaemonHandle` into the `Backend` implementation (lead-owned
`src/adapter.rs`); this crate does not depend on `notihub-daemon`.

## Modules

| File | Responsibility |
| --- | --- |
| `src/model.rs` | Mirror of the daemon UI contract (`UISnapshot`, `UiNotification`, `UiHistory`, `UiHistoryRow`, `UiConfigState`, `LegacyHint`, `UiSnoozed`, `UiJob`, `UiOsd`) plus `Command`, `ControlExtras`, `MprisState`, `LevelState`, `LevelKind`, `MediaAction`, `ControlButton` |
| `src/backend.rs` | `Backend` trait (`snapshot`, `send`, optional `extras`, `style_overrides`, `apps`), `SharedBackend`, `FnBackend`, `AppEntryInfo` |
| `src/mock.rs` | In-memory `MockBackend` for tests/demo: honours every command (popup stack, history, search, grouping, snooze, config, theme/font, OSD, levels, media, buttons, app rules) and provides selectable scenarios |
| `src/style.rs` | `UiStyle` from snapshot config + `core::theme` / `core::font`; theme loading/fallback, accent, scale, width, margins, widgets/header order, outputs, validation (`validate_config_value`, `validate_style_value`, `normalize_font_value`) |
| `src/i18n.rs` | `en` / `zh_CN` catalogue and instant switching (`Language=system` follows locale), enum labels, config value formatting |
| `src/icons.rs` | Embedded `icons/*.svg` set (26 icons), recolouring and file/user icon loading |
| `src/widgets/common.rs` | Shared styles, buttons, inputs, togglers, progress bars, popup card merging/limiting, text truncation, size estimates and layer-shell `SurfaceSpec`s for popup/centre/OSD |
| `src/views/popup.rs` | Notification stack cards: merged per-app card + count, header parts (icon/app/time/snooze/settings/close), body, image placeholder, progress, actions, default action, inline reply input, closing state, hover events, "N more" hint |
| `src/views/centre.rs` | Control centre + history: title/unread/Show all/Clear, MPRIS card, volume/mic/brightness/backlight controls, DND, search, notification history (grouped/collapsible, per-app drill-down, remove/activate, empty states), snoozed, jobs, buttons grid, legacy hints, one-time centre hint |
| `src/views/config.rs` | Seven configuration categories (Basic display, Panel configuration, Popups & timeouts, Grouping & idle, Privacy & integration, Theme, Application management) with validation, save/delete/reload, Test/Restart/Back, read-only/error states, component styles, font settings, app rules |
| `src/views/osd.rs` | OSD surface: volume/mic/brightness/backlight/keyboard-brightness/text/progress/lock-key icons, fade in/hold/fade out, then one `ClearOsd` |
| `src/app.rs` | iced application state, message routing, layer-surface lifecycle (prewarmed popup + single centre/OSD surfaces, never rebuilt per notification), style refresh on file changes, OSD timer, keyboard handling (`Escape`) |
| `examples/ui_demo.rs` | Demo launcher backed by `MockBackend` (not installed) |

## Backend contract

```rust
pub trait Backend: Send + Sync + 'static {
    fn snapshot(&self) -> UISnapshot;
    fn send(&self, cmd: Command);
    fn extras(&self) -> ControlExtras { ControlExtras::default() }
    fn style_overrides(&self) -> StyleOverrides { StyleOverrides::default() }
    fn apps(&self) -> Vec<AppEntryInfo> { /* desktop scan */ }
}
pub fn run(backend: SharedBackend) -> iced_layershell::Result;
```

`UISnapshot` fields are identical to `notihub-daemon`'s `src/ui.rs`. The UI polls
`snapshot()`/`extras()` every 16 ms on the iced tokio runtime. `Command` covers
dismiss/action/reply/snooze, hover pause, history open/search/clear/remove/
activate/group/toggle-group/Show all, DND, config edit/delete/reload, legacy hint
dismiss, OSD clear, level/mute/media/button actions, `SetThemeStyle`, `SetFont`,
`TestNotification`, `RestartDaemon` (the lead adapter maps the last two to the
daemon/CLI). `ControlCall` exists for forward compatibility but the UI does not
send it.

`ControlExtras` carries control-centre widgets the daemon does not put in
`UISnapshot`: title, MPRIS state, volume/microphone/brightness/backlight levels
(0–100), buttons-grid entries and per-row count. If `extras.buttons` is empty the
UI falls back to parsing `[Button <name>]` groups from `config.values`.
`StyleOverrides` / `apps()` let the adapter supply edited theme styles, font
overrides and the application list; defaults are empty/desktop scan. Edits to
`SetThemeStyle` / `SetFont` are refreshed on file mtime changes as well as on
snapshot config changes (the adapter does not bump `revision` for those writes).

All strings are English/Simplified Chinese (`config.language` = system/en/zh_CN)
and switch immediately; Chinese text relies on the system font fallback. Theme
files come from `core::theme` (`themes/*.json` / user theme); a missing or broken
theme falls back to the built-in default while still allowing selection.

## Configuration views

The seven categories cover the 24 `core::notifyconfig` keys plus Appearance extras
(`ThemeFile`, `Theme`, `AccentColor`, `Scale` 0.6–2.0, `NotifyWidth` 240–900,
margins 0–2000, position, centre position, header parts, widgets, `BodyLines`,
`CentreBodyLines`, `ButtonsPerRow`, outputs, `Solidity`) and per-app rule groups
(`Rule app-<name>`: `skip_display`, `history_ignore`, `always_collapsed`,
`timeout`, `snooze`). Values are validated in the UI with the same limits as
`core::notifyconfig`/`core::apps` before being sent via `Command::EditConfig` /
`DeleteConfigKey`. `DoNotDisturb` is deliberately rejected as a config key
(PRD 7.4). Read-only configurations show a banner and refuse saves; adapter
errors surface in the red error bar. Theme category also includes component
styles (`core::theme::STYLE_SPECS`) and popup/panel font settings
(`core::font::FontConfig`). Escape closes the config view back to the history
list first, then clears search, then resets the group filter, then closes the
centre.

## Demo / acceptance scenarios

```sh
cargo run -p notihub-ui --example ui_demo -- normal
NOTIHUB_UI_SCENARIO=history cargo run -p notihub-ui --example ui_demo
NOTIHUB_UI_START_VIEW=config:5 cargo run -p notihub-ui --example ui_demo -- config
```

Scenarios: `normal`, `empty`, `full`, `history`, `history200`, `config`, `theme`,
`apps`, `osd`, `longtext`, `zh_CN`. `NOTIHUB_UI_START_VIEW=config[:N]` opens the
configuration view (category index 0–6) directly.

## Verification

- `cargo test -p notihub-ui --locked` — EXIT 0 (45 tests: model/mock commands,
  merging/limit, truncation, validation, theme fallback, i18n switching, surface
  specs).
- `cargo build -p notihub-ui --locked` / `--release --locked` — EXIT 0.
- Headless rendering checked in nested `kwin_wayland --virtual 1280x800` with
  `spectacle` screenshots: `screenshots/ui_demo-normal-popup.png` (popup stack)
  and `screenshots/ui_demo-history-centre.png` (notification centre).
- The real `notihub` binary (daemon + UI) was also smoke-rendered in the same
  nested compositor by the lead.

## Known limitations / not verified in stage 2

- Full Tab traversal and screen-reader accessibility (P1) are out of scope.
- Pointer hover/pause, clicks, inline reply typing/IME and Escape were exercised
  through code paths and the mock backend; automated input injection was not
  available in this environment, so real keyboard/mouse focus behaviour under
  KWin/Plasma remains to be manually verified.
- The centre and OSD are single surfaces per process; configured output names
  (`NotifyOutput`/`CentreOutput`/`OsdOutput`) are read and applied on creation,
  but per-output replication across multiple monitors and changing output of an
  existing surface are not implemented (recreation requires a restart).
- Notification images are shown as placeholders; `image://` daemon image sources
  are not fetched by the UI (the contract exposes no image bytes in the
  snapshot).
- The application management list shows desktop applications from the catalog;
  system services are not executed/listed (empty state).
- Tray icon / unread indicator and MPRIS/volume/media are daemon/extras
  responsibilities; the UI only renders `extras()` and emits commands.
- `notihub-ui` uses the softbuffer/tiny-skia backend; hidden surfaces collapse to
  1x1 pixels to stay compatible with KWin buffer-release behaviour.
