# notiHub 性能基线报告（阶段 0 冻结）

- 日期：2027-01-01
- 基线：`build-local/glassosd`（glassosd 0.3.5，源码与 commit `a25b4a4e4909a7392435cb92559c531a6f807d85` 一致，仓库 HEAD `4aa5d0751f254e2cabf3ceaeb9babf366c4a5375`），SHA-256 `478ad4d9a42fe4fbace4e659a635b50880fa46ccfcc036ec49e1cb279ffb6bf3`
- 参考机与环境冻结记录：[stage0-environment.md](stage0-environment.md)
- 测量脚本：[tools/bench/measure.py](../../tools/bench/measure.py)、Wayland 帧追踪器 [tools/bench/wayland_trace.c](../../tools/bench/wayland_trace.c)
- 原始 JSON 汇总：[bench/baseline-cold.json](bench/baseline-cold.json)、[bench/baseline-idle.json](bench/baseline-idle.json)、[bench/baseline-latency.json](bench/baseline-latency.json)、[bench/baseline-load.json](bench/baseline-load.json)

## 测量方法

所有测量在同一台参考机、同一 KDE Plasma 6.3.6 / KWin 6.3.6 Wayland 会话（wayland-0，2560x1440@60，缩放 1，Ant-Dark 配色）下进行，参考机、清缓存策略与测量条件在阶段 0 冻结。

- 每次运行使用全新临时 `HOME`、`XDG_CONFIG_HOME`、`XDG_DATA_HOME`、`XDG_CACHE_HOME`，`XDG_CONFIG_DIRS` 指向空目录，隔离用户与 `/etc/xdg` 配置。
- 每次测量启动私有最小 `dbus-daemon`（`EXTERNAL` 认证），不接触用户会话总线，避免与已运行的旧 glassosd 冲突或自动激活系统服务。
- 冷启动：执行可执行文件，直到 D-Bus 名称 `org.freedesktop.Notifications` 注册且 `GetServerInformation` 成功；10 次，取中位数。
- 空闲 RSS：启动后等待 60 秒（默认配置、空历史、无通知），读取 `/proc/<pid>/status` 的 `VmRSS`；3 次，取中位数。
- 隔离通知延迟：配置 `[Notifications] Enabled=true, Limit=100, CoalesceThreshold=0, CoalesceWindowMs=0, AutoCollapseOver=1000, IdleThresholdMs=0, HoverPause=false`；3 条预热后，以 200 ms 间隔发送 100 条不同应用、唯一 `x-dunst-stack-tag` 的通知；对每次 `Notify`，取该次调用返回之后该进程首个 `wl_surface.attach` 时间戳（`LD_PRELOAD` 拦截 `wl_proxy_marshal_flags`，`CLOCK_MONOTONIC`）减去 `Notify` 返回时间，取 P95。同时记录 `first_attach_after_send`、`first_commit_after_reply` 与 `Notify` 应答耗时作为诊断。
- 负载回归：同时到达 30 条同应用通知、4 应用各 7 条共 28 条混合突发、210 条刷屏；通过控制接口 `DismissAll` 统计合并卡片数，并与 `history.json` 核对 0 丢失、容量 200 且保留最新 200 条。
- 清缓存策略：参考机当前用户无 root，无法写 `/proc/sys/vm/drop_caches`；基线**未清理页面缓存**，每次冷启动仅更换临时配置/数据目录。

## 复现命令

```sh
cc -shared -fPIC -O2 -o build/bench/wayland_trace.so tools/bench/wayland_trace.c -ldl
python3 tools/bench/measure.py --mode cold-start --cold-runs 10 --out build/bench/baseline-cold.json
python3 tools/bench/measure.py --mode idle --out build/bench/baseline-idle.json
python3 tools/bench/measure.py --mode latency --out build/bench/baseline-latency.json
python3 tools/bench/measure.py --mode load --out build/bench/baseline-load.json
# 或一次执行：python3 tools/bench/measure.py --mode all --out build/bench/baseline-all.json
```

新版本测量使用 `--target target/release/notihub`（脚本按目标名切换 `notihubrc`、`notihub` 数据目录与 `org.notihub.*` 总线名）。

## 基线结果与目标

| 指标 | PRD 测量口径 | 基线实测 | KPI 目标 | 达标线（相对基线） |
| --- | --- | --- | --- | --- |
| KPI-1 冷启动 | 10 次中位，到 `GetServerInformation` 成功 | **514.116 ms**（min 488.445，p95 582.965，max 589.218） | ≤ 基线 50% | ≤ 257.058 ms |
| KPI-2 空闲 RSS | 3 次 × 60 秒 `VmRSS` 中位 | **164.77 MiB**（168728 KB；三次 168852 / 168728 / 168608 KB） | ≤ 基线 50% | ≤ 82.385 MiB |
| KPI-3 通知延迟 | 隔离合并/队列，100 条独立弹窗，`Notify`→首帧 attach，P95 | **20.04 ms**（median 13.537，mean 13.805，max 20.901） | ≤ 50 ms | ≤ 50 ms |
| KPI-4 负载回归 | 30 条同应用、28 条混合、210 条容量 | 全部通过：0 丢失，合并卡片 1 / 4，历史 30 / 28 / 200（保留最新 200） | 不丢通知，合并/队列/历史/界面响应正常 | 与基线行为等价 |

KPI-3 诊断：`first_attach_after_send` P95 16.604 ms；`first_commit_after_reply` P95 20.051 ms；`Notify` 应答 P95 9.074 ms（median 5.770 ms）；轨迹共 1038 次 attach / 1039 次 commit（弹窗入场动画持续提交帧）。主指标按 PRD 语义采用 `Notify` 返回到首帧 attach 的 after-reply 归因，等待动画结束的后续帧不计入。

负载细节：

| 场景 | 发送 | 应答/错误 | 控制调用耗时 | 合并卡片 | 历史条数 | 丢失 |
| --- | --- | --- | --- | --- | --- | --- |
| 30 条同时同应用 | 30 | 30 / 0 | 22.76 ms | 1（DismissAll） | 30 | 0 |
| 28 条 4 应用混合突发 | 28 | 28 / 0 | 43.94 ms | 4（DismissAll） | 28 | 0 |
| 210 条刷屏 | 210 | 210 / 0 | 216.46 ms | — | 200（保留最新 200） | 0 |

## 冻结结论

- 参考机、运行环境、清缓存策略、测量脚本与基线报告已冻结；阶段 1 起不得改动硬件、内核、合成器、主题与缩放。
- 后续 notiHub 复测必须使用同一脚本与同一隔离方法；KPI-1 ≤257.06 ms、KPI-2 ≤82.39 MiB、KPI-3 P95 ≤50 ms；任一项不达标不得发布。
- 若后续修改 `measure.py` 的测量口径，必须同步更新本报告并重新测基线，保持新旧版本同口径可比。
