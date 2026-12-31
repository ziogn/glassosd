# glassosd 只读代码审查报告

- 审查日期：2026-12-29
- 仓库：`/home/ziogn/vsprojects/glassosd`
- 分支：`main`，审查基线 HEAD `d6e1cb0`（Merge pull request #18 from ziogn/feat/panel-dialog-animations）
- 审查方式：只读；并行审查通知、OSD/系统、Portal/配置、测试、QML，主代理回读源码复核关键结论
- 状态：已修复（2026-12-30，修复提交 `d0c476a`）

## 修复更新（2026-12-30）

- 审查报告中的 44 条问题已全部修复，修复提交为 `d0c476a fix: address code review findings`，已推送至 `origin/main`。
- 变更规模：43 个文件（42 个源码/QML/测试文件修改 + 新增本报告），+1266 / -204。
- 修复范围：通知/历史模型与图片提供器线程安全；Job/Portal/MPRIS/Watcher/声音播放器生命周期与竞态；配置热重载、规则字面量匹配、AppCatalog/ThemeConfig/JsonStore 健壮性；SurfaceWindow 输入遮罩与模糊热重载；QML 滑块绑定、搜索输入、通知栈焦点、图标 URL 编码；两处测试弱断言。
- 修复后验证：
  - `cmake --build build-local -j4` → EXIT 0
  - `ctest --test-dir build-local --output-on-failure` → 17/17 通过，EXIT 0
  - `git diff --check` → 无输出，EXIT 0
- 说明：第 7 条原文“仅 reason == Closed 才标记 dismissed”为笔误，正确语义是仅 `Dismissed`（用户关闭）标记 dismissed，`Expired` 与 `Closed` 不标记；修复代码按正确语义实现。
- 以下“当前代码情况”与“问题清单”保留审查基线 `d6e1cb0` 的原始记录；其中所述问题均已在 `d0c476a` 解决。

## 一、当前代码情况

- 未提交改动：`git status --short` 输出为空；`git diff --stat` 与 `git diff --cached --stat` 均无输出，工作区干净。
- 规模：项目 `0.3.5`（C++20 / Qt6 / KDE Frameworks）；`src/` 下 68 个 C++ 文件，`qml/` 下 15 个 QML 文件，`tests/` 下 15 个测试源文件，C++/QML 合计约 23,397 行。
- 构建/测试实际状态：未重新编译；使用已有 `build-local` 运行 `ctest`，17/17 通过（12.93s）。未启动 GUI 程序做交互验证。
- 全程只读，未修改任何源码或测试文件。

## 二、问题清单

> 按严重度降序；共 44 条。“测试覆盖”指现有 `tests/` 是否覆盖该触发路径。修复状态：全部 44 条已在 `d0c476a` 修复。

### 高

**1. 通知插入先合并/替换，后做静默/锁屏/规则检查，DND 与锁屏下仍更新可见卡片**
- 位置：`src/notificationmodel.cpp:423-486`
- 触发：DND、Inhibit、BusyQuiet、锁屏 Hide 或规则 `skip_display` 生效时，新通知与已显示卡片同 `stack-tag` 或内容相同。
- 实际：`replaceById`/`replaceByTag`/`coalesce` 在 423-434 更新并直接 `return`，绕过 449/468/475/483 的抑制检查；`coalesce` 在 355 已记录时间戳。锁屏下会更新弹出卡片，造成隐私泄漏。
- 期望：被抑制的通知不得更新可见卡片。
- 修复：把 423-434 的合并/替换移到抑制检查之后，或合并前先判断当前是否允许显示。
- 测试覆盖：`tests/tst_notificationmodel.cpp` 未测锁屏/DND 下合并与替换。

**2. 通知图片提供器在 Qt Quick image reader 线程无锁读取模型，存在数据竞争与崩溃风险**
- 位置：`src/notifyimageprovider.h:28-50`；`src/notificationmodel.cpp:182-195`；`src/historymodel.cpp:322-330`
- 触发：通知带内联图片（`image://notifyimage/<id>`）在 image reader 线程加载，同时 GUI 线程新增、关闭通知或清空历史。
- 实际：`requestImage()` 直接调用 `imageFor()` 遍历无锁 `QList`，与 GUI 线程并发修改 `m_displayed`/`m_waiting`/`m_all` 构成数据竞争，可能崩溃或读脏数据。
- 期望：图片查找与 `QImage` 拷贝线程安全。
- 修复：用 `QMutex`/`QReadWriteLock` 保护 `imageFor` 及所有模型修改路径，或投递到 GUI 线程取图，或预先缓存线程安全 `QImage`。
- 测试覆盖：无并发/图片加载测试。

### 中

**3. 历史加载先按文件顺序截断，再排序去重，启动时可能丢失较新记录**
- 位置：`src/historymodel.cpp:92-154`
- 触发：`history.json` 乱序且条目数达到 `HistoryLength`，或重复条目占满容量。
- 实际：115-117 读满容量即 `break`，126 才排序、141 才去重，文件中排在后面但时间更新的记录被丢弃。
- 期望：读全量 → 排序 → 去重 → 截断。
- 修复：把容量截断循环移到去重之后。
- 测试覆盖：`tests/tst_historymodel.cpp` 未测乱序文件截断。

**4. 贪睡通知恢复时未持久化/分配 id，重启后 id 全为 0**
- 位置：`src/snoozestore.cpp:77-80`；`src/notificationmodel.cpp:416-503`；`src/main.cpp:519-522`
- 触发：创建贪睡通知后重启守护进程，贪睡到期触发 `woke`。
- 实际：`load()` 不恢复 `id`，`insert()` 也从不分配 id；`indexOfDisplayed(0)`/`closeId(0)`/`imageFor(0)`/悬停/激活均只命中第一条 id=0 的行，后续贪睡通知无法单独操作。
- 期望：恢复原 id 或插入时分配唯一 id。
- 修复：持久化并恢复 id，或 `insert()` 对 `id==0` 分配新 id。
- 测试覆盖：`tests/tst_snoozestore.cpp:54-62` 只断言 `count()==1`。

**5. JobViewMonitor 不清理崩溃客户端的 `m_open`/`m_launcher`，达到上限后永久不再显示任务进度**
- 位置：`src/jobviewmonitor.cpp:277-292、301-311、318-347`（监控规则 70-71）
- 触发：客户端崩溃未发 Terminate，或累计 64 个未正常结束的 job/launcher 条目。
- 实际：`m_open`/`m_launcher` 只在 terminate 或 launcher 隐藏时删除，未订阅 `NameOwnerChanged`；达到 `maxJobs=64` 后 `onRequestReply`/`onLauncherEntry` 直接 `return`，此后所有新任务进度不显示。
- 期望：客户端消失时清理对应 job。
- 修复：监控 `NameOwnerChanged` 按 sender 清理，或为 `m_open` 增加超时回收。
- 测试覆盖：`tests/tst_jobviewmonitor.cpp` 只测内部状态机。

**6. BusyWatcher 保留陈旧 busy 状态，查询失败路径永不复位，导致通知被永久静音**
- 位置：`src/busywatcher.cpp:47-63、83-91、95-109`；`src/main.cpp:469-473`
- 触发：`QuietWhileBusy` 开启时服务查询失败（`ServiceUnknown`/超时），或禁用后再启用且上次 `m_busy=true`。
- 实际：`setEnabled(false)` 只 `++m_refreshSeq` 不清 `m_busy`；重新启用立即用陈旧 `true` 静音；错误分支只记日志不 `setBusy(false)`，无 inhibitor 时持续抑制。
- 期望：禁用或查询失败视为未抑制。
- 修复：禁用时复位 `m_busy`，错误分支按无 inhibitor 处理。
- 测试覆盖：无 BusyWatcher 测试。

**7. 通知以 Expired 关闭被当成用户 dismiss，运行中的 job 进度永久消失**
- 位置：`src/jobbridge.cpp:203-214`；`src/notificationmodel.cpp:560-575、465-486`
- 触发：JobBridge 卡片因 DND/锁屏/规则以 `Expired` 关闭，或 `hideForCentre()` 关闭全部卡片。
- 实际：`notificationClosed` 将 `reason != Closed` 全视为用户 dismiss（含 Expired），对应 job 被标记 dismissed；DND 下 `insert` 发射 Expired 同样误标。
- 期望：仅 `reason == Closed` 才标记 dismissed。
- 修复：区分关闭原因，Expired 保留 job 状态并在允许显示时重新展示。
- 测试覆盖：`tests/tst_jobbridge.cpp` 未测 reason 区分。

**8. PortalRelay 同一应用并发 Notify / 在途 Remove 存在竞态**
- 位置：`src/portalrelay.cpp:143-181、185-201、230-237`
- 触发：同一 `appId+portalId` 连续两次 `Notify`，或在途时 `RemoveNotification`，或回复乱序 / `Closed` 先到。
- 实际：`m_inFlight` 是 `QSet` 单标记，首个回复 156 行 `remove` 清掉第二次在途标记；150 行 `m_withdrawn.remove` 清掉在途撤回意图；`removeNotification` 对旧 id 直接 forget 不给在途新 Notify 登记撤回；乱序回复按过期 `replaces` 删/插产生孤儿或映射错指；`onClosed→forget` 无条件 `m_ids.remove(key)` 可能删新映射。
- 期望：每次请求独立序号，仅最新生效；撤回按 id 精确匹配。
- 修复：递增 seq 并使用 `map<key,最新seq>`；`forget` 仅当 `m_ids.value(key)==id` 才删；在途新 Notify 遇到 Remove 时登记撤回。
- 测试覆盖：`tests/tst_portalrelay.cpp` 总线测试默认 `QSKIP`，未覆盖并发时序。

**9. Portal 默认动作保留键与应用按钮动作冲突**
- 位置：`src/portalserver.cpp:265-274、289-298、335-353`；`src/portalrelay.cpp:103-108、129-130、210-222`
- 触发：应用按钮 action 名为 `default`/`default-action-name`，或点正文默认动作，或按钮 action 为空名。
- 实际：`targets` 被按钮覆盖；点正文默认动作拿到按钮 target 却配正文 `default-action-name`；按钮 `action=default` 真名丢失；空名按钮直接 return 丢回复；342 行先 `m_tokens.take(id)` 后遇空名 return 丢 token。
- 期望：默认动作与按钮动作标识隔离；token 在确认 dispatch 后消费。
- 修复：默认动作存独立字段或加不可冲突前缀；token 后置 take；`onActionInvoked` 用标志判断内置默认动作。
- 测试覆盖：`tests/tst_portalserver.cpp` 未测该冲突。

**10. NotificationServer 接受不存在的 `replaces_id` 作为新 id，可能与后续 `m_nextId` 撞号**
- 位置：`src/notificationserver.cpp:241-244`
- 触发：客户端传入非 0 且不指向任何现有通知的 `replaces_id`。
- 实际：直接以该值作为新通知 id 且不推进 `m_nextId`，后续分配可能撞号并替换存活通知或覆盖历史。
- 期望：按规范视为新通知并分配服务端唯一 id。
- 修复：不存在的 `replaces_id` 清零或重分配，并推进 `m_nextId`。
- 测试覆盖：`tests/tst_notificationserver.cpp` 未测。

**11. 音量/亮度滑块直接写 `root.value`，首次拖动后破坏父级绑定**
- 位置：`qml/SliderRow.qml:114-127`；`qml/HistoryPanel.qml:584-595、1316-1323`
- 触发：首次拖动滑块或用滚轮调节音量/亮度。
- 实际：`apply()`/`onWheel` 直接 `root.value = v`，破坏 `value: SystemControls.volume`/`brightness` 绑定；此后外部修改不再同步。亮度 C++ 下限 1%，滑块可拖到 0%。
- 期望：持续反映模型值，拖动时即时反馈。
- 修复：使用内部 `dragValue` 保留父级绑定，或交互结束后恢复 `Qt.binding`；亮度提交值 clamp。
- 测试覆盖：无 QML 交互测试。

**12. 搜索框输入尾随空格被回写吞掉，多词搜索不可用**
- 位置：`qml/HistoryPanel.qml:671-705、717-734`；`src/historymodel.cpp:345-367`
- 触发：搜索框输入多个词，输入空格后停顿超过 150ms。
- 实际：`setSearch` 先 `trimmed()`，150ms 后 rebuild 并 `emit changed()`；QML `onChanged` 将输入框覆盖为已 trim 文本，尾随空格消失，继续输入粘连（`"foo bar"` → `"foobar"`）。
- 期望：保留用户原始输入。
- 修复：QML 用 `HistoryModel.search !== searchInput.text.trimmed()` 判断，或 C++ 保存原文并区分外部同步来源。
- 测试覆盖：`tests/tst_historymodel.cpp` 未测 setSearch 与 UI 同步。

**13. `Blur=off` 时 `recompute()` 提前返回，输入遮罩与 `setInputFollowsPanels` 失效**
- 位置：`src/surfacewindow.cpp:417-421、448-468`；`qml/OsdSurface.qml:97`、`qml/NotificationStack.qml:102`
- 触发：`Appearance/Blur=off`（或非 Wayland 无模糊）时设置面板区域。
- 实际：入口 `if (!window || !blurAvailable()) return;`，`setMask()` 永不执行，透明阴影/间隙吞点击。
- 期望：无模糊时仍应用输入遮罩。
- 修复：将 mask 逻辑移出 `blurAvailable()` 守卫。
- 测试覆盖：无。

**14. 通知设置热重载遗漏 HistoryLength/AutoCollapseOver 等字段，部分设置必须重启**
- 位置：`src/main.cpp:565-578、412-415、655/682/696`
- 触发：运行时修改 `HistoryLength`、`AutoCollapseOver`、`JobProgress`、`AppProgress`、`Portal`、`Enabled` 并重载。
- 实际：reload 只设 `setNewestFirst`、`setLockPrivacyDefault` 等，未调用 `history->setCapacity()`、`setAutoCollapseOver()`；其余开关仅启动读取。
- 期望：配置重载后全部生效。
- 修复：在对应 reload 分支补齐 setter。
- 测试覆盖：无配置热重载测试。

**15. MPRIS `PropertiesChanged` 不递增 `m_playbackSeq`，陈旧异步 Get 回复可覆盖新播放状态**
- 位置：`src/mpriscontroller.cpp:305-319、428-458`
- 触发：`addPlayer` 的 `Get(PlaybackStatus)` 未返回时收到 `PropertiesChanged(PlaybackStatus)`，旧回复随后到达。
- 实际：事件路径只更新状态（活跃服务仅 `++m_statusSeq`），未递增 `m_playbackSeq`；旧回复通过代次检查覆盖新状态，可能选错活跃播放器或 `playing` 错误。
- 期望：事件更新使在途旧查询失效。
- 修复：在 `PropertiesChanged` 路径递增对应服务的 `m_playbackSeq`。
- 测试覆盖：无。

**16. Focus Block 仅生成 appName 规则，desktopEntry 形式的屏蔽规则不生效**
- 位置：`src/rules.cpp:112-149`
- 触发：`Focus <x>/Block` 填写 desktop 文件名（如 `org.kde.dolphin`）。
- 实际：Allow 同时生成 appName+desktopEntry（112-134），Block 仅 appName（137-149），desktopEntry 命中不到，屏蔽失效。
- 期望：Block 与 Allow 匹配口径一致。
- 修复：为 Block 增加 desktopEntry 规则。
- 测试覆盖：`tests/tst_rules.cpp` 未覆盖。

**17. 通知栈键盘焦点不随已有通知更新（dataChanged）重算**
- 位置：`qml/NotificationStack.qml:143-160`；`src/notificationmodel.cpp:235-249、263-304`
- 触发：已显示通知经 `replaceById`/`replaceByTag` 更新，`InlineReplyRole` 变化。
- 实际：`refreshKeyboardFocus()` 只连 `rowsInserted`/`rowsRemoved`/`modelReset`，未连 `dataChanged`，键盘焦点不重算。
- 期望：已有行更新时也重算。
- 修复：Connections 增加 `onDataChanged()` 调用 `win.refreshKeyboardFocus()`。
- 测试覆盖：无 QML 测试。

**18. IconProvider 在非 GUI 线程创建/操作 QPixmap/QIcon，存在线程安全风险**
- 位置：`src/iconprovider.h:43-194`
- 触发：QML 图标请求在 Qt Quick image reader 线程执行（源码注释已说明该路径可达）。
- 实际：仅 `QCache` 访问有 `QMutex`；锁外调用 `QIcon::fromTheme`、`actualSize`、`pixmap`、`QPixmap::fromImage` 及 KDE icon engine。`QPixmap` 属 GUI 资源，非 GUI 线程操作存在崩溃/渲染异常风险。
- 期望：图标解析与 QPixmap 生成在 GUI 线程完成，或使用 QImage/线程安全路径。
- 修复：通过 `QMetaObject::invokeMethod` 投递到 GUI 线程解析，或预先在 GUI 线程生成 QImage 缓存。
- 测试覆盖：无。

### 低

**19. LockWatcher 的 `GetActive` 回调不校验服务可用性与代次，detach 后陈旧回复可重新锁定**
- 位置：`src/lockwatcher.cpp:63-77、54-61`
- 触发：服务注销后在途 `GetActive` 才返回成功。
- 实际：只检查 `!reply.isError()` 就 `setLocked(reply.value())`，可能被陈旧 `true` 永久隐藏通知。
- 期望：detach 后忽略在途回复。
- 修复：记录 `m_available` 与查询代次并校验。
- 测试覆盖：无。

**20. LockWatcher 只查询规范路径 `kPath`，仅提供 alt 路径的服务初始状态恒为未锁定**
- 位置：`src/lockwatcher.cpp:21-22、46-51、63-66`
- 触发：锁屏服务只实现 `/ScreenSaver`。
- 实际：两条路径都连了 `ActiveChanged`，但 `refresh()` 只查 `kPath`，初始查询恒失败。
- 期望：查询时回退 alt 路径。
- 修复：主路径失败后重试 `kAltPath`。
- 测试覆盖：无。

**21. `blurAvailable()` 使用 `static const` 缓存首次配置值，热重载 Blur 不生效**
- 位置：`src/surfacewindow.cpp:124-140、31`；`src/main.cpp:579-582`
- 触发：运行时修改 `Appearance/Blur` 并重载。
- 实际：首次调用后永久缓存，QML 侧按常量处理，需重启。
- 期望：重载后生效。
- 修复：改为可失效缓存或由 Appearance 提供非 CONSTANT 属性。
- 测试覆盖：无。

**22. `clearPanelRegion` 清空最后一个面板时未清输入遮罩**
- 位置：`src/surfacewindow.cpp:259-264、448-469`
- 触发：最后一个注册面板被销毁或显式清除。
- 实际：只调用 `clearBlur`/`clearContrast`，未重置 `m_lastMask` 与 `setMask(QRegion())`。
- 期望：无面板时清空遮罩。
- 修复：清空分支重置 `m_lastMask` 并 `setMask(QRegion())`。
- 测试覆盖：无。

**23. OsdMonitor/JobViewMonitor `start()` 失败分支未关闭已创建的私有 D-Bus 连接**
- 位置：`src/osdmonitor.cpp:116-159`；`src/jobviewmonitor.cpp:204-248`；`src/main.cpp:366-375、683-692`
- 触发：`dbus_bus_get_private` 成功后 `BecomeMonitor` 被拒、add_filter 失败或取 fd 失败。
- 实际：直接 `return false` 不关闭 `m_conn`/卸 filter；OsdMonitor 失败后对象保留至退出，连接/fd 泄漏；JobViewMonitor 失败后析构清理，但可能对未安装的 filter 调 `remove_filter`。
- 期望：失败路径立即释放连接与 filter。
- 修复：失败分支统一清理并置空 `m_conn`。
- 测试覆盖：无。

**24. Controller 注册服务名失败时不撤销 `/Control` 对象；main 忽略 `start()` 返回值**
- 位置：`src/controller.cpp:28-35`；`src/main.cpp:747`
- 触发：`org.glassosd.Daemon` 已被占用导致 `registerService` 失败。
- 实际：`/Control` 已注册但未注销；main 不检查返回值继续运行。
- 期望：失败时回滚并让主流程感知。
- 修复：注册失败时注销 `/Control`，main 检查返回值。
- 测试覆盖：无。

**25. AppSettings 的 Ignore 不变量被 `setMuted(false)` 与陈旧 `Enabled` 守卫破坏**
- 位置：`src/appsettings.cpp:105-111、232-240`
- 触发：`history_ignore=true` 且 `skip_display=false` 时调用 `setMuted(false)`，或重载时使用旧 `Enabled`。
- 实际：`setMuted` 先 reparse 并可能拒绝，`Enabled` 守卫在 reparse 前用陈旧值，违背不变量。
- 期望：写操作保持 `Ignore` 与 `skip_display` 一致。
- 修复：`setMuted` 中先 reparse 再改；`Enabled` 守卫移到 reparse 后。
- 测试覆盖：`tests/tst_appsettings.cpp` 未测该组合。

**26. 设置页写出的 appname 被规则引擎当 glob 解释**
- 位置：`src/appsettings.cpp:49`；`src/rules.cpp:13-23、31-36、71`；`src/historymodel.cpp:638`
- 触发：应用名包含 `*`、`?`、`[`、`]` 时通过设置页生成规则。
- 实际：`wildcardToRegularExpression` 把字面名当通配符，规则失配/误配；`always_collapsed` 用精确比较，口径不一致。
- 期望：字面应用名按字面量匹配。
- 修复：写入时转义通配符或使用字面量键匹配。
- 测试覆盖：`tests/tst_rules.cpp` 未测特殊字符应用名。

**27. AppCatalog 将含逗号的 desktop Name 解析为空并静默丢弃整条应用**
- 位置：`src/appcatalog.cpp:257-268`
- 触发：`.desktop` 文件 `Name=` 值包含逗号。
- 实际：QSettings 返回 `QStringList`，`toString()` 为空，整条应用被跳过。
- 期望：正确读取显示名并保留应用。
- 修复：用 `toStringList().join(", ")` 或手工解析。
- 测试覆盖：`tests/tst_appcatalog.cpp` 未测。

**28. ThemeConfig 非法 `AccentColor` 仍设置 `m_accentOverridden=true`，且接受命名色**
- 位置：`src/themeconfig.cpp:187-194`
- 触发：配置 `AccentColor` 为非法 hex 或 `red` 等命名色。
- 实际：非空即置 `overridden=true` 后回退默认色；`QColor` 命名色被接受，与 setter 仅接受 hex 不一致。
- 期望：非法值不置覆盖标志，校验口径统一。
- 修复：先用 `^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$` 校验再置位。
- 测试覆盖：`tests/tst_themeconfig.cpp` 未测。

**29. JsonStore 损坏备份顺序与写入返回值处理不当**
- 位置：`src/jsonstore.h:53-55、65-73`
- 触发：备份旧 `.corrupt` 时 `copy` 失败，或 `write` 短写/失败。
- 实际：先 `remove` 旧 `.corrupt` 再 `copy`，copy 失败丢旧备份；写入忽略 `f.write` 返回值直接 `commit`，短写可破坏原配置。
- 期望：备份与写入原子化。
- 修复：临时文件写入后 rename；校验写入字节数，失败 `cancelWriting`。
- 测试覆盖：未测失败路径。

**30. PortalServer 自定义声音缓存直接写最终哈希路径，崩溃留下坏文件且永不重写**
- 位置：`src/portalserver.cpp:47-57`
- 触发：写入缓存过程中崩溃，或已存在不完整文件。
- 实际：直接 `open` 最终路径写字节且 `exists` 短路，坏文件永久复用。
- 期望：缓存写入原子化。
- 修复：使用 `QSaveFile` 或临时后缀 + rename。
- 测试覆盖：`tests/tst_portalserver.cpp` 未测。

**31. SoundPlayer 通知音与 OSD 音共用 `m_lastPlayed`，互相节流；播放失败也推进时间戳**
- 位置：`src/soundplayer.cpp:179-218`
- 触发：通知后紧接 OSD 事件（或反之），或播放器/文件缺失。
- 实际：两个入口共用同一时间戳，彼此节流；`play()` 返回 0 也更新时间戳，后续有效声音被抑制。
- 期望：通知与 OSD 独立节流，失败不推进时间戳。
- 修复：拆分两个时间戳，`play()` 成功后再更新。
- 测试覆盖：`tests/tst_soundplayer.cpp` 未测节流与失败路径。

**32. `resolveSoundFile` 缓存空结果，运行中安装声音文件后永不重试**
- 位置：`src/soundplayer.cpp:82-96`
- 触发：首次未找到声音文件，之后安装对应主题文件。
- 实际：`m_soundFiles.insert(name, "")` 后永远命中空缓存。
- 期望：空结果不长期缓存。
- 修复：仅在结果非空时缓存。
- 测试覆盖：`tests/tst_soundplayer.cpp` 未测。

**33. `stopPreviousVolumeChange` 在检查 `/proc/<pid>/comm` 与 `kill` 之间仍存在 PID 复用窗口**
- 位置：`src/soundplayer.cpp:226-248`
- 触发：播放器退出后 PID 被复用且 `comm` 名称匹配（如另一 `paplay`）。
- 实际：TOCTOU 窗口内可能向无关进程发送 SIGTERM。
- 期望：不终止非本模块启动的进程。
- 修复：记录启动时间或使用更可靠的进程标识校验。
- 测试覆盖：`tests/tst_soundplayer.cpp` 未测。

**34. `replaceByTag` 替换通知后 `m_hovered` 仍保留旧 id**
- 位置：`src/notificationmodel.cpp:274-309`
- 触发：鼠标悬停在带 `stack-tag` 的卡片上，卡片被同 tag 新通知替换。
- 实际：`m_hovered` 未更新，悬停暂停失效，自动关闭计时继续。
- 期望：替换后悬停状态跟随新行。
- 修复：替换时若 `m_hovered == old.id` 则更新为新 id。
- 测试覆盖：`tests/tst_notificationmodel.cpp` 未测。

**35. 通知规则 `run=` 命令占位符顺序替换导致二次展开**
- 位置：`src/notificationserver.cpp:447-454`
- 触发：占位符的值本身包含另一个占位符文本。
- 实际：逐项 `replace`，前一次替换结果中的占位符被后续再次展开。
- 期望：一次性替换，不二次展开。
- 修复：单次扫描或先解析模板再填充。
- 测试覆盖：`tests/tst_notificationserver.cpp` 未测。

**36. 服务声明支持 `body-hyperlinks`/`action-icons`，但实现与 QML 未支持**
- 位置：`src/notificationserver.cpp:564-583`；QML 通知卡片
- 触发：客户端按能力声明发送带 HTML 链接 body 或 `action-icons` hint。
- 实际：QML 文本无 `onLinkActivated` 处理，`action-icons` 未渲染，能力声明与实现不一致。
- 期望：声明与实现一致。
- 修复：实现链接/图标动作，或从能力列表移除。
- 测试覆盖：`tests/tst_notificationserver.cpp` 未测能力声明。

**37. HistoryModel `removeAt` 按 id 删除所有同 id 条目；`imageFor` 也只按 id 匹配**
- 位置：`src/historymodel.cpp:780-794、322-330`
- 触发：不同应用/不同重启周期出现相同 id 的历史条目。
- 实际：删除一行连带删掉其他应用同 id 条目；取图命中第一条而非对应条目。
- 期望：按条目唯一标识操作。
- 修复：以 `(appName,id)` 或内部唯一键定位。
- 测试覆盖：`tests/tst_historymodel.cpp` 未测跨应用同 id。

**38. 历史重复合并时丢弃旧条目的内联图片**
- 位置：`src/historymodel.cpp:297-311`
- 触发：新通知与旧条目 app/summary/body 相同但新通知无图片。
- 实际：`merged = n` 直接覆盖，仅继承 `appIcon`，旧 `image` 未保留。
- 期望：重复合并保留可用图片。
- 修复：`merged.image` 无效且旧条目有效时继承旧图片。
- 测试覆盖：`tests/tst_historymodel.cpp` 未测。

**39. `replaceById` 的 waiting 分支不继承 `appIcon` 且不发射 `dataChanged`**
- 位置：`src/notificationmodel.cpp:252-258`（对比 245-249）
- 触发：替换等待队列中的通知。
- 实际：仅继承 `groupCount`，不继承 `appIcon`，也不 `emit dataChanged`，视图可能不刷新。
- 期望：与 displayed 分支一致。
- 修复：补齐继承字段并发射 `dataChanged`。
- 测试覆盖：`tests/tst_notificationmodel.cpp` 未测。

**40. Icons.qml 对未收录图标 key 未做 URL 编码**
- 位置：`qml/Icons.qml:185-200`
- 触发：图标名/路径含 `#`、`?` 等 URL 特殊字符且不在 `aliases` 中。
- 实际：直接拼接 `"image://icon/" + key`，URL 被截断，加载失败。
- 期望：任意合法图标路径/名称均可加载。
- 修复：对 key 使用 `encodeURIComponent`，或通过自定义 id 参数编码传递。
- 测试覆盖：无 QML 测试。

**41. Portal 空标题/正文通知被静默丢弃，PortalServer 条目/id/token 永久滞留**
- 位置：`src/portalserver.cpp:319-320、323-333`；`src/notificationserver.cpp:353-357`
- 触发：Portal 客户端发送 summary 与 body 均为空的通知。
- 实际：`NotificationServer` 直接 `return n.id`，不 insert 也不 emit `closed`；`PortalServer::forget` 永不执行，条目/id/token 滞留，后续 `mint()` 可能复用 id。
- 期望：丢弃时清理条目与 token。
- 修复：丢弃时 `emit closed` 或让 `deliver()` 返回布尔供 PortalServer 清理。
- 测试覆盖：`tests/tst_portalserver.cpp` 未测。

**42. UnInhibit 不校验调用者，任意应用可取消其他应用的抑制 cookie**
- 位置：`src/notificationserver.cpp:520-543`
- 触发：任意会话总线客户端持有 cookie 调用 `UnInhibit`。
- 实际：不校验 `message().service()` 与登记服务归属一致，可释放他人抑制。
- 期望：仅允许原应用或受信任调用者释放其抑制。
- 修复：记录 cookie 与 sender service 对应关系并在 `UnInhibit` 校验。
- 测试覆盖：`tests/tst_notificationserver.cpp` 未测。

**43. 测试假通过：`disablingHoverPauseRestartsRatherThanExpires` 未等待 400ms 即断言**
- 位置：`tests/tst_notificationmodel.cpp:625-637`
- 触发：运行该测试。
- 实际：`setHoverPause(false)` 后立即断言 `rowCount()==1`，未等 400ms 定时器，源码不重置也会通过。
- 期望：等待定时器后再断言。
- 修复：使用 `QTRY_COMPARE` 或等待超过 400ms。
- 测试覆盖：该测试自身即弱断言。

**44. 测试弱断言：`TimeoutCritical` 写 0 与默认值相同，无法区分是否写入**
- 位置：`tests/tst_appsettings.cpp:139、143-156`
- 触发：运行该测试。
- 实际：写入值 0 与默认 0 相同，仅检查 `toInt()==0`，未写入也通过。
- 期望：使用非默认值或检查写入调用/配置文件内容。
- 修复：改用非默认值断言。
- 测试覆盖：该测试自身即弱断言。

## 三、未覆盖范围

- 未启动 GUI 程序做真实交互验证（滑块、搜索框、锁屏/DND、多显示器热插拔、真实 KWin/Hyprland 模糊与输入区域行为均基于源码推断）。
- QML：`NotifyConfigView.qml` 其余约 2000 行、`ButtonsGrid.qml`、`Style.qml` 未逐行细读；`HistoryPanel.qml` 430-660 与 900-1407 仅抽查。
- 测试套件覆盖缺口（未逐条列为代码缺陷）：
  - `tests/tst_snoozestore.cpp`：贪睡字段/id 往返、`fire()` 顺序、`wakeAll`、1h 上限、`minutes<=0` clamp、信号、坏字段加载未测。
  - `tests/tst_portalrelay.cpp`：总线测试依赖 `NEED_PRIVATE_BUS()` 默认 `QSKIP`；固定 `qWait(50/300)` 易 flaky；`noDaemonDoesNotBreakTheRelay` 失败可能残留服务名；markup-body/category/transient/icon-fd/空 label 未测。
  - `tests/tst_notificationserver.cpp`：Inhibit/UnInhibit、serviceUnregistered 清理、PropertiesChanged、`run=`、snoozeOnArrival、空文本、transient、desktop-entry 回退、value/category/stack-tag/inline-reply hints、非整数 urgency、`start()` 注册失败未测。
  - `tests/tst_jobviewmonitor.cpp`：libdbus 解码层、签名校验、wanted 过滤、256 项 guard、512 截断、坏变体、BecomeMonitor 规则零覆盖。
  - `tests/tst_rules.cpp`：`set_urgency/sound/snooze/run` apply、畸形值未测。
  - `tests/tst_notificationmodel.cpp`：activate token/200ms 超时、sendReply、setInhibited/setBusyQuiet、KIdleTime 闲置、锁屏默认 Hide、closing 行同 id 再插入、coalesce waiting 分支、64 组清理、exitMs 延迟下 dismissAll 未测。
  - `tests/tst_historymodel.cpp`：showGroup、activateEntry 信号、toggleGroup 优先级、clearAll 带 filter、setNewestFirst、setAutoCollapseOver、loopLevel>0 debounce、desktopEntry/repeatCount/urgency 往返、maxLoadedPortalId 未测。
  - `tests/tst_portalserver.cpp`：routedHere、show-as-new/bytes/fd 图标/fd 声音/buttons QDBusArgument、dispatchAction `app.` 前缀与参数顺序、start() 二次失败清理未测。
  - `tests/tst_jobbridge.cpp`：失败卡片（HTML 转义/空 title/category/timeout/无 value hint）、percentOf 回退、secondsLeft 边界、files 计数、durationText、destUrl 文件夹、未知 path、250ms 定时器实际触发未测。
  - `tests/tst_soundplayer.cpp`：playNotification 节流、playOsd 60ms 节流、volume trailing timer、comm 匹配、空名/`~` 展开/文件缺失未测。
  - `tests/tst_appsettings.cpp`：手写规则额外 matcher 保留、TimeoutLow 回退链、muted/ignored 缓存、只读写入失败、未知 key、Ignore=false 覆盖 skip_display 未测。
  - `tests/tst_appcatalog.cpp`：异步 reload/旧扫描丢弃、systemctl 超时/errorOccurred、rebuildServices 去重、resolveIconSource symbolic 与绝对路径、parse 字段不足未测。
  - `tests/tst_fontconfig.cpp`：font() 的 pixelDelta/capitalization/未知 region 回退/shared 语义、逐字段坏类型、写失败不改内存、moveFallback `from==to` 未测。
  - `tests/tst_themeconfig.cpp` / `tests/tst_notifyconfig.cpp`：osd.background/text.primary/@引用/8 位 hex/rgba 越界、flat+nested 优先级、scanThemes、setStyleValue 未知 key、未知 key/ULongLong/Double 归一化、defaultValueFor 未知 key、restartDaemon/sendTestNotification 未测。
- 未审查 `docs/`、`packaging/`、`tools/`、`extensions/`、`po/` 等非核心运行时代码。

## 验证记录

| 命令 | 结果 | EXIT |
|---|---|---|
| `git status --short` | 输出为空 | 0 |
| `git diff --stat` | 输出为空 | 0 |
| `git diff --cached --stat` | 输出为空 | 0 |
| `ctest --test-dir build-local --output-on-failure` | 17/17 通过（12.93s） | 0 |
| `git rev-parse --is-inside-work-tree && git branch --show-current && git log --oneline -5` | `true` / `main` / HEAD `d6e1cb0` | 0 |
| `git status --porcelain`（收尾复核） | 输出为空 | 0 |

已跟踪文件零改动，未执行任何写入、编译或格式化命令；所有审查均为只读。
