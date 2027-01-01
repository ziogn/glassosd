# CI 方案与阶段门禁

- 状态：阶段 0 最小 CI 已落地，阶段 3 矩阵与发布流水线已写入工作流；实跑耗时见下文「实测记录」。
- 目标：满足 PRD 7.4「打包约束」与 8.4 阶段 0/3 退出标准。

## Runner 平台

- 平台：GitHub 托管 `ubuntu-latest` runner，仅作为 Docker 宿主；所有构建、测试、装包与冒烟都在目标发行版官方镜像内执行，避免 runner 自身较新 glibc 污染产物。
- 工作流：`.github/workflows/build.yml`，触发条件为 push main、push tag `v*`、pull_request 与 workflow_dispatch。
- 阶段 0（`.deb`）：`debian:bookworm`（Debian 12）。Ubuntu 24.04 在阶段 3 加入同一 deb job 矩阵。
- 阶段 3（`.rpm`）：`fedora:42` 与 `fedora:rawhide`，由 `packaging/ci-rpm.sh` 用 `rpmbuild -bb packaging/notihub.spec` 在干净容器中构建；Debian 12 / Ubuntu 24.04 由 deb job 构建 `.deb`。
- 发布：tag `v*` 时，`release` job 下载 `deb-debian-12` 与 `rpm-fedora-42` 两个 artifact（其余矩阵仍构建并通过冒烟，才允许 release 执行），在 `dist/` 生成并校验 `SHA256SUMS`，再调用 `gh release create`；任一矩阵失败则 release 不执行（门禁）。

## 无头 Wayland / D-Bus 冒烟方案

- 非 root 用户（CI 中为 `smoke`）运行 `packaging/smoke.sh`；sway 拒绝 root。
- 私有会话总线：脚本用 `dbus-daemon --config-file=... --fork` 创建临时 `unix:path=$XDG_RUNTIME_DIR/bus`，不接触宿主会话总线。
- 无头合成器：`WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman sway`，配置 `output HEADLESS-1 resolution 1280x800`。
- 冒烟内容：等待 `org.freedesktop.Notifications` 就绪 → 通过 `gdbus` 调 `Notify` 并检查回复 id → 确认进程存活 → 验证已装包的版本与清单 → 卸载后确认用户 `~/.config/notihubrc` 保留。
- 阶段 0 范围：只承诺 `.deb`；`.rpm` 自动化在阶段 3 纳入（PRD 7.4 允许阶段 0 仅 `.deb`）。本仓库工作流同时保留 rpm job 以在阶段 3 直接启用。

## 工具链

- Debian 12 官方 `rustc/cargo` 过旧（1.63），且 iced 0.14 要求 Rust 1.88（zbus 5.19 要求 1.87）；`packaging/ci-deb.sh` 总是通过 rustup 安装 1.88.0 最小工具链。
- Fedora 42+ 官方 `cargo`/`rust` 满足 ≥1.88；spec 的 `BuildRequires: rust >= 1.88` 已声明。
- 依赖仅来自发行版官方仓库与 crates.io（crates.io 由 Rust 工具链正常获取；工作流不使用任何私有仓库）。

## 实测记录

以下命令在本地 Docker 中按工作流相同方式执行（只读工作树拷贝挂载到 `/workspace`，容器内 root 跑脚本；`/opt/cargo` 与 `/opt/rustup` 为持久缓存卷）。完整命令、EXIT 码与耗时见 `docs/notihub/verification.md`。

| 环境 | 脚本 | 总耗时（最后实跑） | 结果 |
| --- | --- | ---: | --- |
| Debian 12（`debian:bookworm`，rustup 1.88.0） | `packaging/ci-deb.sh` | 183 s | EXIT 0，`CI OK` |
| Ubuntu 24.04（`ubuntu:24.04`，rustup 1.88.0） | `packaging/ci-deb.sh` | 207 s | EXIT 0，`CI OK` |
| Fedora 42（`fedora:42`，系统 rustc 1.95.0） | `packaging/ci-rpm.sh` | 440 s | EXIT 0，`CI OK` |
| Fedora Rawhide（`fedora:rawhide` fc46，系统 rustc） | `packaging/ci-rpm.sh` | 370 s | EXIT 0，`CI OK` |

说明：四行均为清理旧 C++/QML 文件并补齐 `LICENSES/MIT.txt`、`tools/demo-notifications.sh` 与 RPM `%files` 后、基于最终发布源码的实跑结果（Fedora 42 首次重跑因 spec 漏列 `demo-notifications.sh` 失败，补入后重跑通过）。GitHub 托管 runner 上的真实工作流运行未执行（需要推送/打 tag，本任务禁止）。

打包脚本约定（`packaging/ci-deb.sh:32-33`、`packaging/ci-rpm.sh:38-39`）使用 `realpath` 绝对路径传给 `apt-get install` / `dnf install`，避免相对路径被当作仓库包名；`packaging/*.sh` 需保留可读权限（0755），否则非 root 的 `smoke` 用户运行 `smoke.sh` 会报 Permission denied。
