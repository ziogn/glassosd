# notiHub 1.0.0 只读代码审查报告

- 审查日期：2027-01-02
- 仓库：`/home/ziogn/vsprojects/glassosd`
- 分支：`feat/code-review-2027-01-02`，审查基线 HEAD `b7ad910020cd9a842c139cbc2a00ff31a86b9afb`（`main`）
- 范围：`crates/` 下 6 个 crate（core、daemon、ui、extras、system、cli）的 `src/` 与测试
- 方式：只读；6 个只读子代理并行审查，主代理回读源码片段复核关键结论
- 状态：47 条问题已在 `fix/code-review-2027-01-02` 提交 `0ef3658` 修复并补回归测试，详见「四、修复状态」

## 一、当前代码情况

- 审查基线工作区：`git status --porcelain` 输出为空（EXIT 0）；工作区干净，审查后新增本报告。
- 规模：workspace 6 个 crate（`notihub-core`、`notihub-daemon`、`notihub-ui`、`notihub-extras`、`notihub-system`、`notihub-cli`），版本 `1.0.0`，`rust-version = "1.88"`；`crates/` 下 84 个 `.rs` 文件，共 50,927 行（含测试）。
- 构建/测试实际状态：`cargo test --workspace` → EXIT 0；28 个 `test result`，483 passed / 0 failed / 0 ignored，日志 `/tmp/review/cargo-test.log`。
- 审查阶段全程只读：未修改源码、测试、配置或 CI，未执行 `cargo fmt`，未启动 daemon/GUI；未运行真实 D-Bus/portal 会话。

## 二、问题清单

> 按严重度降序；共 47 条。每条「测试覆盖」指现有测试是否覆盖该触发路径。

### 高

**1. `import` 备份失败被静默忽略，继续覆盖现有数据**
- 位置：`crates/notihub-cli/src/ctl.rs:1882-1884、1891-1926`
- 触发：`notihubctl import <archive>` 时 `export_to(&backup, false)` 失败（备份目录不可写、磁盘满等）。
- 实际：`if self.export_to(...).is_ok()` 无失败分支，继续用归档覆盖 notihubrc/themes/history/snoozed 并打印导入成功；原数据无可用备份。
- 期望：备份失败立即中止导入，保留原数据并报错。
- 建议：备份失败直接返回错误；把备份与覆盖放入事务或失败回滚。
- 测试覆盖：无备份失败用例；`ctl.rs:2832-2846` 仅测正常导出与缺文件，2742-2768 测恶意归档。

**2. `import` 覆盖非原子且丢失 0600 权限**
- 位置：`crates/notihub-cli/src/ctl.rs:1897、1923`（对比 `crates/notihub-core/src/history.rs:187-217`）
- 触发：导入覆盖 notihubrc、history/snoozed，目标已存在或写入中途失败。
- 实际：`fs::copy` 直接截断覆盖而非临时文件 + rename，中断留下半文件；源文件权限（如 0644）覆盖目标 0600，且备份 `with_history=false` 不含 history/snoozed。
- 期望：经临时文件 + rename 原子写入并固定 0600，失败保留旧文件。
- 建议：复用 `write_atomic`，导入前校验/设置权限。
- 测试覆盖：无原子性或权限用例。

**3. portals.conf 把 `;` 当注释分隔符，多后端配置被截断**
- 位置：`crates/notihub-core/src/migration.rs:617-621`、`crates/notihub-core/src/setup.rs:952-955、1015-1023`
- 触发：portals.conf 值含多个后端（如 `gtk;notihub`、`notihub;glassosd`）时执行迁移检测或设置向导已配置判断。
- 实际：`value.split(['#',';'])` 把 `;` 后内容当注释丢弃，只解析首个后端；`gtk;glassosd` 漏判旧配置，`notihub;glassosd` 被判为已配置而跳过；`tst_migration.rs:472-479、870` 固化了错误语义。
- 期望：仅 `#` 起注释（规范），`;` 是后端分隔符并保留/解析全部条目。
- 建议：只按 `#` 截断，再按 `;` 遍历后端；同步修正测试。
- 测试覆盖：现有测试编码错误行为，无多后端正确性用例。

**4. DND/锁屏下任务通知 250ms 重试风暴，且失败终态可能丢失**
- 位置：`crates/notihub-daemon/src/jobs.rs:642-649、743-755`、`crates/notihub-daemon/src/handle.rs:669-683`、`crates/notihub-core/src/model.rs:503-529`
- 触发：任务通知时 DND 开启、锁屏或 busy；`SHOW_AFTER_MS=700`，每 250ms 重试 flush。
- 实际：present 发现不 live 标脏后，每次以 id=0 重提，分配新 id、在全局锁内扫描 desktop entry；model 拒绝并 Close（Expired），向总线/UI 发 Closed、revision 递增，直到任务结束；`Ended code!=0` 的最终失败通知同样被拒后 `remove_job`，错误卡片丢失。
- 期望：静默/锁屏期间只保留待显示状态，不重复分配/关闭/扫描；终态发布前不应删除任务。
- 建议：静默期暂停重试或延后；终态未成功发布时保留任务；复用 id、desktop 查询移出锁。
- 测试覆盖：无 quiet/DND 重试用例；`jobs.rs:969/1004` 仅覆盖 dismissed/shown 的 Ended。

**5. 全局状态锁内执行阻塞文件 IO 与进程 fork**
- 位置：`crates/notihub-daemon/src/daemon.rs:84-85`；`handle.rs:740-816、661-681、1476-1506、890-906、1531-1554、1071-1077`；`state.rs:247-275`
- 触发：tick 到期保存历史、投递通知查 desktop entry、激活历史（find_desktop_file + spawn gio）、set_dnd_enabled/set_config_value 写配置、reload。
- 实际：tokio 仅 2 个 worker，以上路径均持全局状态锁同步 `read_dir`/读文件/写文件/`Command::spawn`/fork；慢盘或 fork 会拖住所有 D-Bus 通知处理与快照读取。
- 期望：锁内不做阻塞 IO/spawn；IO 放锁外，结果回锁内提交，或用专用阻塞线程。
- 建议：锁内取快照、解锁执行 IO、重新加锁校验 revision 提交；desktop 查询缓存或移出锁；配置写异步化。
- 测试覆盖：无锁持有时间或并发回归测试。

**6. 锁屏 Hide 通知在关闭淡出期仍明文显示**
- 位置：`crates/notihub-core/src/model.rs:905-918、703-717、332-359`；`crates/notihub-daemon/src/handle.rs:219-260`；`crates/notihub-ui/src/views/popup.rs:305-425`
- 触发：锁屏隐私为 `Hide` 的通知已显示且 `exit_ms>0`，锁屏或热更新默认隐私为 Hide 触发关闭。
- 实际：`close_id`/隐藏清理只置 closing 不脱敏；snapshot 仍输出 closing 行并用 `visible_summary/body`（只对 HideContent 脱敏）；UI 对 closing 仅将透明度降到 0.55，仍渲染标题正文。
- 期望：Hide/锁屏时立即从快照移除或清空内容，不等淡出结束。
- 建议：关闭时清空 closing 行内容或直接删除；snapshot 对 closing 行按当前隐私重新脱敏；UI 不渲染不可见行文字。
- 测试覆盖：`tst_model.rs:848-911` 只查 tick 后 Closed/清空，未断言 closing 期间 `visible_*`；648-694、914-952 用 `exit_ms=0`。

### 中

**7. fonts.json 写入不检查只读权限**
- 位置：`crates/notihub-core/src/font.rs:410-459、614-655`
- 触发：fonts.json 为 0444 或不可写，修改字体配置。
- 实际：`write_candidate`/`write_atomic` 无只读检查，0444 文件被 rename 替换，且无读回校验；与 `config.rs:498-503`、`theme.rs` 只读拒绝不一致。
- 期望：只读时显式报错且不替换；写后可解析校验。
- 建议：写前检查只读；写后 load 校验。
- 测试覆盖：无只读 fonts.json 用例。

**8. fonts.json 损坏后被空对象覆盖**
- 位置：`crates/notihub-core/src/font.rs:573-583、614-616、644-654`；`crates/notihub-daemon/src/adapter.rs:734-776`
- 触发：fonts.json 非法 JSON 或读取失败后调用写入/`clear_error`。
- 实际：`raw=None` 且保留 error，`write_candidate` 用 `raw.clone().unwrap_or_default()` 从空对象写回；`clear_error` 清错并返回 true，损坏内容被覆盖。
- 期望：解析失败拒绝写入并保留原文件，仅明确 Reset 才重建。
- 建议：`raw=None` 时写路径返回错误；Reset 走单独入口。
- 测试覆盖：`tst_golden.rs:1053-1064` 仅测读错误。

**9. setup 的 portal 步骤忽略 systemctl restart 失败**
- 位置：`crates/notihub-core/src/setup.rs:1147-1154`（对比 1424-1443）
- 触发：`notihub-notify-config setup` 时重启 notihub/portal 服务失败。
- 实际：三次 `let _ = runner.run(...)`（restart notihub、sleep、restart portal）忽略返回值，仍报 Changed「Portal notifications now route to notiHub」。
- 期望：restart 失败标 Failed 并给出可重试提示，不谎报成功。
- 建议：检查退出码/错误，失败写入 `report.step` Failed。
- 测试覆盖：`tst_migration.rs:559-565` 仅正常路径。

**10. setup --undo 无条件覆盖/删除用户修改**
- 位置：`crates/notihub-core/src/setup.rs:1574-1623、1781-1803`
- 触发：setup 修改文件后用户又手动编辑该文件，再执行 `--undo`。
- 实际：`undo_file_change` 直接写回 original 或删除文件，不比较当前内容；用户新编辑被覆盖/删除，仍报 Restored。
- 期望：当前内容与 setup 写入不一致时拒绝并提示冲突。
- 建议：记录写入后 hash/内容，undo 前比对；不一致则报错不写。
- 测试覆盖：`tst_migration.rs:593-642` 仅正常 undo。

**11. snooze 保存失败被静默忽略**
- 位置：`crates/notihub-daemon/src/handle.rs:690-704、578-587、1317-1332`；`crates/notihub-core/src/snooze.rs:281-297`
- 触发：snooze 时 snoozed.json 写失败（磁盘满/权限）。
- 实际：`snooze_at` 失败回滚内存并 warn、返回原时间，但调用方忽略返回值，仍发 SnoozeChanged 并关闭通知；提醒丢失，UI 显示成功。
- 期望：保存失败上报错误，不关闭通知、不改 UI 状态。
- 建议：传播 `Result` 到 events/DBus 回复；失败保留通知。
- 测试覆盖：无保存失败用例。

**12. run_monitor 断流后永久退出，无日志/重连**
- 位置：`crates/notihub-daemon/src/jobs.rs:791-803、805-817、818-855、773-778`
- 触发：D-Bus connect 失败、BecomeMonitor 被拒、事件流 Err/结束、广播 Closed。
- 实际：仅 info 或静默后 return/break，任务不在 `Shared.loop_tasks`，永不重启；任务完成通知从此全部丢失。
- 期望：连接/流错误有限退避重连并记录日志，随 daemon 关闭退出。
- 建议：外层重连循环，保存 join handle 到 loop_tasks。
- 测试覆盖：无断流/重连用例。

**13. watchers 的 NameOwnerChanged 监听永久失败**
- 位置：`crates/notihub-daemon/src/watchers.rs:160-199`、`handle.rs:878-886`
- 触发：AddMatch/for_match_rule 失败或事件流结束；服务退出总线。
- 实际：失败 warn 后 return，流结束无重试/日志；`service_left_bus` 不清 inhibit，残留 inhibitor 使 inhibited 永久为 true。
- 期望：监听失败重试；无法监听时清理/降级 inhibitor 状态并提示。
- 建议：重连循环；断流时复位 inhibition 并告警。
- 测试覆盖：`watchers.rs:81/130` 仅 query 失败恢复。

**14. run_monitor 忽略 broadcast Lagged**
- 位置：`crates/notihub-daemon/src/jobs.rs:824-852、642-643`；`daemon.rs:262`；`state.rs:352-356`
- 触发：事件突发超过 events_tx 容量 256，订阅者收到 Lagged。
- 实际：`Err(Lagged(_)) => {}` 直接丢弃；已 dismiss/完成的任务可能被后续 SnapshotChanged/present 复活；present 后重新加锁 `is_live` 存在 TOCTOU。
- 期望：Lagged 后全量对账权威状态，清理已结束任务。
- 建议：记录 lag 后 reconcile；present 在锁内完成状态确认。
- 测试覆盖：无 lag 用例。

**15. control_toggle_dnd 跨两把锁，丢失更新**
- 位置：`crates/notihub-daemon/src/handle.rs:1060-1065`；`crates/notihub-daemon/src/dbus_control.rs:44-46`
- 触发：并发 ToggleDND 与 SetDoNotDisturb/另一次 Toggle。
- 实际：先加锁读 do_not_disturb，释放后再 `set_dnd_enabled` 重新加锁写入；交错时两次翻转只生效一次或覆盖显式 Set。
- 期望：读改性在同一锁内原子完成。
- 建议：放进单次 mutate 闭包。
- 测试覆盖：无并发用例。

**16. portal relay 信号订阅异步启动，失败不重试/不降级**
- 位置：`crates/notihub-daemon/src/daemon.rs:366-376`；`crates/notihub-daemon/src/portal_relay.rs:568-594`
- 触发：`portal_direct=false` 启动；首个 AddNotification 早于 AddMatch 完成，或 AddMatch 失败。
- 实际：仅 `rt.spawn` 订阅任务，setup 立即获取 PORTAL_SERVICE 并 mark_ready；注释声称就绪前已订阅。首个通知前的 ActionInvoked/Closed 可丢；AddMatch 失败仅打日志，名字仍持有，relay 永久失聪且无 UI 提示。
- 期望：等订阅成功后再就绪/拿名；失败降级 direct 或重试并告警。
- 建议：启动顺序 await 订阅；失败重试或退出注册。
- 测试覆盖：`tests/portal.rs:406-445/493-580` 无顺序与 AddMatch 失败用例。

**17. 优雅关闭未 flush 1.5s 防抖历史**
- 位置：`crates/notihub-daemon/src/daemon.rs:101-104、142-147`；`state.rs:374-376`；`handle.rs:755`；`crates/notihub-core/src/history.rs:698-733`
- 触发：通知写入后 1.5s 内 daemon 退出（`SAVE_DEBOUNCE_MS=1500`）。
- 实际：shutdown 只置 shutdown_flag，tick 退出前未调用 `save_pending`；`rt.shutdown_timeout` 取消任务，最近历史丢失。
- 期望：关闭流程同步 flush 待保存历史。
- 建议：shutdown/退出 tick 中显式 `save_pending` 并等待完成。
- 测试覆盖：无关闭落盘用例。

**18. relay 丢弃 sound 与 persistent 语义**
- 位置：`crates/notihub-daemon/src/portal_relay.rs:272-398、420-429`（对比 `dbus_portal.rs:353-377`）
- 触发：经 portal relay 发送含 `sound='silent'`/sound fd、persistent 或 tray 的通知。
- 实际：timeout 固定 -1；仅预读 icon fd，忽略 sound fd 与 silent 标志；persistent/tray 未映射 timeout=0。
- 期望：与 direct 路径一致处理声音抑制/提示音 fd 与 persistent 超时。
- 建议：relay 复用 direct 的解析与提示逻辑。
- 测试覆盖：`portal.rs:152` 仅 direct 路径 silent，无 relay 用例。

**19. 应用管理页缺系统服务，切换分类重置已刷新服务**
- 位置：`crates/notihub-ui/src/app.rs:1163-1175、688-696`；`backend.rs:42-60`；`crates/notihub-daemon/src/adapter.rs:243-255`；`views/config.rs:1167-1172、1204-1216、1269-1286`
- 触发：打开设置或从通知中心齿轮跳转某服务；切换分类。
- 实际：ConfigOpen/ConfigCategory(7) 同步路径只加载 `.desktop` 的 `apps()`，services 未加载；daemon adapter 用默认空列表不注入。跳转 service_id 找不到退回列表；仅 Refresh 时异步加载 apps()+services()，再切分类又重置。
- 期望：进入页面/切换分类即加载 apps+services，跳转能定位服务。
- 建议：分类切换触发异步加载并保留结果；adapter 注入真实 services。
- 测试覆盖：1640-1656 只断言 apps 为空，1773-1809 只测过期刷新。

**20. 应用详情 `__app__` 草稿保存后不清除，后续覆盖新值**
- 位置：`crates/notihub-ui/src/views/config.rs:1314-1338`；`app.rs:650-663、484-500、923-1002`
- 触发：编辑应用配置保存后，配置被外部/CLI 修改，再打开同一详情点保存。
- 实际：`ConfigDraft` 写入 `("__app__", key)` 后未清 dirty/drafts；`effective_value` 对 `__app__` 返回空串，草稿永不匹配；后续保存优先用旧草稿，把旧值覆盖到新状态；保存失败也不回退。
- 期望：保存成功/失败后正确清理或回退草稿，以最新配置为准。
- 建议：save_app_setting 成功或刷新后清除对应 draft/dirty；effective_value 支持 `__app__`。
- 测试覆盖：`app.rs:1812-1880` 只测校验与命令发送。

**21. 只读配置仍走写路径，且先提示已保存**
- 位置：`crates/notihub-ui/src/app.rs:1184-1192、1209-1239、1259-1265、868-921`
- 触发：配置状态 `writable=false` 时删除配置、保存样式/字体、移除/移动字体回退。
- 实际：这些分支不检查 `snapshot.config.writable`，先置 `config_notice`「设置已保存」再发命令；daemon 拒绝后 UI 已显示成功。
- 期望：只读时禁用/拒绝并提示只读，不先报成功。
- 建议：统一在写入口检查 writable；保存提示延后到确认事件。
- 测试覆盖：仅 `DismissCentreHint`（1674-1687）覆盖只读，无写路径。

**22. import copy_tree 跟随目标已有符号链接**
- 位置：`crates/notihub-cli/src/ctl.rs:1904、1911、2038-2067`
- 触发：导入主题目录，目标 themes 下已有指向外部的符号链接，归档含同名文件/目录。
- 实际：仅跳过源/归档中的符号链接；`create_dir_all`/`fs::copy` 会跟随目标已有链接，把文件写到目标外（旧审查 #3 只修源侧）。
- 期望：目标路径存在符号链接时拒绝或替换链接本身，不越界写入。
- 建议：逐级检查目标组件为真实目录、非链接；使用 `O_NOFOLLOW` 或规范化校验。
- 测试覆盖：2700-2727 只覆盖源符号链接与深度，无目标链接用例。

**23. D-Bus 客户端无调用超时，daemon 无响应即永久挂起**
- 位置：`crates/notihub-cli/src/client.rs:108-121、124-134、238-253`
- 触发：daemon 卡死或总线无响应时调用 notihubctl 任意子命令。
- 实际：`ensure_connected`/`proxy_call` 用 `block_on` 等回复，zbus 默认 `method_timeout` 为 None；`connected` 不复位，无超时错误。
- 期望：设置方法超时，超时返回明确错误并复位连接。
- 建议：`Builder.method_timeout` + 外层 `tokio::time::timeout`；失败重置 connected。
- 测试覆盖：`tests/dbus_mock.rs:214-293` 无超时用例。

**24. rule-set/focus-set 名称未校验，可注入 INI 段/键**
- 位置：`crates/notihub-cli/src/parse.rs:173-177、218-224`；`ctl.rs:444、501`；`crates/notihub-core/src/config.rs:314-324、452-460`
- 触发：`rule-set`/`focus-set` 传入含换行或 `[` 的名称。
- 实际：name 直接取位置参数并拼作 `[Rule {name}]`/`[Focus {name}]`，换行可注入任意段与键；空名也接受。
- 期望：名称非空并限制安全字符，非法报错。
- 建议：统一 `validate_name`，render 前拒绝控制字符/`[]`。
- 测试覆盖：2587-2646 仅测坏 key/value，无名称注入用例。

**25. 音量 OSD 声音定时器忽略 osd_enabled 热更新**
- 位置：`crates/notihub-core/src/sound.rs:342-355、373-383`；`crates/notihub-daemon/src/handle.rs:782-798、609-639`；`state.rs:257-274`
- 触发：音量 OSD 触发后、deadline 到达前，配置热更新为 `osd_enabled=false`。
- 实际：`on_osd_event` 入口检查 osd_enabled，但音量路径只重排 `volume_gate`；`volume_timer_fired` 的 Play 分支不检查 osd_enabled/osd_sound；resources 到期无条件推声音；`apply_settings` 不清 `volume_sound_deadline_ms`。
- 期望：关闭 OSD 后不再播放待定音量提示音。
- 建议：到期时重新检查 osd_enabled/osd_sound；配置更新时清除 deadline。
- 测试覆盖：`sound.rs:763-817` 无 deadline 前禁用的用例。

**26. replace_by_tag 命中 closing 行，复活已关闭通知并重复 Closed**
- 位置：`crates/notihub-core/src/model.rs:580-632`
- 触发：通知处于关闭淡出（closing, `exit_ms>0`）时，同 tag 新通知到达并 replace。
- 实际：遍历 displayed 未排除 closing；命中后替换内容、清 `closing_deadlines`，并 emit `Closed{old.id}`；已关闭通知被复活且产生重复关闭信号。
- 期望：closing 行不参与替换，按新通知插入并复用/关闭旧行。
- 建议：与 `row_of`/`coalesce` 一致跳过 closing。
- 测试覆盖：`tst_model.rs:144` 未含 `exit_ms>0` closing 场景。

### 低

**27. replace_by_id/tag 不继承旧通知 image**
- 位置：`crates/notihub-core/src/model.rs:553-577、580-632`（对比 `history.rs:366-371`）
- 触发：同 id 或同 tag 替换带图片的通知，且新通知无图。
- 实际：仅继承 app_icon，未继承 image，与历史记录不一致。
- 期望：与 history 一致继承 image。
- 建议：替换时合并 image 字段。
- 测试覆盖：`tst_model.rs:122` 仅测 icon。

**28. dismiss_all/hide_for_centre 计数包含 closing 行**
- 位置：`crates/notihub-core/src/model.rs:732-748`
- 触发：存在 `exit_ms>0` 淡出行时调用 dismiss_all/hide_for_centre。
- 实际：收集全部 displayed（含 closing）计入返回数量，`close_id` 对 closing 返回 false，重复调用计数不递减。
- 期望：仅统计实际被关闭的行。
- 建议：过滤 closing 或按 `close_id` 成功数统计。
- 测试覆盖：`tst_model.rs:483` 仅 `exit_ms=0`。

**29. 音量 OSD 声音不共享 min_osd_gap/last_osd**
- 位置：`crates/notihub-core/src/sound.rs:342-354、373-383`；`crates/notihub-daemon/src/handle.rs:792`
- 触发：普通 OSD 刚播放/显示时触发音量 OSD 声音。
- 实际：音量提示音独立计时，只在 Play 后标记，未与普通 OSD 共用节流窗口，可连续/叠加响铃。
- 期望：两类提示音共用节流窗口。
- 建议：统一 OSD 提示调度与 `last_osd` 状态。
- 测试覆盖：`sound.rs:763-817` 无间隔用例。

**30. 历史保存失败清掉防抖定时器且不重试**
- 位置：`crates/notihub-core/src/history.rs:684-696、705-728`
- 触发：防抖到期写盘失败（磁盘满/权限）。
- 实际：`save_inner` 先清 `save_timer_ms`，写盘失败仅 warn/Err；无待重试标记，之后无新变更则数据永久丢失。
- 期望：失败保留 dirty 并退避重试，直到成功或明确报错。
- 建议：写成功后再清 timer，失败保留并限频重试。
- 测试覆盖：`tst_history.rs:1014` 仅检查失败返回，不重试。

**31. 相对 XDG 环境变量被接受**
- 位置：`crates/notihub-core/src/paths.rs:25-37、39-51`
- 触发：XDG_CONFIG_HOME/XDG_RUNTIME_DIR/XDG_DATA_DIRS 设为相对路径。
- 实际：`env_dir`/`runtime_dir_from_env` 仅判空，data_dirs 未过滤相对项；违反 XDG 规范（应忽略相对值回退默认）。
- 期望：仅接受绝对路径，否则回退默认。
- 建议：检查 `is_absolute`，相对值忽略并回退。
- 测试覆盖：无相对路径用例。

**32. setup 原子写不保留既有权限**
- 位置：`crates/notihub-core/src/setup.rs:128-180`（145、172）
- 触发：目标文件已有 0600/0644 权限，经 setup 原子替换写入。
- 实际：临时文件按默认 umask 创建（通常 0644），rename 覆盖后原权限丢失；state 文件同样；内存文件系统测试不检查 mode。
- 期望：替换时保留原权限；新建敏感文件固定 0600。
- 建议：已有文件先取 mode 设给临时文件；敏感文件显式 0600。
- 测试覆盖：现有内存 fs 测试无权限断言。

**33. setup 写失败后残留备份文件**
- 位置：`crates/notihub-core/src/setup.rs:1083-1112、877-898`
- 触发：portal 或 autostart 文件备份成功，随后 `write_new_file` 失败。
- 实际：失败分支直接 return，未删除 backup；状态文件不记录该备份，留下孤儿文件。
- 期望：写失败时清理刚创建的备份（或记录供 undo）。
- 建议：失败回滚删除 backup；成功才提交记录。
- 测试覆盖：无写失败用例。

**34. 主题样式写路径未重新校验目录边界**
- 位置：`crates/notihub-core/src/theme.rs:1853-1854、2041-2069`
- 触发：`style_path` 保存后被替换为符号链接或指向主题目录外，调用 `set_style_value`。
- 实际：保存时固定绝对路径，`set_style_value` 直接 read/write，无 `is_theme_dir_child` 再校验，可读写目录外文件。
- 期望：每次读写前校验仍在主题目录内且不越界。
- 建议：打开前 canonicalize/组件检查；写用原子替换并校验父目录。
- 测试覆盖：无 TOCTOU/越界用例。

**35. restart_daemon_with 只判 spawn 成功**
- 位置：`crates/notihub-core/src/notifyconfig.rs:510-527`
- 触发：调用 `restart_daemon_with` 时 systemctl 立即失败或 child 退出。
- 实际：spawn Ok 即清错返回 true，不检查退出码也不 wait/reap child；当前仓库无调用者。
- 期望：按退出码判定成功并回收子进程。
- 建议：wait/超时并检查 status，记录错误。
- 测试覆盖：无该函数失败用例。

**36. 系统查询在同步路径无超时，可阻塞 daemon**
- 位置：`crates/notihub-system/src/lib.rs:97-139`；`mpris.rs:42-77、199-212`；`crates/notihub-daemon/src/adapter.rs:683-711`
- 触发：wpctl/播放器 D-Bus 卡死时，daemon 调用 set_level/set_muted/media/refresh。
- 实际：刷新同步执行外部命令与 MPRIS 阻塞调用且无超时，拖住 daemon worker 与轮询线程。
- 期望：外部调用带超时，查询异步/缓存，失败降级。
- 建议：子进程超时 kill、D-Bus method_timeout，刷新独立线程限时。
- 测试覆盖：无超时用例。

**37. SystemMonitor 生命周期管理缺陷**
- 位置：`crates/notihub-system/src/lib.rs:56-89、168-172`
- 触发：线程 spawn 失败；重复 start；drop 时线程仍在运行。
- 实际：spawn Err 被 `.ok()` 忽略，静默禁用；重复 start 可产生并发轮询线程；Drop 只置 stop 不 join。
- 期望：start 返回错误/保证单实例；Drop 等待线程退出。
- 建议：保存 JoinHandle，启动前检查存在，Drop 置位后 join。
- 测试覆盖：无生命周期用例。

**38. VERSION 硬编码 1.0.0**
- 位置：`crates/notihub-cli/src/help.rs:6`；`setup_cli.rs:86`；`ctl.rs:271`；`Cargo.toml`
- 触发：版本号升级后未同步常量。
- 实际：`pub const VERSION: &str = "1.0.0"` 写死，与包版本存在漂移风险；`help.rs:190-207`、`setup_cli.rs:272-276` 也断言字面量。
- 期望：单一来源 `env!("CARGO_PKG_VERSION")`。
- 建议：替换常量并更新测试使用同宏。
- 测试覆盖：现有测试固化了字面量。

**39. 合法语言别名在下拉中回退为首项**
- 位置：`crates/notihub-ui/src/views/config.rs:469-486、331-343`；`crates/notihub-core/src/i18n.rs:29-38`
- 触发：配置语言为合法别名（如 `zh-CN`、`zh_cn`）而非规范值。
- 实际：显示标签按原始值查表失败回退 `labels.first`，界面显示 `system · Follow system`，而实际解析按大小写不敏感别名生效。
- 期望：按解析后的规范 locale 匹配标签。
- 建议：先 normalize/parse 再查 labels。
- 测试覆盖：无别名显示用例。

**40. 首个 fn_lock 设备不可读即返回 None**
- 位置：`crates/notihub-extras/src/lock.rs:177-190`
- 触发：存在多个 fn_lock 候选设备，首个存在但读取失败。
- 实际：`if candidate.exists() { return read_bool(...) }` 直接返回 None，不再尝试后续设备，锁定状态误判为未锁定。
- 期望：读取失败继续尝试下一个候选。
- 建议：循环候选取首个成功读取值，全部失败再返回 None。
- 测试覆盖：无多设备用例。

**41. 全局快捷键 D-Bus match 规则无发送者约束**
- 位置：`crates/notihub-extras/src/shortcuts.rs:491-503`（handler 430-490）
- 触发：同用户任意进程向会话总线伪造 `globalShortcutPressed` 信号。
- 实际：AddMatch 仅含 type/interface/member，无 sender 过滤；仅在 handler 过滤 component 字符串，可伪造触发快捷键动作。
- 期望：规则加 `sender=org.kde.kglobalaccel`，并校验消息 sender/路径。
- 建议：AddMatch 增加 sender；handler 检查 `message.sender()` 与接口所有者。
- 测试覆盖：集成测试只测 component 非 notihub，未测伪造 sender。

**42. relay ghost entry 竞态**
- 位置：`crates/notihub-daemon/src/portal_relay.rs:487-520、645-651`
- 触发：NotificationClosed 先于 Notify 回复到达（快速关闭或并发）。
- 实际：Closed 处理 `forget` 时 entry 尚未插入（no-op），随后插入 entry/id 成为幽灵；同 key 下次 AddNotification 复用 replaces_id 指向已关通知。
- 期望：对先到的 Closed 记 tombstone，插入时识别并丢弃/关闭。
- 建议：记录近期 closed id 集合，插入前检查。
- 测试覆盖：无乱序竞态用例。

**43. Notify urgency 由 U64 截断为 i32**
- 位置：`crates/notihub-daemon/src/dbus_notify.rs:57-60`
- 触发：urgency hint 值超出 i32，如 `0x1_0000_0002`。
- 实际：`as_i64` 后 `as i32` 截断低 32 位，`0x1_0000_0002` 变 2（Critical）、`0x1_0000_0000` 变 0（Low），本应越界回退 Normal。
- 期望：仅精确 0/1/2 映射，其他回退 Normal。
- 建议：按 u64 原值 match 0/1/2，其余 Normal。
- 测试覆盖：无越界值用例。

**44. org.notihub.Control 无调用者校验与参数上限**
- 位置：`crates/notihub-daemon/src/dbus_control.rs:18-88`
- 触发：同会话任意客户端调用 DismissAll/SetDoNotDisturb/ShowText/ShowProgress/Search/Reload。
- 实际：不检查调用者身份，同用户进程可清空通知/开关 DND/弹 OSD 文本；图标/文本无长度限制；Reload 在持锁路径触发重载。若有意开放需明确。
- 期望：确认是否只允许受信调用者；至少限制文本/图标长度与频率。
- 建议：校验 sender 或文档化；加长度上限与限频。
- 测试覆盖：无越权/超长参数用例。

**45. migration 测试硬编码版本且依赖全局 logger/env**
- 位置：`crates/notihub-daemon/tests/migration.rs:137、15-23、112-147`
- 触发：版本号变化或测试并行/环境变量共享。
- 实际：硬编码 `1.0.0`/`1.2`；两个场景共改进程环境与全局 logger，第二个场景日志写到第一个的 log_path，相互污染。
- 期望：使用共享 VERSION/规范常量，logger 可注入、环境变量隔离。
- 建议：改用 `notihub_core::VERSION`；测试用独立 logger/env 锁。
- 测试覆盖：该测试自身未隔离。

**46. 样式构建时同步执行 fc-list/fc-match，阻塞 UI 线程**
- 位置：`crates/notihub-ui/src/style.rs:600-605`；`crates/notihub-core/src/font.rs:258-293`
- 触发：未提供字体覆盖（`overrides.installed_fonts/system_font` 为 None）时构建 `UiStyle`（配置加载/热更新）。
- 实际：`font::font_environment()` 同步 spawn `fc-list` 与 `fc-match` 并等待，阻塞 UI 线程，字体/配置变更时可造成卡顿。
- 期望：缓存字体环境并后台刷新。
- 建议：缓存 `FontEnvironment`（按字体目录 mtime/版本失效），异步预取。
- 测试覆盖：无阻塞/性能用例。

**47. history_mark_read 复用面板开关，清除搜索状态**
- 位置：`crates/notihub-daemon/src/handle.rs:1464-1472`；`crates/notihub-core/src/history.rs:843-870`
- 触发：调用公共 API `history_mark_read`（当前仓库内无调用者）。
- 实际：通过先打开再关闭面板实现，close 分支清空 search/applied_search/group_filter/app_settings_visible/临时展开状态，用户搜索过滤被重置。
- 期望：独立标记已读接口，不影响视图状态。
- 建议：直接置已读并保存，不模拟面板开关。
- 测试覆盖：无。

## 三、未覆盖范围

- 未运行真实 D-Bus/portal 会话、systemd 服务、GUI 渲染及真实锁屏/音频/亮度/MPRIS/kglobalaccel 集成；结论基于源码阅读与静态回读，未做运行时复现。
- `crates/notihub-daemon/tests/portal.rs`、`dbus_notify.rs`、`ui.rs` 未逐条重读；`ui/mock.rs` 仅前 144 行，`ui/style.rs` 仅校验/默认值/字体工具，`markup.rs` 部分、`apps.rs:550-969`、`notification.rs` 图片边界未逐行覆盖；`examples/ui_demo.rs` 仅浏览。
- 旧报告 39 条修复未逐条回归验证（按相关调用路径比对，未见明显回归）；未做 fuzz、并发压测、性能基准与依赖 CVE 审计。
- 未审查 `crates/` 之外的打包脚本、桌面文件、CI 配置与文档。

## 四、修复状态

47 条问题已全部在 `fix/code-review-2027-01-02` 分支修复并补充回归测试，源码/测试提交为 `0ef3658`；下表所有「已修复」均指该提交。

| 编号 | 状态 | 修复位置（文件:行） | 回归测试 |
| --- | --- | --- | --- |
| 1 | 已修复 | `crates/notihub-cli/src/ctl.rs:1846-1940`（备份失败直接中止） | `import_backup_failure_aborts_without_overwriting_existing_config` |
| 2 | 已修复 | `crates/notihub-cli/src/ctl.rs:2062`（临时文件+rename，0600） | `import_overwrites_atomically_with_mode_0600` |
| 3 | 已修复 | `crates/notihub-core/src/migration.rs:606-627`、`setup.rs:968-1090` | `legacy_portal_detection_reads_config_without_modifying_it`、`setup_recognizes_notihub_in_multi_backend_portal_config`、`setup_preserves_other_backends_when_adding_notihub` |
| 4 | 已修复 | `crates/notihub-daemon/src/jobs.rs:594-767`（quiet/lock 保留 pending final） | `quiet_retains_final_job_until_dnd_clears` |
| 5 | 已修复 | `crates/notihub-daemon/src/handle.rs:560-886`（锁外 IO、回锁校验 revision） | `stale_config_commit_is_rejected` |
| 6 | 已修复 | `crates/notihub-core/src/model.rs:316-396`、`handle.rs:219`、`popup.rs:36-41` | `locked_closing_cards_follow_privacy_in_snapshot`、`locked_closing_hide_row_text_is_not_rendered` 等 4 条 |
| 7 | 已修复 | `crates/notihub-core/src/font.rs:502-523、726-812` | `font_write_refuses_readonly_and_corrupt_files_without_overwriting`、`post_write_validation_rejects_non_object_json` |
| 8 | 已修复 | `crates/notihub-core/src/font.rs:658-841`、`adapter.rs:674` | `font_write_refuses_readonly_and_corrupt_files_without_overwriting`、`corrupt_fonts_file_is_not_overwritten_and_error_is_kept` |
| 9 | 已修复 | `crates/notihub-core/src/setup.rs:1051-1265`（含失败后重试状态） | `setup_reports_restart_failures_as_failed_steps`、`setup_retries_portal_restart_after_previous_failure` |
| 10 | 已修复 | `crates/notihub-core/src/setup.rs:423-448、1690-1754`（比对 written） | `undo_refuses_to_overwrite_a_file_modified_after_setup` |
| 11 | 已修复 | `crates/notihub-core/src/snooze.rs:281-309`、`handle.rs:734、1518`、`model.rs:833` | `try_snooze_reports_save_failure_and_rolls_back`、`snooze_failure_keeps_notification_open`、`snooze_requested_failure_restores_row_without_duplicates` |
| 12 | 已修复 | `crates/notihub-daemon/src/jobs.rs:829-976`（退避重连、重连对账、纳入 loop_tasks） | `monitor_task_is_tracked_and_reconnects_until_shutdown`、`reconnect_reconcile_drops_jobs_ended_during_gap`、`monitor_backoff_escalates_on_flapping_and_resets_after_stable_session` |
| 13 | 已修复 | `crates/notihub-daemon/src/watchers.rs:160-232`、`handle.rs:1043` | `watcher_backoff_doubles_and_caps`、`watcher_lost_clears_inhibitions` |
| 14 | 已修复 | `crates/notihub-daemon/src/jobs.rs:849-861`、`handle.rs:861` | `reconcile_drops_closed_and_untracked_jobs` |
| 15 | 已修复 | `crates/notihub-daemon/src/handle.rs:1060-1252` | `control_toggle_dnd_is_atomic_under_concurrency` |
| 16 | 已修复 | `crates/notihub-daemon/src/portal_relay.rs:722`、`daemon.rs:375` | `portal_relay_ready_after_signal_subscription` |
| 17 | 已修复 | `crates/notihub-daemon/src/state.rs:415`、`daemon.rs:105` | `shutdown_flushes_pending_history_save` |
| 18 | 已修复 | `crates/notihub-daemon/src/portal_relay.rs:376-390`（复用 direct 解析） | `relay_translate_reuses_direct_sound_and_persistent_hints` |
| 19 | 已修复 | `crates/notihub-ui/src/app.rs:925-937`、`adapter.rs:271` | `apps_category_loads_apps_and_services_and_keeps_refreshed_services`、`services_backend_injects_systemd_units` |
| 20 | 已修复 | `crates/notihub-ui/src/app.rs:510、1040`、`views/config.rs` | `app_drafts_use_effective_values_and_clear_after_saves` |
| 21 | 已修复 | `crates/notihub-ui/src/app.rs:911`（统一 ensure_writable） | `read_only_config_rejects_every_write_entry_without_saved_notice`、`config_success_notice_waits_for_daemon_confirmation`、`style_and_font_notice_waits_for_applied_style` |
| 22 | 已修复 | `crates/notihub-cli/src/ctl.rs:2052-2167`（含祖先逐级校验） | `copy_tree_rejects_existing_target_symlinks_before_writing`、`rejects_symlinked_ancestor_directories_before_writing` |
| 23 | 已修复 | `crates/notihub-cli/src/client.rs:21、112-178、294` | `zbus_client_times_out_and_reconnects_after_a_stalled_call` |
| 24 | 已修复 | `crates/notihub-core/src/config.rs:290`、`crates/notihub-cli/src/parse.rs:116` | `rejects_unsafe_section_names`、`rule_and_focus_names_reject_invalid_characters`、`rule_and_focus_names_are_validated_by_cli` |
| 25 | 已修复 | `crates/notihub-core/src/sound.rs:378`、`handle.rs:919-931`、`state.rs:263-265` | `sound_gate_volume_timer_rechecks_osd_enabled_and_sound`、`apply_loaded_config_clears_volume_sound_deadline` |
| 26 | 已修复 | `crates/notihub-core/src/model.rs:617-670` | `replace_by_tag_skips_closing_rows` |
| 27 | 已修复 | `crates/notihub-core/src/model.rs:584-670` | `replace_by_id_inherits_image_in_displayed_and_waiting`、`replace_by_tag_inherits_image_in_displayed_and_waiting` |
| 28 | 已修复 | `crates/notihub-core/src/model.rs:783-800` | `dismiss_all_and_hide_for_centre_count_only_live_rows` |
| 29 | 已修复 | `crates/notihub-core/src/sound.rs:378-401` | `sound_gate_volume_shares_osd_min_gap_and_last_osd` |
| 30 | 已修复 | `crates/notihub-core/src/history.rs:711-837` | `history_save_failure_retries_after_bounded_delay`、`history_split_save_api_hands_off_and_finishes_off_lock` |
| 31 | 已修复 | `crates/notihub-core/src/paths.rs:26-59` | `relative_xdg_override_falls_back_to_default`、`relative_runtime_and_data_dirs_are_ignored` |
| 32 | 已修复 | `crates/notihub-core/src/setup.rs:124-190` | `setup_atomic_writes_preserve_existing_mode_and_create_new_files_0600` |
| 33 | 已修复 | `crates/notihub-core/src/setup.rs:913-923、1172-1184` | `setup_cleans_up_backup_when_portal_or_autostart_write_fails` |
| 34 | 已修复 | `crates/notihub-core/src/theme.rs:2001-2088` | `themeconfig_style_edit_rechecks_directory_boundary_before_write` |
| 35 | 已修复 | `crates/notihub-core/src/notifyconfig.rs:510-552` | `restart_daemon_reports_process_exit_status` |
| 36 | 已修复 | `crates/notihub-system/src/lib.rs:22-65`、`mpris.rs:44-219`、`adapter.rs:986` | `external_command_times_out_and_kills_child`、`external_command_bounds_reader_wait_when_grandchild_holds_stdout`、`mpris_method_calls_time_out_instead_of_blocking`、`hanging_system_call_returns_none_at_timeout` |
| 37 | 已修复 | `crates/notihub-system/src/lib.rs:102-267`（单实例+Drop join） | `system_monitor_start_is_singleton_and_drop_joins_the_thread` |
| 38 | 已修复 | `crates/notihub-cli/src/help.rs:6`（`env!("CARGO_PKG_VERSION")`） | `version_is_derived_from_package_version` |
| 39 | 已修复 | `crates/notihub-ui/src/views/config.rs:348-354` | `language_alias_matches_canonical_choice` |
| 40 | 已修复 | `crates/notihub-extras/src/lock.rs:177` | `fn_lock_skips_unreadable_candidate_and_uses_next_device` |
| 41 | 已修复 | `crates/notihub-extras/src/shortcuts.rs:219、326-340` | `match_rule_filters_by_kglobalaccel_well_known_name`、`verified_signal_requires_current_owner_and_path`、伪造 sender 集成用例 |
| 42 | 已修复 | `crates/notihub-daemon/src/portal_relay.rs:70-104、570` | `closed_before_reply_records_single_use_tombstone` |
| 43 | 已修复 | `crates/notihub-daemon/src/dbus_notify.rs:59-81` | `urgency_uses_exact_u64_values_and_falls_back_to_normal` |
| 44 | 已修复（限制见注） | `crates/notihub-daemon/src/dbus_control.rs:17-54、95-157` | `control_rejects_missing_or_empty_sender`、`control_clips_long_caller_strings_by_character`、`control_reload_is_rate_limited` |
| 45 | 已修复 | `crates/notihub-daemon/src/log.rs:83-100`、`tests/migration.rs:17-157` | `startup_migrates_copies_once_and_does_not_log_private_content` |
| 46 | 已修复 | `crates/notihub-core/src/font.rs:296-385`、`crates/notihub-ui/src/style.rs:424-431`、`app.rs:258-269、780-783、1551` | `font_environment_cache_reuses_result_until_directory_stamp_changes`、`deferred_font_overrides_avoid_environment_probe`、`startup_style_defers_font_probe_and_refreshes_when_warm` |
| 47 | 已修复 | `crates/notihub-core/src/history.rs:958`、`crates/notihub-daemon/src/handle.rs:1677` | `history_mark_read_clears_unread_without_touching_view_or_saving`、`history_mark_read_keeps_panel_closed_and_rows` |

注：第 44 条按建议做了 sender 非空校验、字符串长度上限与 Reload 500ms 限频，并在 `dbus_control.rs` 注释说明调用策略；未新增调用者白名单，`/Control` 仍位于用户 session bus，同一用户会话内进程可调用（与原有信任模型一致）。

## 验证记录

- `git rev-parse --abbrev-ref HEAD` → EXIT 0；输出 `fix/code-review-2027-01-02`。
- 源码/测试提交 `0ef3658`（`fix: address 47 code review findings with regression tests`）；报告更新单独提交。
- `cargo test --workspace` → EXIT 0；28 个 `test result`，563 passed / 0 failed / 0 ignored（修复前基线 483 passed）；日志 `/tmp/fix-workspace-test2.log`。
- `git diff --check` → EXIT 0；无空白错误。
- 追加提交 `3b899d1`（`fix(daemon): flush history on SIGTERM in the notihub binary`）：首轮本地重装验证发现 #17 的关停 flush 在 systemd SIGTERM 下不生效（`run_notihub` 未安装信号处理器），补上 SIGTERM/SIGINT → 停止 daemon/UI → `daemon.shutdown()` 路径；`cargo test --workspace` → EXIT 0，563 passed / 0 failed（`/tmp/fix-signal-test.log`）。
- 本地重装验证：`packaging/build-deb.sh --outdir dist` → EXIT 0；`dpkg -i notihub_1.0.0_amd64.deb notihub-notify-config_1.0.0_all.deb` → EXIT 0；`/usr/bin/notihub` sha256 `5591598c...` 与 `target/release/notihub` 一致；`systemctl --user restart notihub.service` 后 active；`notify-send` 测试通知写入 history，`notihubctl osd volume 40`、`notihubctl dismiss`、`notihubctl status` EXIT 0；发送通知后 0.4s 内 SIGTERM/restart，重启后该通知仍在 history（mtime 更新），确认 #17 生效；journal 无 ERROR/panic。
- 失败用例：无。未执行 `cargo fmt`、`cargo clippy`、`cargo test --locked`；除上述本地 systemd 实例验证外，未做真实 D-Bus/portal、锁屏、音频、MPRIS、kglobalaccel 集成验证，相关回归用例均基于 mock/临时目录。
