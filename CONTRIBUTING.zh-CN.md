<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 贡献指南

[English](CONTRIBUTING.md) | **简体中文**

译自 CONTRIBUTING.md

notiHub 是一个 Rust workspace。日常使用见[用户指南](docs/notihub/USER-GUIDE.zh-CN.md)；从 glassosd 升级见[迁移指南](docs/notihub/MIGRATION.zh-CN.md)。

## 主题

主题是最容易、也最有用的贡献方式。主题是 `themes/` 中的一个 JSON 文件；主题键的说明见 `man notihubrc`（THEMES 节）。

```bash
notihubctl edit-theme        # 复制当前主题到用户配置并打开
```

把它放进 `themes/` 并提交 PR。请附上一张在纯色背景上拍摄的截图。图标集采用 CC0-1.0；主题遵循项目许可证。

## 构建

构建需要 Rust 1.88 或更新版本、Cargo，以及仓库跟踪的 `Cargo.lock`。部分 vendored crate 还需要 C 工具链、`pkg-config` 与 Wayland/xkbcommon 开发头文件：Debian/Ubuntu 安装 `build-essential pkg-config libxkbcommon-dev libwayland-dev`；Fedora 安装 `gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel`。

```bash
git clone https://github.com/ziogn/notiHub.git
cd notiHub
cargo build --release --locked -p notihub-daemon -p notihub-cli
```

产物为 `target/release/notihub`、`target/release/notihubctl` 与 `target/release/notihub-setup`。打包方式见 `packaging/build-deb.sh` 与 `packaging/notihub.spec`，CI 说明见 [docs/notihub/ci.md](docs/notihub/ci.md)。

运行时可选依赖：`wpctl`（PipeWire）或 `pactl` 用于音量，`brightnessctl` 用于亮度 OSD，`canberra-gtk-play`/`paplay`/`pw-play` 用于声音，其余 helper 见[用户指南](docs/notihub/USER-GUIDE.zh-CN.md)。

## 代码

```bash
systemctl --user stop notihub     # 开发时释放总线名称
cargo run --release --locked -p notihub-daemon
```

也可以构建一次后直接运行 `target/release/notihub`。日志级别由 `NOTIHUB_LOG`（`error`、`warn`、`info`、`debug`、`trace`；默认 `info`）控制。

### 测试

```bash
cargo test --locked --workspace
```

核心测试套件位于 `crates/notihub-core/tests/`（`tst_model`、`tst_history`、`tst_config_rules`、`tst_appearance`、`tst_migration`、`tst_golden`，夹具在 `fixtures/golden/` 下）。`crates/notihub-daemon/tests/` 与 `crates/notihub-cli/tests/` 中的守护进程和 CLI 测试针对私有 `dbus-daemon` 与临时 HOME/XDG 目录树运行，不会触碰你的会话总线或自己的配置。`crates/notihub-extras/tests/` 中的集成测试使用 mock 服务，未安装 `dbus-daemon` 时跳过。

CI 会在推送到 `main` 和拉取请求时，在 [docs/notihub/ci.md](docs/notihub/ci.md) 所述的 Debian 与 Fedora 容器中运行该套件；RPM spec 的 `%check` 会在每次构建时运行 `cargo test --release --locked -p notihub-core`。

其中几乎每个用例都对应一个曾先影响到用户的 bug——一个带标签的通知，其重复通知会重置停留计时并生成一张永远无法过期的卡片；一个在文件已被截断后才读取的 `HistoryLength`；一个在四个通知排队时屏幕上仍留有“+2 more”的队列。如果你修复了 `crates/notihub-core/src/model.rs`、`history.rs`、`rules.rs` 或 `sound.rs` 中的某个问题，请补上本可以捕获它的用例。决策就发生在这些文件里；其他部分都只是绘制。

少数测试会等待真实时间，因为过期*就是*真实时间。它们的余量刻意设得很宽——一个在机器繁忙时失败的测试只会教人忽略它。

### 手动测试

`tools/demo-notifications.sh` 通过 `notify-send` 逐一演示各种通知行为：堆叠、限流、合并、按标签替换、操作按钮与紧急程度。提交 PR 前运行它，观察弹窗与通知中心。`notihubctl test` 会发送一组较短的示例通知，`notihubctl history show` 会打开通知中心以便查看结果。

### 项目规范

- **每个文件都需要 SPDX 头。** `REUSE.toml` 覆盖无法携带注释的文件。
- **注释解释为什么，而不是做什么。** 有些值看起来随意，其实并非如此；说明尝试过哪个值以及为何失败的那条注释才是关键。
- **任何 Plasma 特有的功能都必须降级，而不是失败。** 请在运行时检查，并在 info 级别记录日志。notiHub 也可在 Hyprland、sway 及其他 wlr-layer-shell 合成器上运行。
- **不为旧的 glassosd 名称保留兼容别名。** 二进制、D-Bus 名称、配置路径与环境变量全部改名；见[迁移指南](docs/notihub/MIGRATION.zh-CN.md)。
- 许可证为 GPL-2.0-or-later，不可更改——原因见 [LICENSE](LICENSE)。`crates/notihub-ui/icons/` 中的图标采用 CC0-1.0。

## 报告 bug

请参见 issue 模板。最常见的报告——“应用 X 的通知永远收不到”——通常是 [portal 后端](docs/zh-CN/portal-routing.md)的问题，而不是 bug。
