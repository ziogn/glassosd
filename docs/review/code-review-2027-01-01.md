# notiHub 1.0.0 只读代码审查报告

- 审查日期：2027-01-01
- 仓库：`/home/ziogn/vsprojects/glassosd`
- 分支：`feat/code-review-2027-01-01`，审查基线 HEAD `cbdc3202e42722d8328f940c77f0ce9b36df477e`
- 范围：`crates/` 下 6 个 crate（core、daemon、ui、extras、system、cli）的 `src/` 与测试
- 方式：只读；4 个只读子代理并行审查，主代理回读源码与测试日志复核关键结论
- 状态：39 条问题已修复（修复提交 `a705e2c0210b3b49037f22af6912a41476ef414a`，2027-01-01），本报告随修复一并提交

## 一、当前代码情况

- 审查基线工作区：`git status --porcelain` 输出为空；工作区干净。审查后新增本报告。
- 规模：workspace 6 个 crate（`notihub-core`、`notihub-daemon`、`notihub-ui`、`notihub-extras`、`notihub-system`、`notihub-cli`），版本 `1.0.0`，`rust-version = 1.88`；`crates/` 下 83 个 `.rs` 文件，共 44,854 行（含测试）。
- 构建/测试实际状态：
  - `cargo test --locked --workspace` → EXIT 101；唯一失败 `notihub-cli ctl::tests::status_does_not_require_daemon_and_shows_defaults`（`crates/notihub-cli/src/ctl.rs:2175`）。
  - `cargo test --locked --workspace --no-fail-fast` → 27 个 `test result`，400 passed / 1 failed / 0 ignored，EXIT 101；日志 `/tmp/notihub-test-nff.log`。
  - 失败根因：`Harness::cfg()` 用 `Config::with_paths(user, system)`，`system_config_file()` 固定 `/etc/xdg/notihubrc`（`crates/notihub-core/src/paths.rs:82-84`）；宿主 `notihub-notify-config` 安装的系统配置设置了 `Enabled=true`，使 `status` 输出 `true` 而非测试断言的 `true (default)`，测试未隔离系统配置。
  - 修复后（`a705e2c`）：`cargo test --locked --workspace` 与 `--no-fail-fast` 均为 EXIT 0，28 个 `test result`，466 passed / 0 failed / 0 ignored；`git diff --check` EXIT 0。
- 审查阶段全程只读：未修改源码、配置或 CI，未启动 daemon/GUI，未执行任何写入/格式化命令；后续修复、提交与本机安装验证见下文。

## 二、问题清单

> 按严重度降序；共 39 条。每条“测试覆盖”指现有测试是否覆盖该触发路径。

### 高

**1. 配置读取失败被当成空文件，后续编辑覆盖清空用户配置**
- 位置：`crates/notihub-core/src/config.rs:303-309、601-604、687-694、761-768`
- 触发：`~/.config/notihubrc` 非 UTF-8、不可读或 I/O 失败，随后任意 `write_key`/`delete_key`/`NotifyConfig::set_value`。
- 实际：`IniDoc::load` 返回 `Err`，`reload()` 用 `unwrap_or_default()` 静默变成空文档；`edit()` 只检查 `is_writable()`，`commit()` 将仅含本次修改的文档原子写回，原有 group/注释/键永久丢失。
- 期望：区分 NotFound 与读取/解码错误；读取失败时保留旧状态或报错，拒绝基于空文档写入。
- 建议：让 `load` 返回错误并记录；`reload` 失败时保留旧内容，`edit/commit` 拒绝写入。
- 测试覆盖：无 invalid UTF-8/不可读文件用例；`tst_config_rules.rs:468` 仅测正常外部修改，653 仅测只读位。

**2. 锁屏时等待队列中的 Hide 通知被晋升显示，隐私泄露**
- 位置：`crates/notihub-core/src/model.rs:393-404、289-303、461-464、839-852`
- 触发：解锁态 `limit=1`，`Show` 通知在显示、`privacy=Hide` 通知在等待；锁屏后前者关闭（`exit_ms<=0` 走 `close_id`，否则动画结束 `tick`）。
- 实际：`set_screen_locked` 只关闭 displayed 中 Hide 项，不清 waiting；`update` 无条件 `pop_front` 晋升，不检查 `screen_locked`/Hide；`visible_summary/body` 只脱敏 HideContent，导致 Hide 通知在锁屏完整显示。
- 期望：锁屏期间不得晋升/显示 effective 隐私为 Hide 的等待项，应关闭或跳过。
- 建议：`set_screen_locked` 同步清理 waiting 中 Hide 项；`update` 晋升前检查锁屏与隐私策略。
- 测试覆盖：`tst_model.rs:647-694` 仅测锁屏时新插入及已显示 Hide 的关闭，无等待队列晋升用例。

**3. CLI 导入/导出递归跟随符号链接，任意文件读取与递归 DoS**
- 位置：`crates/notihub-cli/src/ctl.rs:1839-1853`（`copy_tree`），导出调用 `1612-1622`，导入调用 `1707-1719`，tar 解包 `1675`。
- 触发：导入含符号链接的恶意 tar（如 `themes-config -> ~/.ssh`、`a -> .` 自环），或用户主题目录内存在指向外部文件的链接时执行 export。
- 实际：`from.is_dir()`/`fs::copy` 均跟随链接：导入会复制链接目标下任意可读文件，自环无限递归；导出会把目标内容打入 tar；tar 条目没有类型校验。
- 期望：拒绝或跳过符号链接与非普通文件，限制递归深度，并确认目标位于源目录内。
- 建议：`copy_tree` 改用 `symlink_metadata` 拒绝非普通文件；导入后自行安全遍历并加深度上限。
- 测试覆盖：`ctl.rs:2369-2382` 仅测正常导出与缺失文件，无符号链接/恶意归档用例。

**4. setup 状态文件非原子写入，崩溃后撤销记录丢失**
- 位置：`crates/notihub-core/src/setup.rs:414-427`（`save_state` 直接 `fs::write`）、`120-122`（`SystemFs::write`）、`398-410`（`load_state`）、`1582-1587`（`run_undo`）。
- 触发：保存状态时崩溃、断电、磁盘满，或两个 setup 并发写。
- 实际：`fs::write` 先截断再写；截断后崩溃留下空文件，`load_state` 视作空状态，undo 误报无可撤销项；半写 JSON 解析失败则 setup/undo 直接中止，已应用改动失去回滚记录。
- 期望：临时文件 + `fsync` + `rename` 原子替换，失败保留旧状态。
- 建议：在 `SetupFs` 增加原子写实现，临时文件 `sync_all` 后 rename，必要时 fsync 父目录。
- 测试覆盖：`tst_migration.rs:666-686` 仅测已存在损坏状态会中止，无写入中途失败用例。

### 中

**5. 锁屏中热更新 LockPrivacy 默认值不隐藏已显示的 Unset 通知**
- 位置：`crates/notihub-core/src/model.rs:279-287、348-354、839-852`；触发处 `crates/notihub-daemon/src/state.rs:248、265`。
- 触发：已锁屏且显示着 `lock_privacy=Unset` 的通知（旧默认 Show），配置热重载将 `LockscreenPrivacy` 改为 Hide。
- 实际：`set_lock_privacy_default` 只改设置并发 `DataChanged`，不重新评估或关闭任何行；该通知仍完整显示。
- 期望：锁屏期间按新默认值重新评估 displayed/waiting，effective 为 Hide 的立即关闭，HideContent 的脱敏。
- 建议：`set_lock_privacy_default` 调用与 `set_screen_locked` 共用的 Hide 过滤逻辑。
- 测试覆盖：`tst_model.rs:685-693` 仅在锁屏前设置 HideContent，无锁屏中修改默认值用例。

**6. Portal relay 未校验 D-Bus 信号发送者，可被伪造信号篡改**
- 位置：`crates/notihub-daemon/src/portal_relay.rs:588-656`；启动处 `daemon.rs:366-368`；注释 `590-592`。
- 触发：任意会话总线连接向 `org.freedesktop.Notifications` 接口发送伪造的 `ActionInvoked`/`NotificationClosed`/`ActivationToken` 信号，path 为固定 `FDO_PATH`。
- 实际：`MatchRule` 只限 interface，不校验 sender 是否为该名当前 owner；伪造 `ActionInvoked` 可触发 `OutSignal::PortalAction`（含 activation token），伪造关闭/令牌信号可篡改或清除 relay 状态。
- 期望：仅接受 `org.freedesktop.Notifications` 当前 owner 发出的信号，或改用 unicast/按唯一名过滤。
- 建议：查询 `GetNameOwner` 并比对 `msg.sender()`；每次 owner 变化时更新过滤。
- 测试覆盖：relay 测试未覆盖伪造 sender 用例；注释中“只有一个进程能拥有该名”的假设不成立。

**7. 锁屏/忙碌查询失败时 fail-open，隐私保护失效**
- 位置：`crates/notihub-daemon/src/watchers.rs:87-100、120-133`。
- 触发：锁屏状态或忙碌查询超时/返回 `None`/`Err` 时，Watch 逻辑调用 `set_screen_locked_observed(false)` / `set_busy_observed(false)`。
- 实际：瞬时失败被当作“未锁屏/不忙碌”，锁屏期间可能让 Hide/hide-content 与 QuietWhileBusy 失效。
- 期望：查询失败时保持上一次观测状态（fail-safe），直到成功确认。
- 建议：失败分支不更新状态，仅日志告警；增加连续失败处理。
- 测试覆盖：仅覆盖正常切换，无查询失败用例。

**8. Portal fd 同步阻塞读取位于全局状态锁/tokio worker 上，可卡死通知系统**
- 位置：`crates/notihub-daemon/src/dbus_portal.rs:81-113、289-439`（尤其 `343-348、360-365`）；`portal_relay.rs:167-198、443`；`daemon.rs:84-86`。
- 触发：客户端通过 portal 提交较大图标/声音 fd，或提交可 `lseek` 但读取阻塞的 fd（FUSE、管道/套接字伪装）。
- 实际：fd 的 `lseek+read`（上限 8MB）在 `shared.mutate` 全局 state 锁内或 tokio worker 线程执行（worker_threads=2）；不可 seek 的 fd 会直接丢弃图标/声音，可 seek 的阻塞 fd 会卡死全局锁与 worker。
- 期望：fd 读取移出全局锁到阻塞线程池，并加超时/大小上限；正确支持不可 seek 流。
- 建议：在锁外读取到内存后再 mutate；使用 `spawn_blocking` 与超时；不可 seek 时按流读取。
- 测试覆盖：未覆盖大 fd/阻塞 fd/不可 seek fd。

**9. replace 新通知提前返回时，旧通知未清理，导致状态不一致**
- 位置：`crates/notihub-daemon/src/handle.rs:689-709`。
- 触发：`replaces_id` 替换已有通知，且 `snooze_minutes>0`（689-699）或新通知 summary/body 均空（700-709）。
- 实际：函数直接 `return`，旧通知仍留在 model/UI/portal 中，而协议已宣告旧通知关闭、portal entry 被 forget，产生悬挂显示与错乱状态。
- 期望：替换路径在所有分支都清理旧通知并保持协议、模型一致。
- 建议：在提前返回前执行旧通知的关闭/清理逻辑。
- 测试覆盖：无 replaces_id + 贪睡/空文本用例。

**10. 用户 Dismiss 的 job 跳过清理，永久残留陈旧 UiJob**
- 位置：`crates/notihub-daemon/src/jobs.rs:705-735、832-843`；`handle.rs:1700-1724`。
- 触发：用户 Dismiss 一个 job，随后 daemon 收到 `Ended`。
- 实际：`job.dismissed=true`；`Ended` 先 `jobs.remove` 再 `if job.dismissed { return; }`，跳过 `handle.remove_job`，`state.jobs` 中陈旧 UiJob 永久残留，snapshot 仍显示。
- 期望：dismissed job 在结束后仍从 UiJob 状态中清除。
- 建议：无论是否 dismissed 都调用 `handle.remove_job`，仅抑制用户可见闭环行为。
- 测试覆盖：无 jobs 测试。

**11. setup 先执行副作用再记录状态，保存失败改动无法撤销**
- 位置：`crates/notihub-core/src/setup.rs:650-664`（`disable_unit`）、`815-835`（`disable_autostart`）、`1325-1344`（`service_step`）；`record_change` `429-441`。
- 触发：`systemctl disable --now`、写 autostart 或 `enable --now` 已成功，随后 `save_state` 失败。
- 实际：系统已改变，但 `record_change` 保存失败会 `pop` 记录并返回 Failed；后续 `--undo` 不知道此次改动，无法恢复。
- 期望：先持久化“待执行/已计划”记录再执行，或保存失败立即回滚副作用。
- 建议：调整顺序为记录成功后再执行并支持幂等重试，或失败时回滚并记录。
- 测试覆盖：`tst_migration.rs:507-757` 均为正常路径，无状态保存失败注入。

**12. 可写性判断只看 readonly 位，root 所有 0644 文件被误判可写**
- 位置：`crates/notihub-core/src/theme.rs:1415-1420、1797-1801、1422-1449`；`config.rs:671-684`（676、680）。
- 触发：普通用户编辑 `/usr/share/notihub/themes` 下 root:root 0644 主题，或用户配置路径为他人所有但 0644。
- 实际：`Permissions::readonly()` 仅在所有写位为 0 时为 true，0644 误判可写；`style_editable=true`，随后在 `/usr/share` 创建临时文件失败，返回泛化错误而非只读提示；`Config::is_writable` 同理。
- 期望：按有效 uid/实际可写性判断（如 `access(2)` 或在父目录探测），并返回明确只读错误。
- 建议：用 euid/写探测替代 `readonly()`，同时在 `set_style_value` 中映射错误。
- 测试覆盖：`tst_appearance.rs:756-788`、`tst_config_rules.rs:340-352` 仅测 `0444`；且 `tst_appearance.rs:753` 是恒真断言。

**13. history/snoozed 原子写丢弃原文件权限（0600→0644）**
- 位置：`crates/notihub-core/src/history.rs:186-211、248-251`；`snooze.rs:245-252`。
- 触发：`history.json`/`snoozed.json` 原权限为 0600（或更紧），任意保存历史/贪睡数据。
- 实际：`write_atomic` 新建临时文件未设置权限（通常 0644），`rename` 覆盖后原权限丢失；通知正文与历史可被本机其他用户读取。
- 期望：保留目标已有权限，新文件按隐私要求至少 0600。
- 建议：参照 `config.rs:504、536-537` 在 rename 前对临时文件设置原权限。
- 测试覆盖：`tst_history.rs:150` 仅验证 inode 原子替换，无权限保留测试。

**14. 迁移 copy_one 直接写最终路径且写完才 chmod，崩溃留下永久半成品**
- 位置：`crates/notihub-core/src/migration.rs:485-511`。
- 触发：迁移旧 `history.json`/`snoozed.json`/配置时崩溃或断电，或源文件权限 0600。
- 实际：以默认 umask 在最终路径 `create_new` 写入，完成才 `set_permissions`，期间可能被其他用户读取；写入中途死亡后目标已存在但内容不完整，下次运行在 `454-455` 命中 `SkippedExisting`，半成品永久保留；无 fsync/临时文件 rename。
- 期望：临时文件写入、先设权限、sync 后原子 rename，失败清理临时文件。
- 建议：同目录创建临时文件，设置源权限，`copy/flush/sync_all` 后 rename。
- 测试覆盖：`tst_migration.rs` 覆盖字节一致/不覆盖/符号链接，无崩溃与权限窗口测试。

**15. SnoozeStore 保存失败被忽略，重启后贪睡丢失或重复触发**
- 位置：`crates/notihub-core/src/snooze.rs:292、312、325、337`。
- 触发：磁盘满、目录只读或保存失败时调用 `snooze_at`/`wake_due`/`wake_all`/`remove`。
- 实际：`save()` 返回 Err 被 `let _` 丢弃且接口无错误返回：`snooze_at` 返回 wakeAt 但未落盘导致重启丢失；`wake_due` 已从内存移除且注释声称崩溃安全，但磁盘仍保留到期项，重启后重复唤醒；`remove` 删除项可能回归。
- 期望：持久化失败可感知并回滚/保留内存，或拒绝成功返回；落盘成功前不应宣称崩溃安全。
- 建议：返回 Result 或记录失败并恢复条目，调用方仅在保存成功后推进状态。
- 测试覆盖：`tst_history.rs:1212/1257/1284` 仅正常路径，无保存失败注入。

**16. 降级到等待队列的悬停卡片残留 hovered，重新显示后永不过期**
- 位置：`crates/notihub-core/src/model.rs:406-417、729-739、784、805`；界面见 `crates/notihub-ui/src/app.rs:462-464`。
- 触发：开启 `indicate_hidden` 且达到 limit 时新通知到达，或热重载降低 Limit，将最后一张正在悬停的卡片降级到 waiting；之后槽位释放重新晋升。
- 实际：降级时 `displayed.remove` 后 `hovered` 仍保留 id；晋升后 tick 过期过滤与 `timer_wanted` 都跳过 hovered，卡片不会自动超时；UI 只清理本地 `card_hover` 未发 `SetHovered false`。
- 期望：卡片离开 displayed 队列时（降级/关闭/合并）从 hovered 移除；UI 补发 unhover 事件。
- 建议：降级处 `self.hovered.remove(&n.id)`，并统一在离开 displayed 的路径清理。
- 测试覆盖：`tst_model.rs:452-480` 仅测 hover 保持/关闭开关，576-588 仅测 closing 不被降级，无 hover 降级再晋升用例。

**17. 对已关闭/不存在/陈旧通知 ID 仍发送 D-Bus ActionInvoked 等信号**
- 位置：`crates/notihub-core/src/model.rs:703-726`；`crates/notihub-daemon/src/handle.rs:1265-1300`。
- 触发：UI 对已关闭、已替换或陈旧 id 触发 `invoke_action`/`send_reply`/`activate`。
- 实际：`model` 未检查 id 是否 live 就无条件 push `ActionInvoked`/`Replied`/`ActivationToken`；daemon 只记录 `is_live` 作返回值但仍调用 model，信号照常发出。
- 期望：非 live id 直接拒绝，不产生外部信号。
- 建议：daemon 依据 `is_live` 提前返回错误；model 层同样防御性拒绝。
- 测试覆盖：无陈旧/关闭 id 动作测试。

**18. UI 收到任意配置修订变化即清空全部未保存草稿**
- 位置：`crates/notihub-ui/src/app.rs:428-444`（440-443）。
- 触发：用户在某设置页编辑并产生 `config_dirty`/`config_drafts`，同时 daemon 发来任意 config revision/values 变化（如保存了另一个字段）。
- 实际：无条件清空全部 `config_dirty` 和 `config_drafts`，静默丢弃用户未保存修改。
- 期望：仅清理已确认保存或无冲突的字段，保留本地未保存草稿或提示冲突。
- 建议：按字段合并 revision，避免全局清空；记录本地编辑基线。
- 测试覆盖：`app.rs` 无测试。

**19. MPRIS 播放器全部退出后仍显示旧状态，且每轮重复 poll**
- 位置：`crates/notihub-system/src/lib.rs:66、77-80、90-93`。
- 触发：所有 MPRIS 播放器退出（`poll()` 返回 `None`），或正常轮询。
- 实际：`last_mpris` 只在 `poll()=Some` 时更新，None 后仍克隆旧状态显示；且每轮循环在 77-79 与 91 各 poll 一次。
- 期望：无播放器时清空状态；每轮只 poll 一次，并能区分“无播放器”与总线失败。
- 建议：缓存可选状态，None 时清空并刷新；合并重复 poll。
- 测试覆盖：无测试。

**20. 默认动作通知的弹窗高度估算漏算按钮，底部被裁切**
- 位置：`crates/notihub-ui/src/widgets/common.rs:492-530`（517）；`popup.rs:147、158-165`。
- 触发：通知带 default action（`has_default_action=true`）但没有普通 actions。
- 实际：`popup.rs` 在 `has_default_action` 时仍渲染 Open 按钮；`estimate_popup_height` 仅 actions 非空才 +38，导致高度少算、底部按钮被裁切。
- 期望：估算高度同时计入默认动作按钮。
- 建议：条件改为 `!actions.is_empty() || has_default_action`。
- 测试覆盖：无 UI 布局测试。

**21. ConfigOpen 的初始分类依据旧历史过滤状态，中心/弹窗入口落错页**
- 位置：`crates/notihub-ui/src/app.rs:781-794`（787）。
- 触发：从通知弹窗打开设置（app 有值），或从中心打开设置（app=None），且当前 `history.group_filter` 非空/为空。
- 实际：用发送前快照的 `history.group_filter` 判断：弹窗设置在空 filter 时落 0 而非期望 6；中心设置在 filter 非空时落 6 而非 0。
- 期望：按入口类型（app 是否存在）决定初始分类，不受历史过滤影响。
- 建议：`if app.is_some() { 6 } else { 0 }` 或传入明确意图。
- 测试覆盖：无 `app.rs` 测试。

**22. SoundGate 热更新后 volume_quiet_ms 不生效**
- 位置：`crates/notihub-core/src/sound.rs:272-282、324-327、351-360`；`crates/notihub-daemon/src/state.rs:274`。
- 触发：运行中修改 Sounds 的 `VolumeQuietMs` 并热重载（`apply_config`）后调节音量触发 OSD。
- 实际：`settings.volume_quiet_ms` 已更新，但 `volume_gate` 仍按构造时值运行；`ScheduleVolume` 返回旧延迟，`remaining_ms/finish` 也按旧窗口判断。
- 期望：新配置立即生效或明确提示需重启。
- 建议：将 `settings` 改为私有并提供 `set_settings`/`set_quiet_ms` 同步重建 `BurstGate`。
- 测试覆盖：仅验证构造参数，无热更新测试。

**23. focus-set 校验前已部分写入，rule-set 不校验键值**
- 位置：`crates/notihub-cli/src/ctl.rs:356-371`（逐 pair 写）、`316-322`（rule-set 任意键直接写）、`236-243`（`write_key`）。
- 触发：`focus-set work allow=Slack bad=x`（第二个 pair 非法），或 `rule-set` 写入任意键/值。
- 实际：`allow=Slack` 先经 `write_key` 落盘并 reload，随后才因 `bad` 报错，配置留下部分修改；`rule-set` 没有任何键名校验。
- 期望：先整体校验所有 pairs，再用一次 `ConfigEditor` 原子提交；rule-set 限定允许键并校验值。
- 建议：先遍历校验，全部合法后统一写；rule-set 增加白名单。
- 测试覆盖：`ctl.rs:2255` 仅测全部合法的 focus-set，无部分失败用例。

**24. CLI 测试依赖宿主系统配置，在当前环境稳定失败**
- 位置：`crates/notihub-cli/src/ctl.rs:202、2175`；`crates/notihub-core/src/paths.rs:82-84`。
- 触发：运行 `cargo test --locked --workspace`，宿主装有 `notihub-notify-config` 且 `/etc/xdg/notihubrc` 存在 `Enabled=true`。
- 实际：`Harness::cfg()` 读取真实系统配置，`status` 输出 `true`，测试断言 `Enabled            true (default)` 失败，整个 workspace 测试 EXIT 101。
- 期望：测试隔离系统配置（临时 system path 或依赖注入），不随宿主安装变化。
- 建议：为 `Harness`/`Config` 注入临时 system 配置路径；或测试使用无系统配置的隔离环境。
- 测试覆盖：该测试自身即环境依赖用例；历史记录 401 passed 与当前 400 passed/1 failed 差异即来自此。

### 低

**25. Rule app-* 缺 appname 时退化为全应用匹配**
- 位置：`crates/notihub-core/src/rules.rs:336-345`，对照 `583-600`（`always_collapsed_apps`）。
- 触发：`[Rule app-foo]` 仅设置 `skip_display/timeout/always_collapsed` 等键，未写 `appname`。
- 实际：`load_rule` 的 `matcher.app_name=None`，规则匹配所有应用（如 `skip_display=true` 静默全部通知、`timeout=0` 使全部通知永不过期）；而 `always_collapsed_apps` 会回退组名后缀。
- 期望：`Rule app-` 组缺 appname 时回退组名后缀并按字面 glob 转义，与 `always_collapsed_apps` 一致。
- 建议：`load_rule` 统一从组名/键解析并回退。
- 测试覆盖：`tst_config_rules.rs:1085` 等均带 `appname`，无缺省用例。

**26. set_search_immediate 同文本提前返回，遗留防抖定时器与旧 applied_search**
- 位置：`crates/notihub-core/src/history.rs:760-770、774-785`。
- 触发：先 `set_search("foo")`（`search_timer_ms` 已设），随后 `set_search_immediate("foo")`。
- 实际：两处都因 `self.search == trimmed` 提前 return；定时器未清、`applied_search` 仍是旧值，立即接口未立即生效，直到 tick 才更新。
- 期望：相同文本但存在待处理定时器时，immediate 仍清除定时器并执行 `apply_search`。
- 建议：提前返回前检查 `search_timer_ms`；immediate 清定时器并应用。
- 测试覆盖：`tst_history.rs:758` 仅测不同文本的 immediate。

**27. timer_wanted 忽略 closing 行，与 tick 文档/next_deadline_ms 不一致**
- 位置：`crates/notihub-core/src/model.rs:744-745、797-807、811-834`。
- 触发：设置 `exit_ms>0`，`close_id` 将卡片标记 closing 并记录 deadline；无其它 live 卡片且非 idle，调用方仅在 `timer_wanted()` 为真时 tick。
- 实际：`timer_wanted` 只看 waiting 和 displayed 中 `!closing` 的行，closing 等待动画结束期间返回 false；而 `next_deadline_ms` 已包含 closing deadlines，调用方永不 tick，卡片滞留。
- 期望：存在未完成 closing 行时 `timer_wanted` 返回 true。
- 建议：`timer_wanted` 加入 `displayed.any(|n| n.closing)` 或直接基于 `next_deadline_ms`。
- 测试覆盖：`tst_model.rs:552-573` 手动 tick，724-740 未覆盖 closing；当前 daemon 主循环每 `TICK_MS` 无条件 tick，线上影响有限。

**28. UI 回退解析配置按钮与 daemon adapter 语义不一致**
- 位置：`crates/notihub-ui/src/widgets/common.rs:642-679`；对照 `crates/notihub-daemon/src/adapter.rs:362-410`。
- 触发：daemon 未下发 buttons/解析失败，UI 回退 `parse_config_buttons` 解析配置。
- 实际：order 默认 `i32::MAX`（daemon 100）、span 默认 0（daemon 1）、空组不跳过（daemon 跳过）、仅 Command 时 id 为 `name:command`（daemon `name`）、toggle 前缀判断为 `starts_with("toggle-")`（daemon 仅 4 个精确值），tooltip 默认亦不同。
- 期望：回退解析与 daemon adapter 完全一致。
- 建议：提取共享解析逻辑到 core，两端复用。
- 测试覆盖：无回退解析对比测试。

**29. Portal 路径 title/body 未按协议上限裁剪**
- 位置：`crates/notihub-daemon/src/dbus_portal.rs:305-313`；`portal_relay.rs:314-320`；对照 `wire.rs:14-16、262-269`。
- 触发：portal 客户端发送超过 `MAX_SUMMARY=1024` / `MAX_BODY=64*1024` 的文本。
- 实际：直连/relay 路径未裁剪，与经 wire 的通知语义不一致，可能造成内存/界面异常。
- 期望：所有入口统一按协议上限裁剪或拒绝。
- 建议：在 portal 构造通知处复用 wire 的裁剪函数。
- 测试覆盖：无超长 portal 文本测试。

**30. set_hovered 在锁外读旧值再写，并发时 hovered 残留旧 id**
- 位置：`crates/notihub-daemon/src/handle.rs:1331-1349`。
- 触发：并发 `SetHovered` 与通知增删/切换同时发生。
- 实际：两次锁外读取旧 hovered 后修改写入，交错时 `model.hovered` 可残留已移除的旧 id。
- 期望：在持锁状态下完成读-改-写，并按 live id 清理。
- 建议：合并到一次 `mutate` 闭包，统一校验 live 行。
- 测试覆盖：无并发 hover 测试。

**31. setup undo 会停掉 setup 前已在运行的服务**
- 位置：`crates/notihub-core/src/setup.rs:1245-1344、1330-1333、1512-1518`。
- 触发：`notihub.service` 已 active 但未 enabled（手动启动/D-Bus 激活），setup 执行 `enable --now`，之后 `--undo`。
- 实际：undo 执行 `systemctl disable --now`，把 setup 前原本运行的服务停掉；`ServiceEnabled` 未记录 `was_active`。
- 期望：记录 setup 前是否 active，undo 只停 setup 启动的服务或恢复原状态。
- 建议：`ServiceEnabled` 增加 `was_active`，undo 用 `disable` 并按记录决定是否 `start`。
- 测试覆盖：未覆盖 active-but-not-enabled 场景。

**32. edit-theme 目标路径可逃出用户主题目录**
- 位置：`crates/notihub-cli/src/ctl.rs:1055-1057、1071-1094`；`crates/notihub-core/src/theme.rs:1717-1727`。
- 触发：`Appearance/ThemeFile` 为绝对路径或含 `../`（`notihubctl theme-file` 或导入的 notihubrc 设置），随后执行 `edit-theme`。
- 实际：`dest.join(format!("{cur}.json"))` 遇绝对路径直接替换，`../` 可上跳；会复制/编辑目标目录外任意 `.json` 并把该路径写回 ThemeFile。
- 期望：`ThemeFile` 仅允许单段主题名，目标必须位于用户主题目录内。
- 建议：校验不含 `/`、`\` 且非 `.`/`..`，规范化后检查前缀；设置 `theme-file` 时同样校验。
- 测试覆盖：无 `edit-theme`/`theme-file` 路径测试。

**33. DismissCentreHint 直接发 EditConfig，绕过 save_config 检查**
- 位置：`crates/notihub-ui/src/app.rs:744-751`，对照 `607-633`。
- 触发：用户关闭中心提示，界面发出 `DismissCentreHint`。
- 实际：直接发 `EditConfig`，绕过 `save_config` 的 writable 检查、dirty/pending_save 与错误处理；只读配置下可能产生无效请求或状态不一致。
- 期望：统一走 `save_config` 路径或等价校验。
- 建议：事件处理复用 `save_config`。
- 测试覆盖：无 `app.rs` 测试。

**34. UI 对 __font__ 脏标记无条件清除**
- 位置：`crates/notihub-ui/src/app.rs:393-395`，对照 `390-392` 的 `__style__`。
- 触发：保存/刷新配置后，字体草稿已存在，但实际生效字体值未变化。
- 实际：`__font__` 脏标记被无条件清除，而 `__style__` 会按生效值核对；可能把尚未生效的本地字体修改标记为已保存。
- 期望：与 `__style__` 一致，按实际生效值决定是否保留脏标记。
- 建议：比较生效字体快照后再清除 dirty。
- 测试覆盖：无 `app.rs` 测试。

**35. tray start_at 的 request_name 失败路径未清理连接，形成引用环**
- 位置：`crates/notihub-extras/src/tray.rs:790-815、875-887`。
- 触发：`start_at` 中 `request_name` 失败直接返回 Err。
- 实际：`inner.conn` 与 object server 持有的 `Arc<TrayInner>` 形成引用环，连接不释放。
- 期望：失败路径主动清理连接/服务器并打破环。
- 建议：错误分支显式 drop/关闭连接，成员中使用 `Weak` 打破环。
- 测试覆盖：无故障注入测试。

**36. tray 多个 setter 的信号各自 spawn，顺序无保证**
- 位置：`crates/notihub-extras/src/tray.rs:355-390`。
- 触发：连续调用多个属性 setter，各自在 runtime 内 `handle.spawn` 发送 D-Bus 信号。
- 实际：并发 spawn 无法保证信号顺序，与注释“保序”矛盾，属性更新可能乱序被对端观察到。
- 期望：串行发送或保证同一对象的信号顺序。
- 建议：使用单一有序任务队列或 `block_on` 顺序执行。
- 测试覆盖：无并发 setter 顺序测试。

**37. 亮度/机器信息解析用 `?`，首个坏行终止整个回退链**
- 位置：`crates/notihub-system/src/brightness.rs:26`（`parse_machine_info`）、`39-42`（`sysfs_backlight`）。
- 触发：机器信息首个匹配行格式异常，或首个 backlight 设备不可读。
- 实际：循环内 `?` 直接返回错误，后续有效行/设备不再尝试，整个回退链失败。
- 期望：跳过坏条目继续尝试后续候选，全部失败才报错。
- 建议：循环内用 `continue`/`ok()` 过滤。
- 测试覆盖：无混合有效/无效条目测试。

**38. EDITOR/VISUAL 带参数时 edit-theme 无法启动编辑器**
- 位置：`crates/notihub-cli/src/ctl.rs:1096-1107`；`crates/notihub-cli/src/runner.rs:72-75`。
- 触发：设置 `EDITOR="code --wait"` 或 `VISUAL="code --wait"` 后执行 `notihubctl edit-theme`。
- 实际：整个字符串被当成可执行文件名，`Command::new(program)` 不拆参数，返回 ENOENT。
- 期望：支持带参数命令行，或明确只接受可执行文件路径并给出提示。
- 建议：用 shell-words 拆分后再 `Command::args`，避免直接 `sh -c` 注入。
- 测试覆盖：无。

**39. accent 校验接受非法长度，CLI 成功但主题层忽略**
- 位置：`crates/notihub-cli/src/ctl.rs:602-609`；`crates/notihub-core/src/theme.rs:2032-2041`。
- 触发：`notihubctl accent '#12345'`、`'#1234567'` 等。
- 实际：CLI 仅要求 `#` 开头、`len>=4`、其余为 hex，会写入配置并打印成功；`parse_accent_override` 仅接受 3 或 6 位 hex，UI 回退默认色，配置与实际显示不一致。
- 期望：只接受 `#rgb`（len 4）或 `#rrggbb`（len 7）。
- 建议：校验 `matches!(v.len(), 4 | 7)` 且 hex 合法。
- 测试覆盖：`ctl.rs:2298-2301` 仅测 `blue` 拒绝与 `#ff8800` 接受。

## 三、未覆盖范围

- 审查阶段未启动 daemon/GUI，未做真实 D-Bus 会话、锁屏、通知 portal、MPRIS、systemd、tray、编辑器启动等运行时集成验证；上述结论均基于源码与测试日志。修复后已做本机安装、服务重启与在线通知验证（见验证记录），其余运行时集成仍未覆盖。
- 未审查 `docs/`、`packaging/`、`themes/`、`vendor/`、`prototype/`、`build/`、`build-local/`、`.mnemon/` 及 CI 配置；旧 C++/QML 问题不重复列出。
- `crates/notihub-core/src/osd.rs` 仅 1 行占位，未做实质审查。
- 未逐行通读测试文件全部约 4,300 行；测试覆盖判断依据用例名与针对性片段核对；未运行单独的 per-crate 测试或覆盖率工具。
- 低置信/低影响观察未列入问题清单：`apps.rs:435-457` 未按 Desktop Entry 规范反转义且忽略 `Name[locale]`；`scan_desktop_dirs_checked`（490-541）不扫描子目录；`markup.rs:155-164` 引号属性内 `>` 可能提前截断标签；`font.rs/theme.rs` 原子写 rename 后未 fsync 父目录；`setup.rs:1372` 附近 undo 后备份文件未清理。

## 四、修复状态

全部 39 条已按建议修复并补齐回归测试，修复与测试位于提交 `a705e2c`。下表测试名可在 `crates/` 下直接检索。

| 编号 | 修复摘要 | 回归测试 |
|---|---|---|
| 1 | 读取失败记录 `user/system_load_error` 并保留旧配置，`edit/commit` 拒绝写入 | `config_load_error_keeps_previous_values_and_refuses_edits` |
| 2 | 锁屏清理 waiting 中 Hide 项，晋升前检查锁屏与隐私策略 | `lock_screen_does_not_promote_queued_hide_notification` |
| 3 | `copy_tree` 拒绝符号链接/非普通文件并限深 32；导入前校验 tar 路径与条目类型 | `copy_tree_skips_symlinks_and_limits_depth`、`archive_listing_rejects_traversal_and_links`、`import_rejects_archives_with_links_or_traversal` |
| 4 | `SetupFs::write_atomic` 临时文件 + `sync_all` + `rename`，失败保留旧状态 | `setup_state_write_failure_keeps_existing_state_file` |
| 5 | 锁屏中热更新默认隐私值重新清理 Hide 通知 | `hot_reloading_lock_privacy_hides_unset_notifications_while_locked` |
| 6 | relay 校验信号 sender 为 `org.freedesktop.Notifications` 当前 owner | `portal_relay_rejects_forged_fdo_signals_and_tracks_owner` |
| 7 | 查询失败保留上次观测状态并限频告警 | `watcher_failures_keep_last_observed_state`、`watcher_unavailable_at_start_keeps_false_and_recovers` |
| 8 | fd 读取移出全局锁，阻塞线程池 + 超时，支持不可 seek 流 | `portal_direct_reads_non_seekable_pipe_and_rewinds_file_fd_icons`、`portal_relay_reads_pipe_fd_icon_into_image_data_hint`、`portal_direct_blocking_fd_does_not_stall_daemon`、`read_fd_blocking_*`、`read_fd_async_reads_variant_descriptor` |
| 9 | replace 提前返回分支先关闭旧通知并同步 portal/协议关闭 | `replace_with_snooze_closes_previous_notification`、`replace_with_empty_text_closes_previous_and_forgets_portal` |
| 10 | dismissed job 收到 Ended 时仍调用 `remove_job` 清理 UiJob | `dismissed_job_ended_removes_ui_job_without_presenting`、`shown_job_ended_presents_final_card_and_removes_ui_job` |
| 11 | `disable_unit`/`disable_autostart`/`service_step` 记录失败时回滚副作用 | `setup_state_write_failure_rolls_back_every_step` |
| 12 | 用 `access(2)` 与父目录写探测判断可写性，返回明确只读错误 | `config_writability_checks_directory_and_permissions`、`themeconfig_style_rejects_file_in_non_writable_directory` |
| 13 | 原子写临时文件 0600，rename 前保留目标已有权限 | `history_and_snooze_saves_preserve_permissions_and_create_private` |
| 14 | `copy_one` 同目录临时文件 + 设置权限 + `sync_all` + 原子安装，不覆盖并发目标 | `copy_one_stages_atomically_and_never_overwrites_a_concurrent_writer` |
| 15 | 保存失败回滚内存并记录告警，返回原状态 | `snooze_mutations_roll_back_when_saving_fails` |
| 16 | 卡片降级离开 displayed 时清理 hovered，重新晋升后可正常过期 | `demoted_hovered_card_clears_hover_and_expires_after_repromotion` |
| 17 | 非 live id 拒绝 action/reply/activate，不发出外部信号 | `closed_ids_do_not_emit_actions_replies_or_activation_tokens` |
| 18 | 配置修订按字段清理已保存草稿，保留未保存与冲突草稿 | `config_revision_change_keeps_unsaved_draft`、`config_change_retires_only_matching_saved_drafts`、`config_conflict_keeps_local_draft` |
| 19 | MPRIS 区分 Player/NoPlayers/Unavailable，无播放器清空状态，每轮只 poll 一次 | `mpris_poll_clears_state_when_all_players_exit`、`mpris_poll_keeps_state_on_bus_failure`、`mpris_poll_updates_state_and_polls_once_per_tick` |
| 20 | 弹窗高度估算计入默认动作按钮 | `estimate_popup_height_counts_default_action` |
| 21 | ConfigOpen 按入口 `app.is_some()` 选初始分类并加载 apps | `config_open_from_app_uses_apps_category`、`config_open_from_centre_ignores_history_filter` |
| 22 | SoundGate 提供 `set_settings`/`set_quiet_ms`，热更新重建 BurstGate | `sound_gate_hot_reload_applies_volume_quiet_ms` |
| 23 | focus-set 全量校验后单次提交；rule-set 白名单与值校验 | `focus_set_is_atomic_and_rule_set_validates` |
| 24 | Harness/CtlEnv 注入临时 system 配置路径，隔离宿主 `/etc/xdg/notihubrc` | `status_does_not_require_daemon_and_shows_defaults`（宿主存在系统配置时通过） |
| 25 | `Rule app-*` 缺 appname 回退组名后缀并按字面转义 | `rule_app_group_without_appname_matches_literal_suffix` |
| 26 | immediate 搜索同文本仍清除待处理定时器并应用搜索 | `history_set_search_immediate_and_direct_apply_stop_timer` |
| 27 | `timer_wanted` 计入 closing 行 | `timer_wanted_true_while_closing_row_waits_for_exit` |
| 28 | UI 回退按钮解析对齐 daemon adapter 的 id/order/span/toggle/tooltip 语义 | `config_button_fallback_defaults_skip_and_clamp`、`config_button_fallback_toggle_only_known_actions` |
| 29 | portal 直连/relay title 与 body 按协议上限裁剪 | `portal_relay_clips_oversized_title_and_body`、`portal_direct_clips_oversized_title_and_body` |
| 30 | `set_hovered` 合并为单次 mutate 并只保留 live id | `set_hovered_pauses_live_card_and_drops_non_live_ids` |
| 31 | `ServiceEnabled` 记录 `was_active`，undo 用 `disable` 不 `--now` | `undo_disables_service_without_stopping_when_it_was_already_active` |
| 32 | ThemeFile 仅接受单段主题名，拒绝绝对路径、`..` 与 symlink 逃逸 | `theme_file_and_edit_theme_reject_path_escape`、`themeconfig_themefile_cannot_escape_theme_directories` |
| 33 | DismissCentreHint 统一走 `save_config` 检查与错误处理 | `dismiss_centre_hint_respects_read_only_config`、`dismiss_centre_hint_saves_through_config_path` |
| 34 | `__font__` 仅在生效字体与草稿匹配时清除脏标记 | `font_dirty_clears_only_when_effective_font_matches` |
| 35 | tray 启动失败与 drop 时释放总线连接，打破引用环 | `request_name_failure_releases_the_bus_connection`、`service_drop_releases_name_and_connection` |
| 36 | tray setter 信号经单线程 FIFO 队列有序发送 | `setter_signals_are_emitted_in_call_order`、`setters_do_not_block_on_the_signal_worker` |
| 37 | 机器信息与 backlight 解析跳过坏条目继续回退链 | `machine_info_skips_malformed_lines_until_valid_entry`、`sysfs_backlight_skips_unreadable_and_invalid_devices` |
| 38 | 编辑器命令按引号规则拆分参数且不经过 shell | `edit_theme_copies_and_runs_editor_with_arguments`、`splits_editor_commands_without_a_shell`、`rejects_unterminated_quotes_and_trailing_backslash` |
| 39 | accent 仅接受 `#rgb`（长度 4）或 `#rrggbb`（长度 7） | `accent_accepts_only_rgb_or_rrggbb_hex` |

## 验证记录

| 命令 | 结果 | EXIT |
|---|---|---|
| `git rev-parse --abbrev-ref HEAD` | `feat/code-review-2027-01-01` | 0 |
| `git rev-parse HEAD` | `cbdc3202e42722d8328f940c77f0ce9b36df477e` | 0 |
| `git status --porcelain`（审查前） | 输出为空，工作区干净 | 0 |
| `cargo test --locked --workspace` | 唯一失败 `ctl::tests::status_does_not_require_daemon_and_shows_defaults` | 101 |
| `cargo test --locked --workspace --no-fail-fast` | 27 个 `test result`，400 passed / 1 failed / 0 ignored | 101 |
| `grep -c '^test result:' /tmp/notihub-test-nff.log` | `27` | 0 |
| `git diff --stat` / `git diff --cached --stat` | 输出为空，已跟踪文件零改动 | 0 |
| `cargo test --locked --workspace`（修复后） | 28 个 `test result`，466 passed / 0 failed / 0 ignored | 0 |
| `cargo test --locked --workspace --no-fail-fast`（修复后） | 28 个 `test result`，466 passed / 0 failed / 0 ignored | 0 |
| `git diff --check`（修复后） | 无输出 | 0 |
| `packaging/build-deb.sh`；宿主 `dpkg -i dist/notihub_1.0.0_amd64.deb`；`systemctl --user restart notihub.service` | 构建、覆盖安装成功；服务 `active`（PID 1599661），二进制哈希与 release 构建一致；`notify-send` 通知被接收并写入历史 | 0 |
| `git commit` / `git push -u origin feat/code-review-2027-01-01` | 提交 `a705e2c`（35 文件），远程分支 HEAD 与本地一致 | 0 |

审查阶段已跟踪文件零改动；修复提交 `a705e2c` 包含 33 个源码/测试文件的修改、新增 `crates/notihub-daemon/tests/watchers.rs` 并新增本报告，已推送至 `origin/feat/code-review-2027-01-01`。本次报告更新另行提交并推送。
