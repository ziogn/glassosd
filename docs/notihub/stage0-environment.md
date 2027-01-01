# 阶段 0：参考机与工具链冻结记录

- 记录日期：2027-01-01（Asia/Shanghai）
- 目的：冻结 PRD 7.4「性能测量约束」要求的参考机、运行环境、清缓存策略与隔离测量方法。
- 冻结范围：硬件、内核、合成器、主题、缩放、桌面会话在阶段 0 退出后至 1.0.0 发布前不再变更。

## 参考机

| 项目 | 值 |
| --- | --- |
| 主机名 | ziogn |
| 硬件 | AMD Ryzen 9 7940HS w/ Radeon 780M Graphics，8 核 16 线程 |
| 内存 | 28 GiB（`free -h` 显示 total 28Gi） |
| 内核 | Linux 6.12.122+deb13-amd64（Debian 6.12.122-1，2026-12-15） |
| 发行版 | Debian GNU/Linux 13 (trixie)，13.8 |
| 显示会话 | KDE Plasma Wayland（`XDG_CURRENT_DESKTOP=KDE`，`XDG_SESSION_TYPE=wayland`） |
| 合成器 | KWin 6.3.6（kwin-wayland 4:6.3.6-1+deb13u1） |
| Plasma | 6.3.6（plasma-workspace 4:6.3.6-2） |
| 显示器 | HDMI-A-1，2560x1440@60，Scale 1，无旋转/过扫描，sRGB |
| 全局主题/配色 | ColorScheme=Ant-Dark（`~/.config/kdeglobals`） |
| Wayland 显示 | `WAYLAND_DISPLAY=wayland-0`，`XDG_RUNTIME_DIR=/run/user/1000` |
| 字体数量 | `fc-list` 2835 行 |

## 工具链与依赖

| 工具 | 版本/路径 |
| --- | --- |
| Rust | rustc 1.100.0 / cargo 1.100.0 |
| Qt | Qt 6.8.2（QMake 3.1，`/usr/lib/x86_64-linux-gnu`） |
| KF6 | libkf6configcore6 6.13.0-2 |
| D-Bus | dbus-daemon、busctl 可用；python3-dbus 1.4.0 + gi |
| 构建/打包 | gcc/cc、dpkg-deb 1.22.22、rpmbuild 4.20.1、Docker 29.10.2 |
| 截图/输入 | spectacle、wl-copy、kwin_wayland 可用；grim 未安装 |
| 其他 | 无 podman、无 wf-recorder |

## 性能基线二进制

- 基线来源：当前 main 分支 glassosd 0.3.5，PRD 指定 commit `a25b4a4e4909a7392435cb92559c531a6f807d85`。
- 仓库当前 HEAD：`4aa5d0751f254e2cabf3ceaeb9babf366c4a5375`。
- 校验：`git diff --stat a25b4a4..HEAD -- src qml CMakeLists.txt` 无输出，源码层面与本分支 main 等价；使用 `build-local/glassosd --version` 输出 `glassosd 0.3.5`。
- 二进制：`build-local/glassosd`，SHA-256 `478ad4d9a42fe4fbace4e659a635b50880fa46ccfcc036ec49e1cb279ffb6bf3`。
- 注意：不要使用 `build/glassosd`（体积 40 MB 的旧调试构建）；本阶段所有基线统一使用 `build-local/glassosd`。

## 清缓存策略

- 参考机无 root，无法写 `/proc/sys/vm/drop_caches`；阶段 0 基线不清理页面缓存（README/报告显式注明）。
- 每次冷启动使用全新的临时 `HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_CACHE_HOME` 与私有会话总线，但可执行文件与 Qt/KF6 运行库页面缓存保留。
- 后续冻结：阶段 0 结束后保持同机、同主题、同缩放，不重启登录会话；若必须重启，记录并重新测基线。

## 隔离测量方法（`tools/bench/measure.py`）

- 私有 D-Bus：每次测量启动独立 `dbus-daemon`（`unix:path=<tmp>/bus`，`EXTERNAL` 认证，仅允许必要策略），不接触用户会话总线，避免与正在运行的 `/home/ziogn/.local/bin/glassosd`（PID 3337182）冲突或误触发旧服务自动激活。
- 私有 XDG：`HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_CACHE_HOME` 指向临时目录；`XDG_CONFIG_DIRS` 指向空目录以隔离 `/etc/xdg/glassosdrc` 系统预设，保证「默认配置」是内置默认值。
- 保留 `WAYLAND_DISPLAY` 与 `XDG_RUNTIME_DIR`，使用真实 KWin Wayland 会话渲染。
- 进程以新会话启动，结束时按进程组终止；总线 daemon 结束时一并终止。
- 依赖：`python3-dbus`（基准工具，不是运行时依赖）、`dbus-daemon`、`cc`（首次编译 `tools/bench/wayland_trace.c` 为 `build/bench/wayland_trace.so`）。

## 测量命令

```sh
python3 tools/bench/measure.py --mode cold-start --out build/bench/baseline-cold.json
python3 tools/bench/measure.py --mode idle --out build/bench/baseline-idle.json
python3 tools/bench/measure.py --mode latency --out build/bench/baseline-latency.json
python3 tools/bench/measure.py --mode load --out build/bench/baseline-load.json
# 或一次跑完（约 4 分钟）
python3 tools/bench/measure.py --mode all --out build/bench/baseline-all.json
```

新版本测量：`python3 tools/bench/measure.py --target target/release/notihub --mode all --out build/bench/notihub-all.json`（脚本按目标名自动切换 `notihubrc`、数据目录 `notihub`、控制总线 `org.notihub.*`）。
