# notiHub 阶段 0：Rust 技术栈选型验证报告

- 日期：2027-01-01（Asia/Shanghai）
- 任务：`tree=tree-0b108f6d195a5390` / `stage0-rust`
- 依据：[`PRD-notiHub重写与打包.md`](../prd/PRD-notiHub重写与打包.md) `7.4「技术约束与集成」、`7.6 决策表第 297–298 行（Rust 技术选型逐项验证、不可行项必须给出等价替代、结果由维护者确认后冻结）
- 工作目录：`/home/ziogn/vsprojects/glassosd`
- 约束遵守：未修改 PRD，未修改 `crates/` 下任何文件；新增验证代码只放在 `prototype/selection-probe/` 与 `prototype/selection-gui-probe/`；用户真实会话总线只做只读 introspection，未注册持久服务、快捷键或托盘图标，未写用户配置（配置/主题/字体均复制到临时目录后验证）；私有 D-Bus 均通过 `dbus-run-session` 启动。
- 验证环境：Debian GNU/Linux 13 (trixie)，KDE Plasma / KWin 6.3.6 Wayland，`WAYLAND_DISPLAY=wayland-0`，`rustc/cargo 1.100.0`，`dbus-daemon`（`dbus-run-session`），Cargo registry 本地缓存 + 已固定 `Cargo.lock`。未联网安装新 crate；`cargo metadata --offline` 因需要 HTTP 解析 registry 失败（EXIT=101），版本/许可信息改由本地 `Cargo.lock` 与 registry 源包 `Cargo.toml` 读取。

## 1. 结论摘要

| # | 验证项 | 结论 | 冻结建议 |
| --- | --- | --- | --- |
| 1 | GUI 框架 | **可行** | 采用 `iced 0.14.0` + `iced_layershell 0.19.1`，tiny-skia 软件渲染；MIT；Rust ≥1.88；不依赖 Qt6/KF6 运行库 |
| 2 | Wayland / layer-shell | **可行但有限制** | KWin 6.3.6 上创建/配置/首帧与多窗口均通过；每条通知新建 surface 的既有开销约 52 ms，**必须常驻/预热 surface**；真实键盘焦点与文本输入未注入验证 |
| 3 | D-Bus 与门户 | **可行** | 采用 `zbus 5.19.2`（MIT，Rust ≥1.87）；私有总线注册/调用/signal/PropertiesChanged 全部通过；门户接口完整规范一致性与 v1 中继待阶段 1 对照旧实现与真实门户联调 |
| 4 | 全局快捷键 | **可行但有限制** | KDE 上 `org.kde.kglobalaccel` D-Bus 可用（只读 introspection + mock 探针通过）；非 KDE 无该服务时回退 xdg-desktop-portal GlobalShortcuts（当前 KDE 会话存在接口）、合成器键绑定调用 `notihubctl` 或应用内快捷键；探针签名/信号大小写需按真实 XML 修正 |
| 5 | 托盘 / StatusNotifierItem | **可行但有限制** | 采用 `ksni 0.3.9`（tokio feature，Unlicense）；无 watcher 时返回错误但不崩溃；`assume_sni_available(true)` 与 watcher 注册均可运行；真实 Plasma 面板显示未验证 |
| 6 | MPRIS | **可行** | 用 zbus 直接实现/只读查询；mock 与当前会话 3 个真实播放器只读枚举均通过；未调用任何播放控制方法；`mpris 2.1.0` 缓存可用但未编译、未采用 |
| 7 | KConfig INI/JSON 读写 | **可行但有限制** | `notihub-core` 自研 KConfig 风格 INI 解析（无外部 INI crate）；真实旧配置、字体 JSON、11/11 旧主题副本读取通过；注释/未知键保留、原子写、与 kwriteconfig6/kreadconfig6 双向读取通过；`[$e]`/`[$i]` 键 flag、`$HOME` 展开、列表转义逗号不支持 |
| 8 | 外部工具调用 | **可行但有限制** | `CommandPlan` 直接 argv，不经隐式 shell，空格/元字符参数原样传递；**发现规则在 `sh -c '...'` 脚本内写占位符时通知内容会被 shell 解释**（探针确认可创建 marker 文件），阶段 1 必须处理该注入面 |

**没有「不可行」项**；第 2、4、5、7、8 项的限制与等价替代见第 5 节，未验证项见第 6 节。Rust 最低版本按 **1.88** 冻结（`iced 0.14.0` 的 `rust-version = "1.88"`；`zbus 5.19.2` / `zvariant 5.15.2` 为 1.87），CI 与文档不得降级依赖。

## 2. 逐项验证表

| # | 项目 | 实际验证（本轮） | 结论 | 限制 / 未覆盖 |
| --- | --- | --- | --- | --- |
| 1 | GUI 框架 | `selection-gui-probe`（iced 0.14 + iced_layershell 0.19.1）release 构建 EXIT=0，真实 KWin Wayland 运行 EXIT=0；`stack-probe` EXIT=0；双窗探针 peak RSS 11.0 MiB、CPU 0.05 s / 3.5 s；单窗 10.9 MiB、0.06 s / 3.0 s；`ldd` 仅 libgcc_s/libm/libc/ld-linux，无 Qt/KF6 | 可行 | 备选框架（GTK4/egui/Slint/raw layer-shell）未编译实跑；完整应用冷启动/空闲 RSS/动画 CPU 未测；软件渲染在 1440p/200% 缩放与持续动画下的开销待测 |
| 2 | Wayland/layer-shell | 既有 stack-probe：get_layer_surface 到首个 `wl_surface.attach` 约 52 ms；本轮多窗：daemon + `#[to_layer_message(multi)]` + `layershell_open` 创建第二窗口 `Id(2)`，两 surface 建立；事件订阅收到 `ModifiersChanged`；私有总线独占名重复尝试返回 `NameTaken` | 可行但有限制 | 每条通知新建 surface 约 52 ms，无法给 Notify→首帧 P95 ≤50 ms 留余量 → 需常驻/预热复用 surface；未做真实按键/鼠标注入（无 wtype/ydotool），键盘焦点、IME、点击、输入区域未验证；仅测 KWin 6.3.6 |
| 3 | D-Bus 与门户 | 私有 `dbus-run-session`：`org.notihub.Daemon`、`org.freedesktop.impl.portal.desktop.notihub` 注册成功；重复占用返回 `NameTaken`；Control `version=1/dnd=false/ping="pong:hello"`；Dnd PropertiesChanged 与自定义 StateChanged 并发收到；Portal v2 `SupportedOptions` 键 `button-purpose`/`category`，并发 AddNotification + ActionInvoked 收到，RemoveNotification 完成；`BecomeMonitor` 可监听 `org.kde.osdService`；真实会话只读 BecomeMonitor 返回 Ok | 可行 | 探针接口是最小示意，签名/参名/字典字段未逐字对照完整 portal 规范；v1 中继路径未运行；未与真实 xdg-desktop-portal 前端、沙箱应用联调；BecomeMonitor 仅验证会话总线同用户策略 |
| 4 | 全局快捷键 | 真实会话只读 `gdbus introspect org.kde.kglobalaccel /kglobalaccel` EXIT=0（属主 `:1.24`，kwin_wayland）；私有 mock：doRegister、setShortcut 返回 `[269025042,0]`、YourShortcutGotChanged 回调、shortcut 回读、isGlobalShortcutAvailable 均通过（EXIT=0）；无服务时返回 `ServiceUnknown`（EXIT=0） | 可行但有限制 | 探针接口与真实 XML 有差异：真实 `isGlobalShortcutAvailable(i key, s component)` 参数顺序相反；真实信号为 `yourShortcutGotChanged(as, ai)` 与 `yourShortcutsChanged(as, a(ai))`（小写开头），探针使用 zbus 默认 PascalCase 模拟，阶段 1 必须按 XML 重写并做真实 KWin 联调；按约束未在真实会话注册快捷键，故真实触发未验证 |
| 5 | 托盘 / SNI | 私有总线 `tray nowatcher`：`spawn=Err(Watcher(ServiceUnknown(...)))` 后正常退出、无 panic，EXIT=0；`tray assume`：`assume_sni_available(true)` 成功并常驻（timeout 124，预期）；`tray watcher`：内置 watcher mock（host=true）收到 `RegisterStatusNotifierItem`、spawn Ok 并常驻（timeout 124，预期） | 可行但有限制 | 未在真实 Plasma 系统托盘显示图标（避免写用户会话）；未验证真实 watcher 隐藏/重启/多实例；`ksni 0.4.0` 需 Rust 1.89 未采用；Unlicense 需许可评审记录 |
| 6 | MPRIS | 私有总线 `mpris-mock` EXIT=0：Identity/PlaybackStatus=Playing/Metadata 键 `xesam:artist,xesam:title`；真实会话 `mpris-real` 只读 EXIT=0：枚举 3 个播放器（Nons、edge.instance751694、waydroid）并读到 Identity/PlaybackStatus/Metadata 键数与标题 | 可行 | 仅属性只读，未测 MPRIS 信号、完整 metadata 变体、部分播放器不暴露属性/实例名变化；未编译 `mpris 2.1.0` crate；未调用任何播放控制方法 |
| 7 | KConfig INI/JSON | `config` 探针 EXIT=0：真实 `~/.config/glassosdrc` 副本读回 `Limit=8, HistoryLength=200, Timeout=2000, TimeoutLow=1000, TimeoutCritical=0, HoverPause=true, NewestFirst=true, Portal=true, NotifyWidth=571, ThemeFile=luxury-dark, Theme=dark, NotifyPosition=bottom-right`；编辑副本保留顶部/键注释、`UnknownKey=keep`、新增 `NewKey=hello world`；字体 JSON 读取、`set_font_size(panel,title,22)` 重载成功、未知字段保留；11/11 旧主题解析，`from_config` 按 luxury-dark 加载 107 键，坏主题 `loaded=false errors=1`；kwriteconfig6 写入 9 键全部 EXIT=0，notiHub 读回；notiHub 写入 8 键，kreadconfig6 全部 EXIT=0 读回等值 | 可行但有限制 | `get_list` 不识别转义逗号（`ListEscaped` 的 `get_list` 结果为 `["a","b\\","c"]`，语义与 KConfig 不同）；不解释键 flag `[$e]`/`[$i]`；不展开 `$HOME`（kreadconfig6 对 `Expand[$e]` 输出 `/home/ziogn`）；未覆盖全部旧配置键/系统预设/注释与转义极端组合；源码未修改，边界修复留阶段 1 |
| 8 | 外部工具调用 | `exec` 探针 EXIT=0：规则 `/bin/sh -c 'echo "$1" > "$2"; echo "$3" >> "$2"' _ %s <out> %b` 生成 argv 精确、通知 summary 含 `; touch ... $(...)` 与反引号命令时 `arg_exact_summary=true`、`shell_side_effect_files=[]`；直接 `CommandPlan` printf 参数原样输出且无 marker；`ldd` 无 Qt/KF6 | 可行但有限制 | 显式 `/bin/sh -c '...'` 脚本内嵌占位符时，`expand_placeholders` 会把通知内容内联进脚本：探针 `/bin/sh -c 'echo "%s"'` + summary `x $(touch marker)` **实际创建了 marker 文件**（`inline_placeholder_inside_sh_script_injection_file_exists=true`，已清理）；阶段 1 必须处理此注入面 |

## 3. 分项验证详情

### 3.1 GUI 框架（iced 0.14）

- 选定：`iced 0.14.0` + `iced_layershell 0.19.1`；`default-features = false`，features 为 `["tiny-skia", "wayland", "thread-pool", "crisp", "advanced", "image", "tokio"]`（见 [`prototype/stack-probe/Cargo.toml`](../../prototype/stack-probe/Cargo.toml)）。`iced_layershell` 依赖 `layershellev 0.19.1` 直接创建 `wlr-layer-shell-unstable-v1` surface；渲染走 `iced_tiny_skia 0.14.1` 软件渲染，不启用 wgpu/GPU 后端。
- 依赖与补丁：`prototype/stack-probe/Cargo.toml` 通过 `[patch.crates-io] iced_exdevtools = { path = "vendor/iced_exdevtools" }` 使用 vendored `iced_exdevtools 0.19.1`，修复 `src/keymap.rs` 的 wildcard 分支编译问题（MIT）。这是当前选型唯一的非 registry 依赖补丁，阶段 1 需跟踪上游修复并记录维护成本；`cargo build` 通过。
- 实测：`selection-gui-probe` 用与 stack-probe 相同的依赖/feature（独立 `[workspace]` 与独立 `Cargo.lock`）构建 release EXIT=0（47.94 s），真实 KWin Wayland 运行 EXIT=0；`stack-probe` release EXIT=0，3.0 s 自动退出。两窗口探针峰值 RSS 11.0 MiB、CPU 0.05 s / 3.5 s；单窗口 10.9 MiB、0.06 s / 3.0 s（采样方法见第 8 节）。release 二进制 6.4–6.5 MiB（strip）。
- 依赖面：`ldd` 仅 `linux-vdso`、`libgcc_s.so.1`、`libm.so.6`、`libc.so.6`、`ld-linux`；`readelf -d` NEEDED 仅 libgcc_s/libm/libc；`strings` 显示运行时通过 `dlopen` 使用 `libwayland-client.so.0` 与 `libxkbcommon.so.0`（因此打包仍需声明这两个发行版运行库）；字体配置由纯 Rust `fontconfig_parser` 读取 `/etc/fonts/fonts.conf` 等，不链接 libfontconfig；无 Qt6/KF6 动态库或字符串。
- 为何选它：① 唯一在现有原型中同时满足 layer-shell、多窗口、自定义视觉/主题与「安装后不依赖 Qt6/KF6 运行库」的纯 Rust 路径；② tiny-skia 避免 GPU/EGL/Vulkan 驱动兼容面，对 Plasma/Hyprland/sway/river/Wayfire/labwc 等目标合成器更稳；③ MIT 许可与 GPL-2.0-or-later 兼容；④ 观测到的驻留内存与 CPU 远低于基线（但最小探针不能替代完整 KPI 测量）。
- 备选初筛（**均未在本轮编译/运行，未验证**）：GTK4 + gtk4-layer-shell（C 运行库依赖面更大，需额外验证 Debian 12/Fedora 42 可得性与主题/布局一致性）；egui/eframe（即时模式重绘、layer-shell 非一等支持、CJK/复杂文本需自建 shaping 方案）；Slint（许可与自定义 layer-shell 接入需评审）；直接用 `layershellev`/`smithay` + tiny-skia 自绘（维护成本高：文本 shaping、控件、IME、可访问性都要自建）；Qt6/KF6（违反 7.4「不依赖 Qt6/KF6 运行库」且与 KPI-2 内存目标冲突，排除）。
- 风险：`iced_layershell` 为社区 crate（0.19.1，与 iced 0.14 强耦合），iced 升级可能滞后；软件渲染在高分辨率/高缩放/大面积动画/长列表滚动时 CPU 放大，需在参考机按 100%/125%/150%/200% 缩放实测；文字 shaping 依赖 cosmic-text/fontdb，和 Qt 的字体回退/度量可能有差异（视觉基线需 golden 截图对照）；完整应用需加载主题、图标和 CJK 字体，内存/启动会高于最小探针。缓解：通知/OSD surface 小尺寸、按需重绘、限制同时动画；如 CPU 不达标再评估 `iced` 的 wgpu 后端（需新增 GPU/EGL 依赖，未验证）。

### 3.2 Wayland / layer-shell（iced_layershell 0.19.1）

- 既有 stack-probe 结果：release 构建 EXIT=0，当前 Plasma Wayland 实跑 EXIT=0，3 s 自动退出；`get_layer_surface` 到首个 `wl_surface.attach` 约 **52 ms**（由前序 stack-probe 实测提供，本轮未重测）。
- 本轮多窗口探针：`prototype/selection-gui-probe` 使用 `iced_layershell::daemon`、`#[to_layer_message(multi)]`，主窗口 `LayerShellSettings { size: Some((320,100)), anchor: Bottom|Right, margin: (20,20,20,20), keyboard_interactivity: OnDemand, start_mode: StartMode::Active }`；首个 Tick 调 `Message::layershell_open(NewLayerShellSettings { size: Some((220,60)), layer: Overlay, anchor: Top|Left, exclusive_zone: Some(0), margin: Some((10,10,10,10)), keyboard_interactivity: None, output_option: OutputOption::Active, events_transparent: false, namespace: Some("notihub-gui-probe-2") })` 打开第二窗口，第 5 个 Tick 退出。真实运行输出：`first tick`、`opened second window id=Id(2)`、`KEYBOARD EVENT ModifiersChanged(Modifiers(0x0))`、`exiting after 1.929s`、`exited after 3.505s`，EXIT=0。结论：多窗口创建与事件订阅在本机 KWin 可用。
- API 约束（来自 `iced_layershell 0.19.1` 源码）：`LayerShellSettings` 支持 anchor/layer/exclusive_zone/size/margin/keyboard_interactivity/start_mode/events_transparent；`StartMode::Background` 之外必须给出 `size`（否则运行前 assert panic）；`KeyboardInteractivity::{None, OnDemand, Exclusive}` 可在运行时通过 action 改变；`actions` 还提供 SetInputRegion、NewLayerShell、NewPopUp、RemoveWindow 等；`Settings` 有 fonts/default_font/default_text_size/antialiasing/virtual_keyboard_support/with_connection。
- 关键约束：**每条通知新建 layer surface 的初始化成本约 52 ms**，而 KPI-3 要求隔离测量 Notify→弹窗首帧 P95 ≤50 ms。因此阶段 1 不能为每条通知 `layershell_open` 新 surface，必须：按输出/用途维护常驻 surface（或预热池），通知到达时只更新内容并显示，或复用同一 surface 的隐藏/显示；第二条 surface 的创建时间本轮未计时。需在阶段 1 用 `tools/bench/measure.py` 实测「常驻 surface 显示首帧」与「新建 surface」两条路径。
- 输入/焦点：弹窗与 OSD 的「不抢焦点」应使用 `KeyboardInteractivity::None`（或 `OnDemand` 配合事件区域）；通知中心可用 `OnDemand`/`Exclusive` 获取键盘；事件订阅已能收到 iced 键盘事件。**未验证**：本轮无 wtype/ydotool 等输入注入工具，未验证真实按键、鼠标点击、文本输入/IME、焦点切换、`events_transparent` 点击穿透与输入区域；仅观察到 `ModifiersChanged`。阶段 1 需在 KWin 上做人工/自动化输入验收（PRD 7.4 交互清单）。
- 单实例：不是 layer-shell 能力；用 D-Bus 独占名（`org.notihub.Daemon`，探针中重复占用返回 `NameTaken`）或文件锁实现。多输出：`OutputOption` 支持 Active/LastOutput/OutputName/Output；未验证多屏回退。
- 合成器覆盖：仅实跑 KWin 6.3.6；其他目标合成器（Hyprland、sway、river、Wayfire、labwc）依赖 `wlr-layer-shell-unstable-v1`，本轮未验证，阶段 1/3 需逐一冒烟。

### 3.3 D-Bus 与门户（zbus 5.19.2）

- 版本取缓存中 `zbus 5.19.2`（`MIT`，`rust-version 1.87`），`default-features = false, features = ["tokio"]`；配合 `tokio 1.55.1`。探针在私有 `dbus-run-session` 总线运行（EXIT=0）：
  - 服务端注册 `org.notihub.Daemon`（`/org/notihub/Control`，Control）与 `org.freedesktop.impl.portal.desktop.notihub`（`/org/freedesktop/portal/desktop`，Portal）；`allow_name_replacements(false)`、`replace_existing_names(false)` 下重复申请 `org.notihub.Daemon` 得到 `Err(NameTaken)`。
  - 客户端读 Control：`version=1 dnd=false ping="pong:hello"`；`receive_dnd_changed()` 先产出初始值 `false`，并发 `set_dnd(true)` + `announce(true)` 收到 PropertiesChanged `Dnd -> true` 与自定义信号 `StateChanged dnd=true`，之后回读 `dnd=true`。
  - Portal v2：`SupportedOptions` 键为 `button-purpose`、`category`（值示意 `im.reply-with-text`、`im.received`，与旧 `src/portalserver.cpp:113-121` 的 `advertisedOptions()` 一致）；并发 `add_notification("notihub-probe","n-1",{title,body})` + `receive_action_invoked()` 收到 `ActionInvoked body=(notihub-probe, n-1, default, params_len=0)`，随后 `remove_notification` 完成；服务端日志记录 `Properties.Set Dnd`、`AddNotification app=notihub-probe id=n-1 keys=["body","title"]`、`RemoveNotification`。
- 门户接口与实现路径（需以旧实现与规范为准，探针仅为最小示意）：接口 `org.freedesktop.impl.portal.Notification`，方法 `AddNotification(s app_id, s id, a{sv} notification)`、`RemoveNotification(s app_id, s id)`，信号 `ActionInvoked(s app_id, s id, s action_key, av parameter)`，属性 `version: u`（1 或 2）与 `SupportedOptions: a{sv}`；旧实现见 `src/portalbackend.h:121-141`、`src/portalserver.cpp`、`src/portalrelay.cpp`。按 `docs/prd/PRD-glassosd.md:461` 与旧代码：自己拥有 `org.freedesktop.Notifications` 且 Portal 开启时导出 `version=2`（`PortalServer::version()` 返回 2，`SupportedOptions` 只声明实际支持的 `category=im.received` 与 `button-purpose=im.reply-with-text`），否则走 `PortalRelay` 版本 1 中继到当前通知守护进程。阶段 1 需完整覆盖 notification 字典（title/body/icon/display-hint/buttons/default-action 等）、身份只取自 portal、替换/关闭/动作语义，并在真实 xdg-desktop-portal 前端 + 沙箱应用上联调；v1 中继本轮未运行（阶段 0 只验证 zbus 能力与基本 v2 往返）。
- 控制总线：探针的 `org.notihub.Daemon` / `org.notihub.Control` / 路径 `/org/notihub/Control` 为示意；阶段 1 按 PRD 7.4 与旧 `Controller` 接口逐项对齐命令、属性、信号（`notihubctl` 全部命令），并保证单实例名独占。
- `org.kde.osdService` 监听：旧实现（`src/osdmonitor.cpp:129-170`、`src/jobviewmonitor.cpp:228-259`）用 libdbus 私有连接 BecomeMonitor；zbus 直接提供 `org.freedesktop.DBus.Monitoring.BecomeMonitor`（`zbus 5.19.2 src/fdo/monitoring.rs` 的 `MonitoringProxy::become_monitor(&[MatchRule], flags)`），无旧式 eavesdrop API。探针 `monitor emit`（私有总线 EXIT=0）成功通过 `MatchRule { Type::Signal, interface: org.kde.osdService }` 监听并捕获自己发出的 `showText` 信号（body=`("probe-text",42)`）；`monitor perm`（真实用户会话只读，`timeout 8`，EXIT=0）对不存在的 interface 调用 `BecomeMonitor` 返回 `Ok`，说明当前会话策略允许同用户成为 monitor（未发信号、未注册服务）。阶段 1 需用独立连接（become_monitor 后连接只读），并处理 `NameLost` 等系统信号及不同 dbus-daemon 策略；若目标总线拒绝 BecomeMonitor，则需回退轮询/门户/旧路径并记录降级（本轮仅验证会话总线）。

### 3.4 全局快捷键（KGlobalAccel 与替代）

- 真实服务只读 introspection：`gdbus introspect --session --dest org.kde.kglobalaccel --object-path /kglobalaccel` EXIT=0；`GetNameOwner org.kde.kglobalaccel` 返回 `:1.24`（服务由 `kwin_wayland` 持有，本机 PID 5088）。接口 `org.kde.KGlobalAccel` 的方法包括：`allComponents() -> ao`、`allMainComponents() -> aas`、`allActionsForComponent(as) -> aas`、`action(i) -> as`、`actionList((ai)) -> as`、`shortcut(as) -> ai`、`shortcutKeys(as) -> a(ai)`、`defaultShortcut(as) -> ai`、`defaultShortcutKeys(as) -> a(ai)`、`getComponent(s) -> o`、`setShortcut(as, ai, u) -> ai`、`setShortcutKeys(as, a(ai), u) -> a(ai)`、`setForeignShortcut(as, ai)`、`setForeignShortcutKeys(as, a(ai))`、`setInactive(as)`、`doRegister(as)`、`unRegister(as)`、`activateGlobalShortcutContext(s, s)`、`getGlobalShortcutsByKey(i) -> a(ssssssaiai)`、`globalShortcutsByKey((ai), (i)) -> a(ssssssaiai)`、`isGlobalShortcutAvailable(i key, s component) -> b`、`globalShortcutAvailable((ai) key, s component) -> b`、`unregister(s componentUnique, s shortcutUnique) -> b`、`blockGlobalShortcuts(b)`；信号 `yourShortcutGotChanged(as actionId, ai newKeys)`、`yourShortcutsChanged(as actionId, a(ai) newKeys)`。
- 探针（私有总线，EXIT=0）：mock `kglobal-mock` + `kglobal-client`：`doRegister(["notihub","toggle-dnd"])`、`setShortcut(...,[269025042,0],0)` 返回 `[269025042,0]`，信号 body `(["notihub","toggle-dnd"],[269025042,0])`，`shortcut` 回读一致，`isGlobalShortcutAvailable=true`。无服务新会话 `kglobal-absent` EXIT=0：`doRegister` 和 `shortcut` 均返回 `org.freedesktop.DBus.Error.ServiceUnknown`（`The name org.kde.kglobalaccel was not provided by any .service files`），可在调用前用 `isServiceRegistered` 检查并按旧行为记录提示，不阻塞启动。
- **探针与真实接口差异（阶段 1 必须修正）**：① 真实 `isGlobalShortcutAvailable(in i key, in s component)`，探针 proxy 写成 `(component, key)`；② 真实信号为小写开头的 `yourShortcutGotChanged` 与多词复数 `yourShortcutsChanged`，mock 用 zbus 默认生成 `YourShortcutGotChanged`（且未实现 `yourShortcutsChanged`），阶段 1 需用 `#[zbus(name = "...")]`/显式接口校正并在真实 KGlobalAccel 上用可撤销测试验证（不得留持久用户快捷键）；③ flags 语义（本轮传 0）与 `doRegister` 前是否必须 `setInactive` 等行为未验证；④ 仅做 mock 往返，未在真实会话注册/触发（遵守约束）。旧实现默认键：`Meta+Shift+N` 切换勿扰、`Meta+N` 切换通知中心（`src/main.cpp:818-833`），组件名需由旧 `glassosd` 改为新 `notihub` 并按 PRD 迁移说明处理。
- 等价替代（非 KDE / 无 kglobalaccel 时）：① 优先探测并使用 `org.freedesktop.portal.GlobalShortcuts`（当前 KDE 会话只读 introspection EXIT=0，接口存在且 `version=1`，`kde.portal` 的 `Interfaces` 含 `org.freedesktop.impl.portal.GlobalShortcuts`；方法 `CreateSession(a{sv})->o`、`BindShortcuts(o, a(sa{sv}), s, a{sv})->o`、`ListShortcuts(o,a{sv})->o`，信号 Activated/Deactivated/ShortcutsChanged；需要用户确认弹窗，本轮**未调用**，仅确认当前环境接口存在）；② 合成器键绑定到 `notihubctl dnd toggle` / `notihubctl history`（旧版在 Hyprland/sway 的既有降级方式，见 `src/main.cpp:810-837`）；③ 应用内快捷键（面板打开时，不依赖全局抓键）。不静默砍功能：保留全局键能力并在日志/迁移指南说明降级方式。

### 3.5 托盘 / StatusNotifierItem（ksni 0.3.9）

- 依赖：`ksni = { version = "0.3.9", default-features = false, features = ["tokio"] }`（`Cargo.lock` 解析为 0.3.9；`Unlicense`，MSRV 1.80；registry 缓存同时有 0.4.0，要求 Rust 1.89，未采用）。`Tray` 实现须提供 `id()`，其余可选（category/status/title/icon_name/tooltip/menu）；`TrayMethods::assume_sni_available(bool)` 可链式覆盖可用性。
- 私有总线验证（EXIT 见下）：`dbus-run-session -- target/debug/selection-probe tray nowatcher` → `[tray] default no-watcher spawn=Err(Watcher(ServiceUnknown("The name org.kde.StatusNotifierWatcher was not provided by any .service files")))`、`nowatcher exit without panic`，EXIT=0；`timeout 2 ... tray assume` → `assume_sni_available+no-watcher spawn=Ok(handle)`，输出 `READY pid=...`，超时 124（预期常驻）；`timeout 2 ... tray watcher` → 内置 watcher mock（`isStatusNotifierHostRegistered=true`）记录 `RegisterStatusNotifierItem service=org.kde.StatusNotifierItem-558389-1`，spawn Ok，READY，超时 124（预期常驻）。注意：watcher mock 初始 `host=false` 时 ksni 返回 `Err(WontShow)`，这是 watcher 无 host 的预期行为；将 mock host 设为 true 后注册成功。
- 设计建议：启动时 watcher 不存在不得崩溃/退出；无 watcher 时静默禁用托盘或按配置 `assume_sni_available`（避免在无 host 环境注册无效图标）；收到 `WontShow` 同样按禁用处理；watcher 后出现时可重试。阶段 1 需在真实 Plasma 系统托盘做一次人工显示/点击/菜单验收（本轮未触碰用户会话）；许可上 `Unlicense` 为公有领域式声明（OSI 认可），与 GPL-2.0-or-later 应用组合通常无 copyleft 冲突，但建议写入第三方许可清单并由维护者确认。

### 3.6 MPRIS

- 采用 zbus 直接实现/查询 `org.mpris.MediaPlayer2` 与 `org.mpris.MediaPlayer2.Player`（无需 KF6 或 C++ 绑定）。私有总线 `mpris-mock` EXIT=0：`Identity="notiHub MPRIS probe"`、`PlaybackStatus="Playing"`、metadata 键 `xesam:artist`/`xesam:title`（`HashMap<String, OwnedValue>` 属性）。
- 真实会话只读 `timeout 20 target/debug/selection-probe mpris-real` EXIT=0：`players=["org.mpris.MediaPlayer2.Nons","org.mpris.MediaPlayer2.edge.instance751694","org.mpris.MediaPlayer2.waydroid"]`；Nons：Identity `Nons`、PlaybackStatus `Paused`、MetadataKeys=6、Title `Angel`；edge.instance751694：`Microsoft Edge`、`Stopped`、MetadataKeys=1、Title 无；waydroid：`NetEase Cloud Music (Waydroid)`、`Stopped`、MetadataKeys=0、Title 无。仅调用属性读取，未调用 Play/Pause/Next 等方法，不影响播放器。
- `mpris 2.1.0`（Apache-2.0，MSRV 1.54）在本地 registry 缓存中存在，但未编译/未使用；直接用 zbus 验证已足够，若阶段 1 需要完整 MPRIS 结构体/事件抽象可再评估引入该 crate（需补编译验证）。风险：不同播放器实例总线名（含 `.instanceN`）、metadata 类型为 variant（OwnedValue）及缺失属性、播放器退出/重启时信号处理、名称所有者跟踪；阶段 1 需覆盖这些边界，并明确只读，不执行控制动作。

### 3.7 KConfig INI / JSON 读写

- 实现：`notihub-core` 自研 KConfig 风格 INI（`crates/notihub-core/src/config.rs`，无 `rust-ini`/`configparser` 等外部 INI crate；依赖仅 serde/serde_json/regex/glob/chrono/dirs/shlex/image/thiserror/log/libc/unicode-segmentation）。用户文件 `~/.config/notihubrc` 覆盖只读系统文件 `/etc/xdg/notihubrc`；写回为「读取-改单键-行保留-原子替换」，保留其他组/键/注释；支持 KConfig 转义 `\s`、`\t`、`\n`、`\r`、`\\`、`\xHH`、`\,`、`\;`、`\"`、`\'` 及 `\uHHHH`（合法的代理对），未知转义原样保留；布尔接受 true/1/yes/on 与 false/0/no/off，整数按 `i64` 解析。
- 真实配置副本：`selection-probe config` EXIT=0，将 `~/.config/glassosdrc` 与 `/etc/xdg/glassosdrc` 复制到临时目录后 `Config::with_paths` 读取，值见第 2 节表；`Groups=["Appearance","Notifications"]`，`Notifications` 用户键 21 个（含 `Language`、`Enabled`、`DoNotDisturb` 等）。只读副本未触碰真实配置。
- 注释/未知键/往返：临时 `comments.rc` 含 `# top comment`、`[Notifications]`、`# key comment`、`Limit=4`、`UnknownKey=keep`；`ConfigEditor::set` 写 `Limit=9` 与 `NewKey=hello world` 后文件保留两行注释、`UnknownKey=keep`，重载得到 `Limit=9`、`NewKey=Some("hello world")`、`UnknownKey=Some("keep")`。字体 `fonts.json` 副本读取 `panel.titleMain="等距更纱黑体 SC"`、titleSize=20/bodySize=16、权重 900/400、fallback `["Ubuntu Mono derivative Powerline"]`、shared=true，popup titleSize=18/bodySize=14；`FontConfig::set_font_size("panel","title",22)` 返回 true，写回后重载 titleSize=22，`unknownTop`/`unknownPanel` 保留且 `version=1`。主题：复制 `~/.local/share/glassosd/themes/`，11/11 成功（custom 42、frosted 30、glass-dark 35、glass-light 109、liquid-glass 28、luxury-dark 107、material-dark 41、matte-night 107、nord 33、rose 21、soft-neumorphic 109 键）；`Theme::from_config` 按旧配置 `ThemeFile=luxury-dark` 加载 `loaded=true keys=107 errors=0`；人为损坏 JSON 得到 `loaded=false errors=1`（回退内置，不静默丢错误）。
- KConfig 兼容实测：`config` 探针内调用 `kwriteconfig6 --file kcprobe.rc --group Probe --key ...` 写 9 键（Backslash=`a\b`、Leading=`"  sp  "`、Multiline=`"line1\nline2"`、Dollar=`$HOME`、Comma=`a,b`、ListEscaped=`a,b\,c`、Hash=`#notcomment`、Equals=`x=y`、BoolTrue=true）全部退出 0；notiHub 读回：`Backslash="a\\b"`（真实 `a\b`）、`Leading="  sp  "`、`Multiline="line1\nline2"`（真实换行）、`Dollar="$HOME"`、`Comma="a,b"`、`ListEscaped="a,b\\,c"`、`Hash="#notcomment"`、`Equals="x=y"`、`get_bool(BoolTrue)=true`；`get_list(ListEscaped)=["a","b\\","c"]`、`get_list(Comma)=["a","b"]`。反向：notiHub `write_key` 写 8 键后 `kreadconfig6` 全部退出 0 且读回等值（含 `Escape=a[$e]b`、`Dollar=$HOME`、`Comma`、`Hash`、`Equals`）；notiHub 写出的 raw 对反斜杠/前导空格/换行做了转义（Backslash、Leading、Multiline 分别为转义后的 `a\\b`、`\s sp \s`、`line1\nline2` 形式；具体见探针日志）。
- 边界（阶段 1 需明确决策/补测试）：① 键 flags `[$e]`（展开）/`[$i]`（翻译）：`get(Probe,"Expand")` 为 None，`get(Probe,"Expand[$e]")` 为 Some("`$HOME`")；`get(Probe,"Trans")` 为 None，`get(Probe,"Trans[$i]")` 为 Some("hello")；notiHub 不展开 `$HOME`，而 `kreadconfig6` 对 `Expand[$e]` 输出 `/home/ziogn`；② `get_list` 仅按逗号拆分，不处理 `\,` 转义（见上），与 KConfig 列表语义不一致；③ 顶层/节内注释与未知键保留已验证，但 `#` 只在值内处理为普通字符（`Hash=#notcomment` 正常）；④ 键大小写、空节、重复键、分号注释、行尾续行、本地化 `[$i]`、`kwriteconfig6` 元数据与组 options 等未覆盖；⑤ 未做真实 `~/.config/glassosdrc` 全量键 golden 对照（`docs/notihub/golden-samples.md` 已另行收集样本，阶段 1 需跑全量并记录差异）。KConfig 兼容在已验证的常用转义/类型/双向读写范围内成立；若旧配置/系统预设依赖 `[$e]` 展开，需在 notihub-core 显式实现或迁移说明中列为已知差异，不可静默忽略。

### 3.8 外部工具调用

- `CommandPlan`（`crates/notihub-core/src/rules.rs`）用 `std::process::Command` 直接设置 program/args/env，不经隐式 shell。探针 `exec` EXIT=0：规则 `/bin/sh -c 'echo "$1" > "$2"; echo "$3" >> "$2"' _ %s <out> %b` 生成 `args=["-c","echo \"$1\" > \"$2\"; echo \"$3\" >> \"$2\"", "_", summary, out, body]`；summary 含 `x; touch /tmp/... $(touch ...) ... | touch ...` 等元字符时，`arg_exact_summary=true`、`shell_side_effect_files=[]`（未产生副作用文件），通知内容作为单独 argv 传给显式 sh；env 键为 `NOTIHUB_APP, SUMMARY, BODY, CATEGORY, URGENCY, ID, DESKTOP_ENTRY`。直接用 `CommandPlan { program: "/usr/bin/printf", args: ["[%s]", "a; touch ... | $(id) ..."], env: [] }` 的 `to_command().output()` 得到 stdout 原样含元字符、EXIT=0、无 marker。
- **注入风险（高优先级）**：`expand_placeholders`（`rules.rs:604-629`）在 shlex 拆分后对每个 argv 做全局 `%s/%a/%b/%c/%u/%i` 替换；如果规则自身把占位符写进 `sh -c '...'` 的脚本文本（例如 `/bin/sh -c 'echo "%s"'`），通知内容会内联进脚本并被 shell 二次解释。探针用 summary `x $(touch /tmp/notihub-exec-pwned-<pid>-inline)` 验证 `inline_placeholder_inside_sh_script_injection_file_exists=true`（marker 被创建后已删除）。结论：「默认不经过 shell」只对直接 argv 规则成立；显式 `sh -c` 规则仍是用户选择，但通知字段是不可信输入，阶段 1 必须在对齐旧规则语义的前提下处理该注入面：禁止/警告脚本内占位符，或改为环境变量 `$SUMMARY/$BODY` 传值、或按位置参数安全引用；补充空格、引号、换行、`$()`、反引号、分号、通配符的回归用例。
- 运行时：`ldd`/readelf 无 Qt6/KF6；外部工具（wpctl/pactl、brightnessctl、nmcli、rfkill、power-profiles-daemon、systemctl --user、canberra-gtk-play/paplay/pw-play）缺失时沿用旧降级行为，未在本轮逐项触发。

## 4. 版本与许可

### 4.1 选定/验证版本

| 组件 | 版本 | 许可 | MSRV（manifest） | 用途/备注 |
| --- | --- | --- | --- | --- |
| iced | 0.14.0 | MIT | 1.88 | GUI 框架，`default-features=false`；edition 2024 |
| iced_layershell | 0.19.1 | MIT | 未声明（edition 2024） | layer-shell 集成；按 1.88 验证，需锁定 |
| layershellev | 0.19.1 | MIT | 未声明 | iced_layershell 底层 layer-shell |
| iced_tiny_skia | 0.14.1 | MIT | 未声明 | 软件渲染器（未启用 iced_wgpu） |
| iced_exdevtools（vendored） | 0.19.1（本地 patch） | MIT | edition 2024 | 修复 `src/keymap.rs` wildcard arm；维护成本项 |
| zbus / zbus_macros | 5.19.2 | MIT | 1.87 | D-Bus/门户/控制/MPRIS/KGlobalAccel；tokio feature |
| zvariant | 5.15.2 | MIT | 1.87 | zbus 依赖 |
| tokio | 1.55.1 | MIT | 1.85 | 异步运行时（rt-multi-thread/macros/time/sync） |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | 1.71 | 探针/zbus 流 |
| ksni | 0.3.9 | Unlicense | 1.80 | 托盘 SNI；tokio feature；0.4.0 需 1.89，不用 |
| mpris（未采用，仅缓存） | 2.1.0 | Apache-2.0 | 1.54 | 缓存可用，未编译；改用 zbus 直连 |
| notihub-core | 1.0.0 | GPL-2.0-or-later | workspace 1.80 | 配置/规则/主题/字体；应用本身 GPL-2.0-or-later |
| serde / serde_json | 1.0.230 / 1.0.158 | MIT OR Apache-2.0 | 1.71 | JSON/序列化 |
| stack-probe 关键传递依赖 | tiny-skia 0.11.4（BSD-3-Clause）、cosmic-text 0.15.0（MIT OR Apache-2.0，MSRV 1.80）、fontdb 0.23.0（MIT）、smithay-client-toolkit 0.19.2/0.20.0（MIT）、wayland-client 0.31.15（MIT）、xkbcommon 0.8.0（MIT）、image 0.25（MIT OR Apache-2.0） | 见左 | 见左 | 锁文件与 registry manifest 读取 |

### 4.2 依赖许可扫描与注意项

- 以 `Cargo.lock` + 本地 registry `Cargo.toml` 扫描：`selection-probe` 锁文件共 141 个包（其中 139 个 registry 包），`stack-probe` 共 450 个（其中 448 个 registry 包；含 Windows/macOS/WASM 等未在 Linux 启用的平台 crate）；未发现 GPL-only/AGPL/SSPL 依赖。已读取的 manifest 中许可以 MIT / Apache-2.0 / MIT OR Apache-2.0 / BSD / Zlib / Unicode / CC0 为主。
- 需要记录在案的许可：① `ksni 0.3.9` 为 **Unlicense**（公有领域式，OSI 认可，无 copyleft；仍纳入第三方许可清单）；② `option-ext 0.2.0`（经 `dirs` 依赖链进入 notihub-core）为 **MPL-2.0**（文件级弱 copyleft），与 GPL-2.0-or-later 的分发组合/是否修改该 crate 需维护者/法务确认；③ `self_cell 1.3.0` 为 `Apache-2.0 OR GPL-2.0-only`，可在 Apache-2.0 下使用；④ `hexf-parse 0.2.1`、`imgref 1.12.3` 为 CC0-1.0/CC0 OR Apache-2.0；⑤ `mpris` 未采用。本机扫描中 selection-probe 有 18 个、stack-probe 有 112 个包未找到对应缓存 manifest（主要是 Windows/macOS/WASM/Redox 平台包，Linux 构建不链接），阶段 1 的 SBOM/许可清单需补全。
- 代码许可：仓库 GPL-2.0-or-later，图标 CC0-1.0（PRD 7.4）；探针 crate 声明 GPL-2.0-or-later。

### 4.3 Rust 工具链与发行版要求（摘要）

- 有效 MSRV **1.88**：`iced 0.14.0` 要求 1.88；`zbus 5.19.2` / `zvariant 5.15.2` 要求 1.87；`tokio 1.55.1` 要求 1.85；`ksni 0.3.9` 要求 1.80。本机 `rustc 1.100.0` 实编通过；**未**在 1.88 工具链实编（本机 rustup 只有 stable 1.100），CI 需以 1.88.0 实编门禁。
- Debian 12（bookworm）：官方仓库 `rustc` 为 **1.63.0+dfsg1-2**（[packages.debian.org](https://packages.debian.org/search?keywords=rustc&lang=zh-cn)），不满足；按 [`ci.md`](ci.md) 通过 rustup 安装 1.88.0 构建。Debian 13（trixie）官方候选 1.85.1（`apt-cache policy rustc`）仍低于 1.88，backports 有 1.99.1，但不作为发行版自带基线。
- Fedora 42：updates/testing 镜像可见 `rust-1.88.0-1.fc42`（[镜像列表](https://mirror.atl.adaptivedatanetworks.com/fedora/linux/updates/testing/42/Everything/x86_64/Packages/r/?C=S;O=A)）；`ci.md` 记录 Fedora 42+ 官方 cargo/rust 满足 ≥1.88、spec 声明 `BuildRequires: rust >= 1.88`。阶段 3 仍需在 Fedora 42 干净容器实测（本轮未跑 Fedora 容器）。
- glibc 基线：在 Debian 13 上用当前工具链构建的 stack-probe 二进制最大 `GLIBC_2.39` 符号（`objdump -T | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail`；宿主 glibc 2.41），Debian 12（glibc 2.36）不能直接运行。按 PRD 打包约束必须在 Debian 12 容器内用 rustup 1.88+ 重新构建产物；Ubuntu 24.04（glibc 2.39）可运行该构建但正式包仍应在最低环境构建。
- 运行库声明（阶段 3 包依赖需在镜像验证）：`libc6`（含 libm.so.6）、`libgcc-s1`、`libwayland-client0`、`libxkbcommon0`、fontconfig 配置/系统字体（读取 `/etc/fonts/fonts.conf`，不链接 libfontconfig）；不需要 Qt6/KF6 运行库；阶段 1 建立 Debian 12/Ubuntu 24.04/Fedora 42 依赖清单与自动检查。

## 5. 性能与风险

### 5.1 已测数据（最小原型）

| 探针 | 构建/运行 | wall time | Peak RSS | CPU time（采样） | 备注 |
| --- | --- | --- | --- | --- | --- |
| `stack-probe`（单 layer surface，3 s 自动退出） | release 构建 EXIT=0；真实 KWin 运行 EXIT=0 | 3.019 s | 10.9 MiB | 0.06 s | 3.0 s 中约 2 个 Tick 后退出；最小 iced UI，无通知列表/主题/图片 |
| `selection-gui-probe`（主窗 + 第二 overlay 窗口，约 3.5 s 退出） | release 构建 EXIT=0；真实 KWin 运行 EXIT=0 | 3.522 s | 11.0 MiB | 0.05 s | 两个 layer surface；事件订阅收到 ModifiersChanged |
| 既有 stack-probe 首帧 | 前序实测 | — | — | — | `get_layer_surface` → 首个 `wl_surface.attach` 约 52 ms |

- 采样方法：Python 以 50 ms 间隔读取 `/proc/<pid>/status` 的 `VmRSS` 与 `/proc/<pid>/stat` 的 utime+stime，取全程最大值；进程 exit code 均为 0。数字是探针级观测，不是 PRD KPI 结果；完整应用需按 `tools/bench/measure.py` 在冻结参考机上测冷启动/空闲 RSS/延迟/负载。
- 与基线目标对照：基线（`docs/notihub/performance-baseline.md`）冷启动 514.116 ms（目标 ≤257.058 ms）、空闲 RSS 164.77 MiB（目标 ≤82.385 MiB）、通知延迟 P95 20.04 ms（目标 ≤50 ms）。iced 最小探针 RSS 约 11 MiB 有较大余量，但完整应用（通知中心、主题、CJK 字体、图标、历史列表）会上升，未验证是否仍 ≤82.385 MiB；冷启动尚未测到 `GetServerInformation` 口径。
- 延迟风险（最高）：单次新建 layer surface 约 52 ms，已超过 KPI-3 的 50 ms 总预算；必须常驻/预热 surface 并复用，且阶段 1 要用与基线相同的 `wayland_trace` 口径测量「常驻 surface 显示首帧」的 P95，同时保留「新建 surface」诊断值。当前无法承诺 KPI-3，风险=高。
- CPU 风险（中-高）：tiny-skia 是 CPU 光栅化；popup 入场/堆叠/通知中心滚动、阴影/模糊（若主题使用）、高分辨率或 200% 缩放会线性放大光栅化与文字绘制成本。本探针 0.05–0.06 s CPU/3 s 只说明空闲/极简界面开销低，不代表动画负载；需在 2560x1440@1 与 200% 缩放逐项压测。缓解：surface 精确贴合尺寸、脏区/按需重绘、禁用常驻动画、限制同时显示数；备选 wgpu 后端会增加 GPU/Mesa/EGL/Vulkan 依赖与兼容风险，仅在实测超预算后评估。
- 文字渲染风险（中）：cosmic-text/fontdb 与 Qt 的字体回退、字重、字距、换行、CJK/Emoji、缩放下 hinting 可能有像素差异；`crisp` feature 已启用但未做 golden 视觉对照。阶段 1 用已冻结界面截图/交互清单逐表面比对。
- 维护风险（中）：`iced_layershell`/`layershellev` 与 iced 0.14 强绑定；iced_exdevtools 本地 patch 需随上游修复移除；iced 0.14 edition 2024 与快速 API 迭代要求锁定精确版本与 Cargo.lock，CI 用 1.88+ 而非升级到未验证新版本。
- 交付/许可风险（中）：MPL-2.0（option-ext）与 Unlicense（ksni）需许可清单评审；Debian 12 glibc 2.36 要求最低环境构建；`libwayland-client`/`libxkbcommon` 通过 dlopen 加载，打包依赖必须显式声明并在各发行版验证。

## 6. 等价替代

- **全局快捷键（KGlobalAccel 不可用）→** xdg-desktop-portal GlobalShortcuts（当前 KDE 会话已验证接口存在，未实际绑定）；或合成器键绑定调用 `notihubctl dnd toggle` / `notihubctl history`；面板内快捷键作为无全局键时的兜底。旧版已在非 KDE 环境采用「合成器绑定 CLI」并打印提示（`src/main.cpp:810-837`），迁移指南需把命令名改为 `notihubctl`。
- **门户 v2 直连不可用（自己不拥有 `org.freedesktop.Notifications` 或 Portal 关闭）→** 沿用旧版 `PortalRelay` 版本 1 中继路径：实现 `org.freedesktop.impl.portal.Notification` v1 转发至当前 `org.freedesktop.Notifications`，保留 `version` 属性按运行条件在 1/2 间切换；阶段 1 补 v1 联调与真实门户前端测试。
- **SNI watcher 缺失 →** `ksni` 返回 `Err(Watcher(ServiceUnknown))` 时禁用托盘且不崩溃；需要强制图标时用 `assume_sni_available(true)`（已验证可注册）；无托盘环境仍可通过通知中心/CLI 使用全部功能。`WontShow`（watcher 无 host）同样视为禁用而非错误退出。
- **MPRIS crate 不可用/不采用 →** 直接用 zbus 实现 `org.mpris.MediaPlayer2(.Player)` 属性/信号查询（本轮已验证 mock 与真实只读）；仅需属性时可省掉 `mpris` 依赖。
- **KConfig 库不可用 →** 保持 `notihub-core` 自研 INI 解析（已验证常用转义/注释/未知键/原子写/双向兼容）；如需 KConfig `[$e]`/`[$i]` 行为，在解析层显式实现，而不是引入 KF6/KConfig 运行库。列表转义逗号问题需按旧配置实际使用情况决定修复或记录差异。
- **zbus 旧式 eavesdrop 不可用 →** 用 zbus `MonitoringProxy::become_monitor` 独立连接监听 `org.kde.osdService` 等指定 interface/rule（私有总线捕获与真实会话权限均已验证）；若某会话策略禁用 monitor，则回退轮询/不可用时记录降级。
- **iced 软件渲染性能不达标 →** 备选升级路径为启用 iced 的 wgpu 后端或更换 GUI 框架，但均未验证；在 KPI 未测前不预先切换。**不可行项**：无；所有项目至少存在上述等价替代，不静默砍功能。

## 7. 未验证项（及原因）

| 未验证项 | 原因 | 后续动作 |
| --- | --- | --- |
| layer-shell 真实键盘焦点、文本输入/IME、鼠标点击、输入区域/点击穿透、弹窗与 OSD 不抢焦点 | 本机无 wtype/ydotool 等输入注入工具；只观察到事件订阅的 `ModifiersChanged` | 阶段 1 在 KWin 上人工/自动化输入验收，覆盖 PRD 7.4 交互清单与 Escape/Enter/文字输入 |
| 真实 Plasma 系统托盘显示、点击、菜单与未读标记 | 未触碰真实会话，避免注册持久托盘图标；仅在私有总线 mock watcher 验证 | 阶段 1 在用户会话人工验收（可撤销） |
| 真实 KGlobalAccel 注册、撤销、快捷键触发 | 约束禁止在真实会话注册持久快捷键；只做只读 introspection + mock | 阶段 1 用临时/测试 action 名注册后立即 unRegister，或维护者手动验收 |
| Portal GlobalShortcuts 的 CreateSession/BindShortcuts/Activated 与用户授权对话框 | 会创建会话/弹授权，需要用户交互；本轮仅只读确认接口存在 | 阶段 1 实现后人工测试并记录拒绝/关闭路径 |
| 真实 xdg-desktop-portal 前端 + 沙箱应用的 portal v1/v2 完整契约 | 探针为最小示意，未与真实前端联调 | 阶段 1 在测试会话/临时 HOME 联调，覆盖所有 notification 字段与错误路径 |
| Notify → iced 弹窗首帧 P95、常驻 surface 复用延迟 | 尚未构建完整弹出流程；52 ms 为既有单次新建 surface 数据 | 阶段 1 用 `tools/bench/measure.py --target target/release/notihub --mode all` 实测并对比基线 |
| 完整应用冷启动（至 GetServerInformation）、空闲 RSS、动画/缩放 CPU | 仅最小探针；无完整 UI/主题/字体/通知中心 | 阶段 1 完成应用后按 PRD 7.4 冻结口径测量；覆盖 100%/125%/150%/200% 缩放 |
| 其他目标合成器（Hyprland/sway/river/Wayfire/labwc）的 layer-shell 行为 | 仅在本机 KWin 6.3.6 实跑 | 阶段 1/3 在 CI 无头 sway（`WLR_BACKENDS=headless`）与真实/虚拟会话逐一冒烟 |
| `mpris 2.1.0` crate 编译、MPRIS 信号/完整 metadata 边界 | 采用 zbus 直连，未引入/编译 mpris crate | 若阶段 1 采用该 crate 再编译验证，否则保持 zbus 直连并补播放器边界测试 |
| KConfig 全量旧配置键、`[$e]`/`[$i]`、`$HOME` 展开、转义逗号列表、注释/重复键极端组合 | 探针只覆盖真实配置副本与构造的边界样本 | 阶段 1 按 `docs/notihub/golden-samples.md` 建 golden 回归并显式记录差异 |
| Debian 12 / Ubuntu 24.04 / Fedora 42 容器构建、运行、打包依赖与 1.88 工具链实编 | 本机为 Debian 13 + rustc 1.100；仅读取发行版元数据/网页 | 阶段 0 最小 CI（Debian 12 容器）先跑通；阶段 3 补全矩阵与 1.88 实编 |
| GUI 备选框架对比（GTK4/egui/Slint/raw layer-shell） | 仅桌面预研，未编译/未运行/未做许可证核验 | 当前不切换；如 iced 性能或维护性不达标，再按同等探针标准重新验证 |
| iced/tiny-skia 与 Qt 主题、字体、阴影/模糊视觉等价性 | 未做截图 golden 对比 | 阶段 1/2 按冻结界面基线逐表面截图对照 |
| KGlobalAccel 真实 flags/默认键迁移与 `yourShortcutsChanged` 信号 | 未在真实服务注册动作；mock 未覆盖复数信号 | 阶段 1 按真实 XML 修正签名/信号名后，用临时动作测试并记录迁移 |

## 8. 证据命令与 EXIT 码

以下命令在仓库根目录 `/home/ziogn/vsprojects/glassosd` 执行（`BIN=/home/ziogn/vsprojects/glassosd/target/debug/selection-probe`）；未特别注明的命令均为本轮实际执行。

### 8.1 GUI 原型

```sh
# selection-gui-probe release 构建（独立 [workspace]，Cargo.lock 复制自 stack-probe；首次因缺 [workspace] EXIT=101，补后通过）
cd prototype/selection-gui-probe
CARGO_TARGET_DIR=/home/ziogn/vsprojects/glassosd/prototype/stack-probe/target \
  cargo build --release
# EXIT=0（47.94 s）

cd /home/ziogn/vsprojects/glassosd
timeout 20 prototype/stack-probe/target/release/selection-gui-probe > /tmp/notihub-gui-probe.out 2>&1
# EXIT=0；关键输出：first tick / opened second window id=Id(2) /
# KEYBOARD EVENT ModifiersChanged(Modifiers(0x0)) / exiting after 1.929s / exited after 3.505s

# stack-probe 真实会话运行（3 s 自动退出）
prototype/stack-probe/target/release/stack-probe
# EXIT=0；peak RSS 10.9 MiB / CPU 0.06 s / wall 3.019 s（Python /proc 采样）
```

- RSS/CPU 采样命令（Python 3 内联脚本，每 50 ms 读 `/proc/<pid>/status` 的 `VmRSS` 与 `/proc/<pid>/stat` utime+stime，取最大值；两个探针均 exit=0）：

```sh
python3 - <<'PY'
import subprocess, time
for path in ['prototype/stack-probe/target/release/stack-probe',
             'prototype/stack-probe/target/release/selection-gui-probe']:
    p=subprocess.Popen([path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    rss=cpu=0.0
    while p.poll() is None:
        try:
            for l in open(f'/proc/{p.pid}/status'):
                if l.startswith('VmRSS:'): rss=max(rss,int(l.split()[1])/1024)
            t=open(f'/proc/{p.pid}/stat').read().split()
            cpu=max(cpu,(int(t[13])+int(t[14]))/100)
        except OSError: pass
        time.sleep(0.05)
    print(path, 'exit=', p.returncode, 'peak_rss_MiB=', round(rss,1), 'cpu_s=', round(cpu,2))
PY
# EXIT=0；输出 stack-probe exit=0 peak_rss_MiB=10.9 cpu_s=0.06；
# selection-gui-probe exit=0 peak_rss_MiB=11.0 cpu_s=0.05
```

### 8.2 selection-probe 构建与本地探针

```sh
cd prototype/selection-probe
CARGO_TARGET_DIR=/home/ziogn/vsprojects/glassosd/target cargo build
# 历史：首次 EXIT=101（zbus 宏生成 signal 类型无 .body()；改为 .args() 后通过）；
# 本轮增量 EXIT=0（1 个 unused_mut 警告）

cd /home/ziogn/vsprojects/glassosd
target/debug/selection-probe config > /tmp/ev-config.out 2>&1
# EXIT=0；关键输出见 3.7：真实配置读取、注释/未知键保留、font set_font_size=true、
# 11/11 旧主题 parsed、kwriteconfig6 9 键 EXIT=0、kreadconfig6 8 键 EXIT=0、
# flags get(Expand)=None get(Expand[$e])=Some("$HOME") get(Trans[$i])=Some("hello")

target/debug/selection-probe exec > /tmp/ev-exec.out 2>&1
# EXIT=0；arg_exact_summary=true；shell_side_effect_files=[]
# direct printf stdout 原样含元字符 exit=Some(0) pwned6_exists=false；
# inline_placeholder_inside_sh_script_injection_file_exists=true
```

### 8.3 私有 D-Bus：服务/调用/信号/门户

```sh
BIN=/home/ziogn/vsprojects/glassosd/target/debug/selection-probe
dbus-run-session -- bash -c '
  "$0" dbus-server > /tmp/notihub-dbus-server.log 2>&1 & sp=$!
  for i in $(seq 1 100); do grep -q "^READY" /tmp/notihub-dbus-server.log && break; sleep 0.1; done
  "$0" dbus-client; rc=$?
  kill $sp 2>/dev/null; wait $sp 2>/dev/null; exit $rc
' "$BIN"
# EXIT=0；输出：
# [client] bus names=["org.freedesktop.impl.portal.desktop.notihub", "org.notihub.Daemon"]
# [client] duplicate-name=Err(NameTaken)
# [client] Control version=1 dnd=false
# [client] Control ping="pong:hello"
# [client] dnd stream initial=false
# [client] PropertiesChanged Dnd -> true
# [client] StateChanged signal dnd=true
# [client] Control after set dnd=true
# [client] Portal version=2 SupportedOptions.keys=["button-purpose", "category"]
# [client] ActionInvoked signal body=(notihub-probe,n-1,default,params_len=0)
# [client] portal add+signal+remove done
```

### 8.4 全局快捷键：mock、无服务、真实只读 introspection、Portal 替代

```sh
BIN=/home/ziogn/vsprojects/glassosd/target/debug/selection-probe
dbus-run-session -- bash -c '
  "$0" kglobal-mock > /tmp/notihub-kglobal-mock.log 2>&1 & kp=$!
  for i in $(seq 1 100); do grep -q "^READY" /tmp/notihub-kglobal-mock.log && break; sleep 0.1; done
  "$0" kglobal-client; rc=$?
  kill $kp 2>/dev/null; wait $kp 2>/dev/null; exit $rc
' "$BIN"
# EXIT=0；setShortcut returned=[269025042, 0]；YourShortcutGotChanged body=(["notihub", "toggle-dnd"], [269025042, 0])；
# shortcut readback=[269025042, 0]；isGlobalShortcutAvailable=true

dbus-run-session -- "$BIN" kglobal-absent
# EXIT=0；doRegister=Err(MethodError(... ServiceUnknown("The name org.kde.kglobalaccel was not provided by any .service files") ...))
# shortcut=Err(... ServiceUnknown ...)

# 真实用户会话只读（未注册/未修改任何快捷键）
gdbus introspect --session --dest org.kde.kglobalaccel --object-path /kglobalaccel
# EXIT=0；接口 org.kde.KGlobalAccel；方法/信号完整列表见 3.4；无属性
gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
  --method org.freedesktop.DBus.GetNameOwner org.kde.kglobalaccel
# 输出 (':1.24',)

# 只读确认 portal GlobalShortcuts 可用性（不创建会话/不绑定）
gdbus introspect --session --dest org.freedesktop.portal.Desktop \
  --object-path /org/freedesktop/portal/desktop | grep -n 'GlobalShortcuts'
# EXIT=0；包含 interface org.freedesktop.portal.GlobalShortcuts（version=1）
grep -n 'GlobalShortcuts' /usr/share/xdg-desktop-portal/portals/kde.portal
# 输出含 org.freedesktop.impl.portal.GlobalShortcuts
```

### 8.5 托盘 / SNI（私有总线；124 为 timeout 预期）

```sh
BIN=/home/ziogn/vsprojects/glassosd/target/debug/selection-probe
dbus-run-session -- "$BIN" tray nowatcher
# EXIT=0；[tray] default no-watcher spawn=Err(Watcher(ServiceUnknown(...)))；nowatcher exit without panic

dbus-run-session -- timeout 2 "$BIN" tray assume
# EXIT=124（进程按预期保持运行被 timeout 结束）；assume_sni_available+no-watcher spawn=Ok(handle)；READY pid=558326

dbus-run-session -- timeout 2 "$BIN" tray watcher
# EXIT=124（预期常驻）；[watcher-mock] RegisterStatusNotifierItem service=org.kde.StatusNotifierItem-558389-1；
# [tray] watcher-present spawn=Ok(handle)；READY pid=558389
```

### 8.6 MPRIS（mock 与真实会话只读）

```sh
BIN=/home/ziogn/vsprojects/glassosd/target/debug/selection-probe
dbus-run-session -- "$BIN" mpris-mock
# EXIT=0；Identity="notiHub MPRIS probe"；PlaybackStatus="Playing"；Metadata keys=["xesam:artist", "xesam:title"]

timeout 20 "$BIN" mpris-real
# EXIT=0；players=["org.mpris.MediaPlayer2.Nons", "org.mpris.MediaPlayer2.edge.instance751694", "org.mpris.MediaPlayer2.waydroid"]
# Nons -> Paused, MetadataKeys=6, Title=OwnedValue(Str("Angel"))
# edge.instance751694 -> Microsoft Edge, Stopped, MetadataKeys=1
# waydroid -> NetEase Cloud Music (Waydroid), Stopped, MetadataKeys=0
```

### 8.7 zbus BecomeMonitor（私有捕获 + 真实会话权限）

```sh
BIN=/home/ziogn/vsprojects/glassosd/target/debug/selection-probe
dbus-run-session -- "$BIN" monitor emit
# EXIT=0；BecomeMonitor(org.kde.osdService)=Ok；
# captured type=Signal interface=Some("org.kde.osdService") member=Some("showText")
# path=Some("/org/kde/osdService") body=Ok(("probe-text", 42))；stream done

timeout 8 "$BIN" monitor perm
# EXIT=0；BecomeMonitor(org.notihub.monitor.probe.absent)=Ok
```

### 8.8 版本、许可、运行时依赖与工具链

```sh
# 版本/许可（本地 Cargo.lock + registry src 包 Cargo.toml；cargo metadata --offline EXIT=101 未使用）
python3 - <<'PY'
import tomllib, glob, os
home=os.path.expanduser('~'); srcs=glob.glob(home+'/.cargo/registry/src/*')
for lp in ['prototype/selection-probe/Cargo.lock','prototype/stack-probe/Cargo.lock']:
    lock=tomllib.load(open(lp,'rb'))
    for p in lock.get('package',[]):
        if not p.get('source'): continue
        for s in srcs:
            c=os.path.join(s, f"{p['name']}-{p['version']}", 'Cargo.toml')
            if os.path.exists(c):
                d=tomllib.load(open(c,'rb'))['package']
                print(p['name'], p['version'], d.get('license'), d.get('rust-version'))
                break
PY
# EXIT=0；关键值见第 4 节：iced 0.14.0 MIT 1.88；zbus 5.19.2 MIT 1.87；
# ksni 0.3.9 Unlicense 1.80；mpris 2.1.0 Apache-2.0 1.54；option-ext 0.2.0 MPL-2.0；
# self_cell 1.3.0 "Apache-2.0 OR GPL-2.0-only"；iced_exdevtools vendor MIT

readelf -d prototype/stack-probe/target/release/stack-probe | grep NEEDED
# EXIT=0；仅 libgcc_s.so.1、libm.so.6、libc.so.6
ldd prototype/stack-probe/target/release/stack-probe
# EXIT=0；仅 linux-vdso、libgcc_s.so.1、libm.so.6、libc.so.6、ld-linux
strings prototype/stack-probe/target/release/stack-probe | grep -oE 'lib(wayland-[a-z]+|xkbcommon|Qt[0-9A-Za-z]*|KF[0-9A-Za-z]*)\.so[^ ]*' | sort -u
# EXIT=0；libwayland-client.so / libxkbcommon.so 相关字符串；无 Qt/KF

objdump -T prototype/stack-probe/target/release/stack-probe | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1
# EXIT=0；GLIBC_2.39

rustc --version   # rustc 1.100.0 (0ef1bc386 2026-11-09)
cargo --version   # cargo 1.100.0
rustup toolchain list  # stable-x86_64-unknown-linux-gnu (active, default)
apt-cache policy rustc  # 候选 1.85.1+dfsg1-1+deb13u1（低于 1.88）；另 backports 1.99.1
```

- 发行版元数据（只读查询，未在对应容器实跑）：Debian 12 bookworm rustc 1.63.0+dfsg1-2（[packages.debian.org](https://packages.debian.org/search?keywords=rustc&lang=zh-cn)）；Debian 13 trixie 1.85.1（本机 apt-cache）；Fedora 42 updates/testing 存在 rust-1.88.0-1.fc42（[镜像](https://mirror.atl.adaptivedatanetworks.com/fedora/linux/updates/testing/42/Everything/x86_64/Packages/r/?C=S;O=A)）；本地 [ci.md](ci.md) 已记录 Debian 12 用 rustup 1.88.0、Fedora 42+ 要求 rust >= 1.88。
- 失败/排除记录：`cargo metadata --format-version 1 --offline` EXIT=101（需 HTTP 解析 registry，未产出 JSON；改用本地 lock/manifest）；`selection-gui-probe` 首次构建 EXIT=101（缺 `[workspace]`，补后 EXIT=0）；`selection-probe` 首次构建 EXIT=101（zbus 5.19.2 signal 类型不支持 `.body()`，改用 `.args()` 后 EXIT=0）。上述失败均已在最终代码中修正，未影响最终探针结论。

## 9. 后续建议（阶段 1 入口）

1. **冻结组合**（提交维护者确认并回填 PRD 7.6）：`iced 0.14.0`（tiny-skia，无 wgpu）+ `iced_layershell 0.19.1` + `zbus 5.19.2` + `tokio 1.55.1` + `ksni 0.3.9`（或阶段 1 评估 zbus 直接 SNI 以去除 Unlicense 依赖）+ `notihub-core` 自研 INI/JSON + `notihub-core` `CommandPlan`；Rust **≥1.88**；保持 Cargo.lock 精确锁定；阶段 1 先建 Debian 12 容器 + rustup 1.88 构建门禁。
2. **Surface 策略**：为通知弹窗、OSD、通知中心设计常驻/预热 layer surface（按输出管理、隐藏复用）；禁止每条通知新建 surface；阶段 1 用 `measure.py` 测量常驻 surface 首帧与新建 surface 两条路径，目标 P95 ≤50 ms；同时测 100/125/150/200% 缩放与动画 CPU。
3. **KGlobalAccel**：按真实 XML 修正 zbus proxy：`isGlobalShortcutAvailable(key: i32, component: String)`、`yourShortcutGotChanged`、`yourShortcutsChanged` 的精确 D-Bus 名称/参数；启动前检查 `org.kde.kglobalaccel` 是否注册；仅在服务存在时注册，动作组件改为 `notihub` 并提供迁移说明；实现 Portal GlobalShortcuts 探测与 CreateSession/BindShortcuts 路径（含用户拒绝处理），无 portal 时在日志/迁移指南提示合成器绑定 `notihubctl`；真实注册测试必须可撤销且不污染用户配置。
4. **门户完整实现**：按 `src/portalbackend.h` + 规范实现 `org.freedesktop.impl.portal.Notification` v1/v2（含 `version`/`SupportedOptions` 属性、`AddNotification` 所有字段、`RemoveNotification`、`ActionInvoked` 参数 `av`、替换/关闭/身份校验），保留「拥有 Notifications 且 Portal 开启时 v2，否则 v1 中继」的旧语义；阶段 1 与真实 xdg-desktop-portal 前端/沙箱应用联调并补 v1 测试。
5. **规则安全**：保留直接 argv 的无 shell 执行；对 `sh -c` 脚本内占位符做安全处理（推荐把通知字段改为环境变量引用或位置参数，禁止把不可信文本内联进脚本；如为旧规则兼容必须保留，则明确记录风险并在迁移指南提示，同时加注入回归测试）。补空格/元字符/换行/引号/反引号/通配符测试。
6. **配置兼容**：对 `[$e]`/`[$i]`、`$HOME` 展开、转义逗号列表、注释/重复键/大小写做决定与 golden 测试；按 `golden-samples.md` 用真实样本全量比对（只读复制、脱敏）；字体/主题未知字段保留已通过，继续保持。
7. **SNI/MPRIS 健壮性**：无 watcher / `WontShow` 不崩溃，watcher 出现可重试；托盘真实显示人工验收；MPRIS 只读属性/信号边界测试，确保不调用控制方法；如采用 `mpris` crate 再编译验证。
8. **打包与许可**：在 Debian 12 容器（glibc 2.36）用 rustup 1.88 重建，避免 Debian 13 的 GLIBC_2.39 基线；声明 `libwayland-client0`/`libxkbcommon0` 运行依赖（dlopen 不在 NEEDED 中）；补第三方许可清单（Unlicense、MPL-2.0 option-ext、Apache/GPL-2.0-only self_cell），由维护者确认；删除/跟踪 iced_exdevtools 本地 patch 上游修复。
9. **CI/矩阵**：阶段 0 最小 Debian 12 CI 用 rustup 1.88 + `measure.py` 的私有 D-Bus/XDG 隔离方法；阶段 3 补 Ubuntu 24.04、Fedora 42+/Rawhide 构建与无头 sway 冒烟。

## 10. 本轮新增/复用文件

| 路径 | 说明 |
| --- | --- |
| [`prototype/selection-probe/Cargo.toml`](../../prototype/selection-probe/Cargo.toml) / `Cargo.lock` / [`src/main.rs`](../../prototype/selection-probe/src/main.rs) | 阶段 0 验证探针：config、exec、dbus-server/client、kglobal-mock/client/absent、tray nowatcher/assume/watcher、mpris-mock/real、monitor emit/perm；独立 `[workspace]` |
| [`prototype/selection-gui-probe/Cargo.toml`](../../prototype/selection-gui-probe/Cargo.toml) / `Cargo.lock` / [`src/main.rs`](../../prototype/selection-gui-probe/src/main.rs) | layer-shell 多窗口/输入事件订阅 GUI 探针（iced 0.14 + iced_layershell 0.19.1） |
| `prototype/stack-probe/`（既有） | 已有 iced/layer-shell 最小原型与 vendored `iced_exdevtools`；本轮只读其配置/产物，未修改 |
| `crates/notihub-core/`（只读） | 配置/规则/主题/字体模块，本轮未修改 |
| [`docs/notihub/rust-selection.md`](rust-selection.md) | 本报告 |

> 本报告结果需维护者确认后冻结；按任务约束未修改 PRD 7.6，建议确认后将第 1 节结论与第 6 节等价替代回填 PRD 7.6 决策表，再进入阶段 1。
