// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo UI backed by the in-memory [`MockBackend`]. Not installed; used for
//! headless screenshot acceptance and manual exploration.
//!
//! Usage: `cargo run -p notihub-ui --example ui_demo -- [scenario]`
//! or `NOTIHUB_UI_SCENARIO=history cargo run -p notihub-ui --example ui_demo`.
//! Scenarios: normal, empty, full, history, history200, config, theme, apps,
//! osd, longtext, zh_CN. `NOTIHUB_UI_START_VIEW=config[:N]` opens a
//! configuration category directly.

use notihub_ui::{run, MockBackend, SharedBackend};
use std::sync::Arc;

fn main() -> Result<(), iced_layershell::Error> {
    let scenario = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("NOTIHUB_UI_SCENARIO").ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "normal".to_string());
    let backend: SharedBackend = Arc::new(MockBackend::new(&scenario));
    run(backend)
}
