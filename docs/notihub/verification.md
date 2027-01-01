<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 验证记录

本文件记录 notiHub 各阶段的可复现实测证据。所有命令均由执行者真实运行并记录 EXIT 码；未执行项在文末「未验证项」列出。

## 阶段 0：MSRV 与基线测试

- 日期：2027-01-01
- 环境：Debian 12 容器
- 工具链：rustc 1.88.0（与 `Cargo.toml` 的 `rust-version = "1.88"` 一致，为项目最低支持版本）
- 命令：`cargo test --locked -p notihub-core -p notihub-cli`
- 结果：退出码 0，全部通过，共 303 项测试

| crate / 测试目标 | 数量 |
| --- | ---: |
| `notihub-core` lib（单元测试） | 54 |
| `notihub-core` `tst_appearance` | 31 |
| `notihub-core` `tst_config_rules` | 48 |
| `notihub-core` `tst_golden` | 33 |
| `notihub-core` `tst_history` | 37 |
| `notihub-core` `tst_migration` | 16 |
| `notihub-core` `tst_model` | 35 |
| **`notihub-core` 小计** | **254** |
| `notihub-cli` lib（单元测试） | 47 |
| `notihub-cli` `tests/dbus_mock` | 2 |
| **`notihub-cli` 小计** | **49** |

说明：该结果证明工作区的最小支持 Rust 工具链（1.88.0）能够解析、编译并通过核心库与控制 CLI 的全部测试（该次容器运行早于旧文件清理；清理后已在同一容器重建并重跑全量，见下文）。

## 阶段 1：全量单元测试与集成测试（宿主与 Debian 12）

- 宿主环境：Debian 13 主机，rustc 1.100.0，`cargo test --locked --workspace` → EXIT 0。
- 汇总（`grep 'test result:'` 27 个 target）：**401 passed, 0 failed, 0 ignored**。
- 覆盖：`notihub-core` 254（lib 54、appearance 31、config_rules 48、golden 33、history 37、migration 16、model 35）；`notihub-cli` 49（lib 47、dbus_mock 2）；`notihub-daemon` 单元测试 + 集成测试（含 `notifications_disabled_without_fdo_owner_serves_no_cards`、`portal_direct_v2_translation_actions_and_caller_gate`、`portal_relay_v1_when_notifications_module_disabled`）；`notihub-ui` 44–45（model/theme/render 等）；`notihub-extras` 30 + 3 集成（托盘 D-Bus 注册/菜单/图标、KGlobalAccel 快捷键注册与信号、OSD monitor 收到方法调用或报告拒绝）；`notihub-system` 7（系统监控）。
- Debian 12 容器清理后重跑：`docker run ... debian:bookworm bash packaging/ci-deb.sh` → EXIT 0。

## 阶段 3：CI 矩阵（本地 Docker 实跑）

命令形式（与 `.github/workflows/build.yml` 一致；`/tmp/ci-cargo`、`/tmp/ci-rustup` 为持久缓存卷，`/tmp/ci-*-final` 为工作树只读拷贝不含 target/dist/.git/prototype）：

```
docker run --rm -v /tmp/ci-deb-final:/workspace -v /tmp/ci-cargo:/opt/cargo -v /tmp/ci-rustup:/opt/rustup -w /workspace debian:bookworm bash packaging/ci-deb.sh
docker run --rm -v /tmp/ci-ubuntu-final:/workspace -v /tmp/ci-cargo:/opt/cargo -v /tmp/ci-rustup:/opt/rustup -w /workspace ubuntu:24.04 bash packaging/ci-deb.sh
docker run --rm -v /tmp/ci-rpm-final:/workspace -v /tmp/ci-cargo:/opt/cargo -v /tmp/ci-rustup:/opt/rustup -w /workspace fedora:42 bash packaging/ci-rpm.sh
docker run --rm -v /tmp/ci-rawhide-final:/workspace -v /tmp/ci-cargo:/opt/cargo -v /tmp/ci-rustup:/opt/rustup -w /workspace fedora:rawhide bash packaging/ci-rpm.sh
```

| 环境 | 工具链 | 总耗时 | EXIT | 关键阶段耗时 | 日志 |
| --- | --- | ---: | ---: | --- | --- |
| Debian 12（最终源码） | rustup 1.88.0 | 183 s | 0 | unit_tests=59s, deb_build=85s, deb_install=1s, smoke=1s, deb_uninstall=1s | `/tmp/ci-deb-final2.log` |
| Ubuntu 24.04（最终源码） | rustup 1.88.0 | 207 s | 0 | unit_tests=58s, deb_build=84s, deb_install=2s, smoke=0s, deb_uninstall=2s | `/tmp/ci-ubuntu-final.log` |
| Fedora 42（最终源码） | 系统 rustc 1.95.0 | 440 s | 0 | rpm_build=357s, rpm_install=1s, smoke=1s, rpm_uninstall=0s | `/tmp/ci-rpm-final3.log` |
| Fedora Rawhide（fc46，最终源码） | 系统 rustc | 370 s | 0 | rpm_build=323s, rpm_install=1s, smoke=1s, rpm_uninstall=0s | `/tmp/ci-rawhide-final.log` |

每个脚本实际验证项：
- 单元测试（`cargo test --locked --workspace`）在镜像内通过。
- 包清单：主包 3 个二进制（notihub/notihubctl/notihub-setup）、systemd user unit、2 个 D-Bus service、portal 文件、3 个 gzip man 页、themes、locale en/zh_CN 的 notihub.po；主包不含 `/etc/xdg/notihubrc`；扩展包仅含 `/etc/xdg/notihubrc`（RPM noarch）与 doc/copyright，不含 themes。
- 旧 `glassosd` / `glassosd-notify-config` fixture 包被新包替换（deb 用 dpkg-query 检查安装态，rpm 用 dnf）。
- `notihub --version` 输出含 `1.0.0`，`/etc/xdg/notihubrc` 存在。
- 非 root `smoke` 用户运行 `packaging/smoke.sh`：私有 dbus-daemon + headless sway（pixman，1280x800）+ `gdbus call Notify` 返回 id 1，进程存活。
- 一次性迁移：legacy `~/.config/glassosdrc` 与 `~/.local/share/glassosd/history.json` 逐字节复制到 `~/.config/notihubrc` 与 `~/.local/share/notihub/history.json`（`cmp` 通过），旧文件保留。
- 卸载后二进制与 `/etc/xdg/notihubrc` 删除，用户 `~/.config/notihubrc`、`~/.local/share/notihub/history.json` 保留。

注意事项（已修入脚本）：
- Debian 12 / Ubuntu 24.04 的 apt 在容器内需 `APT::Sandbox::User "root"`（`ci-deb.sh` 自动写入 `/etc/apt/apt.conf.d/99root`）。
- `packaging/*.sh` 必须为 0755，否则非 root 的 smoke 用户读 `smoke.sh` 会 Permission denied。
- Debian 12 的 rustup 安装 1.88.0；`Cargo.lock` 中 `uuid` 钉 1.26.1、`smol_str` 钉 0.3.2（0.3.3 被 yank 且 1.88 下 E0658；0.3.4+ 要求 1.89），`.cargo/config.toml` 设 `resolver.incompatible-rust-versions = "fallback"`。
- Fedora 42 的 sway 带 `cap_sys_nice=ep`，容器无 CAP_SYS_NICE 时非 root 执行失败，`ci-rpm.sh` 在安装后执行 `setcap -r /usr/bin/sway`。
- Fedora 42 `BuildRequires: rust >= 1.88`，spec 已声明。

## 阶段 3：本地模拟发布（禁止 push/tag/Release）

- 用清理后最终源码（含 `LICENSES/MIT.txt` 与 `tools/demo-notifications.sh`）在 Debian 12 与 Fedora 42 容器重建的 4 个包覆盖至 `dist/`：
  - `notihub_1.0.0_amd64.deb`（7,250,412 B，sha256 `e64bdef059b88b52e07abce202dbc750534d51beabc9dbd33977b9e941d0c502`）
  - `notihub-notify-config_1.0.0_all.deb`（1,804 B，sha256 `3cd739ce8fbb86e08e8ca091405b624f86925c94283af7e23bd2788a85db2332`）
  - `notihub-1.0.0-1.fc42.x86_64.rpm`（7,613,473 B，sha256 `a4d7459b83cffce75d02eff66165cdd215e39ebd3fd21fe681b47f2e65984f73`）
  - `notihub-notify-config-1.0.0-1.fc42.noarch.rpm`（7,927 B，sha256 `cadef60540f9f041e40cb62cb50ae43beb548a4fa228fd4e903c9cc0b852948f`）
- 生成 `dist/SHA256SUMS` 并执行 `sha256sum -c SHA256SUMS` → EXIT 0，4 个文件全部 OK。
- 第一次 Fedora 42 最终重跑在 `rpmbuild` 阶段失败（`Installed (but unpackaged) file(s) found: /usr/share/notihub/demo-notifications.sh`），已在 `packaging/notihub.spec` 的 `%files` 加入该脚本并重跑通过（日志即上表 `/tmp/ci-rpm-final3.log`）。
- 命名选择与 `.github/workflows/build.yml` 的 release job 一致（Debian 12 deb + Fedora 42 rpm），未创建 tag、未 push、未建 Release。

## 性能（KPI-1..3，详见 [performance-report.md](performance-report.md)）

- 基线（glassosd 0.3.5，commit a25b4a4）：冷启动中位 514.116 ms，空闲 RSS 164.77 MiB，通知延迟 P95 20.04 ms，负载 0 丢失。
- notiHub 1.0.0：冷启动中位 6.612 ms（≤257.058 ms），空闲 RSS 16.39 MiB（≤82.385 MiB），通知延迟 P95 44.736 ms（≤50 ms），3 轮负载 0 丢失。
- 命令：`python3 tools/bench/measure.py --target target/release/notihub --mode all --out build/bench/notihub-all.json` → EXIT 0。
- 口径：延迟候选侧用 `WAYLAND_DEBUG=1` 客户端 libwayland 时间戳 + `wayland_clock.c` roundtrip 校准到 CLOCK_MONOTONIC（Rust 通过 dlopen 加载 libwayland，LD_PRELOAD 拦截不到）；页面缓存未清（无 root drop_caches）。

## 未验证项

- 真实 GitHub Actions 托管 runner 上的工作流运行（需 push / 打 tag，本任务禁止）；本地 Docker 实跑覆盖了脚本与镜像逻辑。
- `git push`、tag、GitHub Release 发布；`git clone` 从远端重新拉取（REQ-01 仅核对 origin 已是 `https://github.com/ziogn/notiHub.git` 且历史仓库名满足）。
- 真实桌面会话（KDE Plasma 等）中的人工交互验收：弹窗/历史面板/控制中心点击、鼠标悬停、键盘快捷键实际触发、单 notification surface 在真实 3D 合成器下的观感；界面基线截图已由阶段 0 采集（`docs/notihub/ui-baseline/`，44 张），用户对基线的最终确认尚待进行。
- 高 DPI、多显示器、混合缩放下的布局与延迟；真实 3D 合成器下的延迟与 RSS。
- 补全/符号链接等异常输入，以及历史 JSON 超过 u32 等边界（见 golden-samples.md 的已接受差异）。
- 门户在真实 xdg-desktop-portal 服务链下的端到端调用（仅单元/集成测试与 D-Bus mock 覆盖）。
- KGlobalAccel 真实 KWin 会话下的快捷键（仅 mock 与 D-Bus 服务集成测试覆盖）。
- `notihubctl export/import/restart/log/test` 的真实运行环境端到端（仅单元测试覆盖）。
