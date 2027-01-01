<!--
SPDX-FileCopyrightText: 2026 notihub contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# 性能报告（1.0.0）

本报告对比 PRD 7.4 的参考机基线（glassosd 0.3.5，commit `a25b4a4`）与 Rust 重写候选版本（notiHub 1.0.0）。测量日期 2027-01-01，同一参考机、同一 KDE Plasma Wayland 会话（`WAYLAND_DISPLAY=wayland-0`）、同一 1280x800 测试布局。基线方法与原始数据见 [performance-baseline.md](performance-baseline.md)，原始 JSON 在 `docs/notihub/bench/`。

## 结果总览

| KPI | 基线实测 | 1.0.0 实测 | 目标 | 相对基线 | 结论 |
| --- | ---: | ---: | --- | ---: | --- |
| KPI-1 冷启动（中位） | 514.116 ms | **6.612 ms**（min 5.244，max 7.812，n=10） | ≤257.058 ms（基线 50%） | 1.29%，约 77.8× 更快 | 通过 |
| KPI-2 空闲 RSS（中位） | 164.77 MiB | **16.39 MiB**（runs 16.43 / 15.90 / 16.39，3×60s） | ≤82.385 MiB（基线 50%） | 9.95%，约低 90.1% | 通过 |
| KPI-3 通知延迟 P95 | 20.04 ms | **44.736 ms**（n=100，median 11.207，mean 21.172，max 47.978） | ≤50 ms | 基线的 2.23× | 通过（余量 5.264 ms） |
| KPI-4 安装包可用性 | — | 见 [verification.md](verification.md) | 干净环境安装、旧包替换、首条通知、卸载 | — | 见验证记录 |
| KPI-5 迁移保留 | — | 见 [verification.md](verification.md) | 旧数据全部迁移且旧文件保留 | — | 见验证记录 |
| KPI-6 功能基线 | — | 见 [verification.md](verification.md) | PRD-glassosd 8.1 P0 + REQ-01..16 | — | 见验证记录 |

命令：`python3 tools/bench/measure.py --target target/release/notihub --mode all --out build/bench/notihub-all.json`（EXIT 0）。产物复制为 [docs/notihub/bench/notihub-all.json](bench/notihub-all.json)。

## 负载回归

| 场景 | 发送 | 回复/错误 | 卡片合并 | 历史 | 丢失 | 结论 |
| --- | ---: | --- | --- | --- | ---: | --- |
| 同应用 30 条并发 | 30 | 30 / 0 | 合并为 1 卡 | 30 条，ID 完全匹配 | 0 | 通过 |
| 4 应用 × 7 条混合并发 | 28 | 28 / 0 | 合并为 4 卡 | 28 条，ID 完全匹配 | 0 | 通过 |
| 历史容量 210 条 | 210 | 全部接受 | — | 保留 200 条且为最新 200 条 | — | 通过 |

首轮负载测量曾因 `handle.rs` 以固定 100 ms 推进 250 ms 的 tick 循环，导致 1500 ms 保存防抖实际变为 3750 ms、测量在 2.5 s 时读不到 `history.json`。已将 tick 推进改为 `TICK_MS`（250 ms）后重跑，上表为修复后的结果。

## 测量方法差异与限制

- 冷启动、空闲 RSS、负载场景沿用基线脚本口径；页面缓存未清（无 root 权限执行 `drop_caches`），两次测量均如此并记录在 JSON 的 `host.page_cache_dropped=false`。
- 通知延迟的基线使用 `LD_PRELOAD` 拦截 `wl_proxy_marshal_flags` 记录 attach/commit；Rust 客户端通过 dlopen 加载 libwayland，LD_PRELOAD 无法拦截，候选版本改用 `WAYLAND_DEBUG=1` 的客户端侧 libwayland 时间戳（`-> wl_surface#.attach/.commit`），经 [wayland_clock.c](../../tools/bench/wayland_clock.c) 的 roundtrip 校准换算到 `CLOCK_MONOTONIC`（`mono = ts/1000 - offset`）。两侧语义均为 `Notify` 返回到达后首个 `wl_surface.attach`/`commit` 的时间差。
- P95 余量约 5.3 ms，100 条样本的 max 为 47.978 ms；基线 P95 更低（20.04 ms），但满足 PRD 规定的 ≤50 ms 上限。未对延迟做进一步调优，若后续要求逼近基线水平需再分析渲染路径（常驻单 surface 每 16 ms tick 重绘）。
- 未实测高 DPI/多显示器、真实 3D 合成器下延迟与 RSS；参考机只有单个 1280x800 虚拟输出条件用于基准与冒烟。
