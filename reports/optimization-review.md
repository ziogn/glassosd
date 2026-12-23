# glassosd 优化审查报告

审查范围：src/（C++ 源码与头文件）、qml/（15 个 .qml）、tests/、po/。审查分支 `review/optimization-20261223`（基于 main 签出），当前基线 commit `4a8f0af`（上轮报告基线 `9aa9290`；两轮之间合入了 `602c755` 添加报告和 `4a8f0af` 性能修复）。签出前 main 工作区干净。本报告只读审查，除本文件外未改动源码。

## 1. 摘要

上轮 12 条建议（#1–#12）在 `4a8f0af` 中全部有对应改动：控制中心轮询、按钮面板查询、MPRIS 属性读取、BusyWatcher、AppCatalog 进程竞态、历史模型搜索防抖与折叠局部更新、配置按 group 分流、通知定时器、音效可执行文件缓存、Wayland socket 等待、图标缓存、三处 i18n 标签都已落地，其中 #2、#3、#6、#8、#11、#12 仍留有部分残留或配套遗漏。本轮新发现 20 条，最该先做的是：**视图操作触发整份历史写盘**（`src/historymodel.cpp:580,672`；#1）、**托盘每次刷新都重解析 KConfig**（`src/trayicon.cpp:66`；#2）、**按钮模型仍在 UI 线程同步构造 QDBusInterface 并常驻 3s 轮询**（#3、#4）、**音量/亮度滑块每次指针事件都派生进程且乐观更新会被旧读数覆盖**（#5）、**glassosdctl reload 路径漏掉多项配置刷新**（#7）。其余为 P2 打磨项。

## 2. 本轮相对旧报告的变更清单

- 已修复（旧报告 #1–#12 全部，逐条证据见第 5 节）：#1 控制中心异步查询 + 5s 兜底轮询、#2 按钮状态缓存 + 异步查询、#3 MPRIS 异步属性读取 + 信号参数解析、#4 AppCatalog 进程绑定 QPointer + QTimer + QSet 去重、#5 搜索 150ms 防抖 + 折叠局部更新、#6 KConfigWatcher 按 group 分流 + 音效设置缓存、#7 BusyWatcher 异步 + 1000ms 超时、#8 通知 tick 按需启停、#9 SoundPlayer 缓存可执行文件、#10 启动等待 Wayland socket 用 inotify + 退避、#11 IconProvider QCache、#12 三处标签改 i18n。
- 部分修复（残留转为本轮条目）：#2 仍同步构造 QDBusInterface（本轮 #3）；#3 点击播放控制仍同步构造接口（本轮 #8），播放器列表有幽灵条目竞态（#9）；#6 仍重复 reparseConfiguration（本轮 #12）、reloadRequested 路径不完整（#7）；#8 tick 条件未覆盖不可过期/悬停/空闲通知（#11）；#11 路径图标未缓存且渲染期间持锁（#14）；#12 po 未补 ThemeFile/AccentColor 翻译（#19）。
- 新增（本轮建议编号 #1–#20）：见第 3、4 节。
- 删除：无独立删除项；旧 #1–#12 从当前建议表移除，转入第 5 节已解决项。

## 3. 建议清单表

| 编号 | 优先级 | 位置（文件:行） | 问题 | 建议做法 | 代价与风险 |
|---|---|---|---|---|---|
| 1 | P1 | src/historymodel.cpp:32-34,154-177,580,672 | rebuild() 与 toggleGroup() 无条件启动 m_saveTimer，搜索/折叠/面板开关/启动 load() 都会 1.5s 后全量序列化写 history.json | 仅在数据真正变更的路径显式 scheduleSave()，视图操作不碰保存定时器 | 低，约 15–30 行；需逐条核对 record/clear/remove/setCapacity 不漏保存 |
| 2 | P1 | src/trayicon.cpp:58,62-69 | TrayIcon::refresh() 每次 HistoryModel::changed（每条通知、每次搜索/折叠）都同步 reparseConfiguration() 读一个布尔 | TrayBadge 改为配置变更时更新或缓存成员，refresh 不再解析配置 | 低，约 10–20 行；需补 TrayBadge 配置变化刷新 |
| 3 | P1 | src/buttonsmodel.cpp:310-327 | ensureProfilesInterface() 在 UI 线程同步 new QDBusInterface（阻塞 Introspect），3s 定时器放大 | 用 QDBusMessage::createMethodCall 直接发请求，或服务上线后再异步建接口 | 低，约 20–40 行；失败重试逻辑保留 |
| 4 | P1 | src/buttonsmodel.cpp:41-43,133-137,216-298 | 配置了 wifi/蓝牙/省电按钮就常驻 3s 轮询，面板未打开也持续派生 nmcli/rfkill | 增加 setPolling(bool) 接面板 visible，或改为 D-Bus/事件驱动 | 中，约 30–60 行；需保证面板打开即刷新一次 |
| 5 | P1 | src/systemcontrols.cpp:337-352,378-390；qml/SliderRow.qml:112-118 | 滑块每次移动都 runQuery 起 /bin/sh 进程，无节流；set 后乐观写 m_volume 未置 dirty，在途旧读数会覆盖回弹 | set 路径 40–80ms 尾沿合并、直接 exec 程序参数；set 时置 dirty/序号丢弃旧回复 | 中，约 40–80 行；需保证松手提交最终值 |
| 6 | P1 | src/buttonsmodel.cpp:376-397,444-448 | toggle 用 detached 命令后 500ms 刷新，若已有在途查询会被直接 return 吞掉；轮询 ++m_powerSeq 会让 setPowerProfile 的失败回复被静默丢弃 | 在途刷新加 dirty 合并；Set 回复用独立序号或轮询在 Set 在途时不递增 | 中，约 30–50 行；需覆盖连续点击 |
| 7 | P1 | src/main.cpp:551-614,708-715 | reloadRequested 只做 applySettings/setNewestFirst/appearance/theme/loadRules，缺 history->reloadRules、applySoundSettings、busy->setEnabled、lockPrivacy | 抽出统一 reloadAllFromConfig()，两条路径共用并只解析一次 | 低，约 20–40 行；注意不要重复触发 watcher |
| 8 | P2 | src/mpriscontroller.cpp:450-458 | playPause/next/previous 每次点击同步构造 QDBusInterface | 改用 QDBusMessage::createMethodCall + asyncCall | 低，约 10–15 行；无风险 |
| 9 | P2 | src/mpriscontroller.cpp:170-184,187-201,251 | 异步 ListNames 回复可能把已退出的播放器重新加回，形成幽灵活跃播放器 | 回调中校验 owner，或 updateActivePlayer 时异步校验/移除 | 中，约 20–40 行；避免频繁 GetNameOwner |
| 10 | P2 | src/appcatalog.cpp:61-65,134-177 | reload() 在 UI 线程同步遍历 ApplicationsLocation 并逐个 QSettings 解析 .desktop | 移到工作线程或按目录 mtime 缓存 | 中，约 30–60 行；QSettings 线程安全需按线程内创建 |
| 11 | P2 | src/main.cpp:538-544,551-614,785-787；src/appsettings.cpp:93-96 | 保存规则时 rulesChanged 与 KConfigWatcher 各触发一次 loadRules + reloadRules | 只保留一条刷新路径，或写入时抑制 watcher | 低，约 15–30 行；需验证外部改配置仍生效 |
| 12 | P2 | src/main.cpp:388,401,580 | KConfigWatcher 先 reparse，notifications 分支的 applySettings 又 reparse；启动时也重复 | 由调用方统一 reparse，applySettings 不再解析 | 低，约 10–20 行；注意其他调用点 |
| 13 | P2 | src/notificationmodel.cpp:773-783,821-836 | tick 只要列表非空就常开，即使只有不可过期/悬停/空闲暂停的通知 | wanted 按“存在可过期且未暂停的显示通知”判断，或按最近到期时间设间隔 | 中，约 20–40 行；空闲恢复时需重启定时器 |
| 14 | P2 | src/iconprovider.h:46,89-104 | 绝对路径/file: 图标提前 return 未写入缓存；整段渲染期间持 m_mutex | 把路径图标也写入缓存（key 加 mtime）；锁内查缓存、锁外渲染 | 低，约 20–40 行；注意缓存失效与线程安全 |
| 15 | P2 | src/historymodel.cpp:410-437 | setPanelOpen(false) 在唯一一次 rebuild 之后才清理 always_collapsed 展开态且未重建，屏幕状态与内部不一致 | 把清理移到条件 rebuild 之前，变化后统一重建 | 低，约 10–20 行；需补测试 |
| 16 | P2 | src/systemcontrols.cpp:46,143-144,181-185 | 任何音频事件都经 refresh() 顺带查一次亮度，多派生 brightnessctl | 音频防抖槽只调 refreshVolume() | 低，约 5–10 行；无风险 |
| 17 | P2 | src/busywatcher.cpp:28-34,48-73；src/main.cpp:465-467 | 构造函数无视 enabled 就查 HasInhibit 并常驻信号连接；未监听服务上线 | 未启用时不查询；监听 NameOwnerChanged 在服务出现时重查 | 低，约 15–30 行；计时语义保持 |
| 18 | P2 | src/soundplayer.cpp:150-155 | 非 canberra 分支硬编码 /usr/share 路径并每次 play 做 exists | 用 QStandardPaths 解析并缓存路径 | 低，约 15–25 行；主题变化需清缓存 |
| 19 | P2 | po/zh_CN/glassosd.po:475；qml/NotifyConfigView.qml:1227,1398 | 新加 i18n("ThemeFile")、i18n("AccentColor") 没有对应 msgid 翻译，中文界面回退英文 | 补两条 msgid 及中文翻译并重新生成目录 | 极低，2 条翻译；无风险 |
| 20 | P2 | src/buttonsmodel.cpp:59-71；src/notificationmodel.cpp:591 | setTargets 重复调用会叠加 DND 连接；每次 hover 过渡写 qDebug 日志 | 保存/断开旧连接或 UniqueConnection；日志改 qCDebug | 极低，约 10 行；无风险 |

## 4. 逐条说明

### #1 [P1] 历史视图操作触发整份写盘

问题现象：rebuild() 末尾无条件 m_saveTimer.start()（src/historymodel.cpp:580），toggleGroup() 里也单独 start（:672）。搜索输入防抖后、分组筛选、折叠展开、reloadRules、setNewestFirst、甚至启动 load() 都会经过 rebuild()，1.5 秒后触发 save()（:32-34），把 m_all 全量序列化为 JSON 写回 history.json（:154-177）。
证据：src/historymodel.cpp:32-34（定时器连接 save）、:151（load 调 rebuild）、:353-365（applySearch）、:374（setGroupFilter）、:392（showGroup）、:447（setNewestFirst）、:580（rebuild 启动定时）、:631（reloadRules）、:672（toggleGroup 启动定时）。
建议：从 rebuild()/toggleGroup() 移除保存启动，在 record/removeAt/clearGroup/clearAll/setCapacity 等数据变更路径显式调用 scheduleSave()，或维护 dirty 标记在 save() 前判断。
验证：连续输入搜索词、反复折叠展开后确认 history.json mtime 不变；收到一条新通知后确认仍会保存。

### #2 [P1] 托盘刷新重复解析配置

问题现象：TrayIcon::refresh() 每次被调用都执行 m_config->reparseConfiguration()，只为读 Appearance/TrayBadge 一个布尔（src/trayicon.cpp:66-69）。refresh 连接在 NotificationModel::doNotDisturbChanged 和 HistoryModel::changed 上（:57-58），而 HistoryModel::changed 在每条通知 record 和每次视图重建后都会发出（src/historymodel.cpp:579）。
证据：src/trayicon.cpp:57-69。
建议：TrayBadge 作为成员在处理配置变更时更新，或只在配置 watcher 的 Appearance 分支触发刷新；refresh() 删除 reparseConfiguration()。
验证：收到一条通知、搜索或折叠后，日志/计数确认未再调用 reparseConfiguration；修改 TrayBadge 后托盘仍即时变化。

### #3 [P1] 按钮模型同步构造 QDBusInterface

问题现象：ensureProfilesInterface() 在 UI 线程 new QDBusInterface(...)（src/buttonsmodel.cpp:316-319），构造函数会同步做 D-Bus Introspect 且无短超时；该函数经 refreshPowerProfile() 由 3s 定时器在 UI 线程调用，服务响应慢时会阻塞界面。
证据：src/buttonsmodel.cpp:310-327（同步构造）、:338-343（定时刷新路径）、:345-349（后续请求已直接用 createMethodCall）。
建议：去掉 QDBusInterface，直接用已知的 service/path/interface 常量构造 QDBusMessage::createMethodCall 异步获取属性，失败时下个周期重试。
验证：挂起 power-profiles-daemon 后打开按钮面板，界面仍响应；恢复服务后状态在下一个周期更新。

### #4 [P1] 按钮模型常驻 3s 轮询

问题现象：只要配置里存在 toggle-wifi、toggle-bluetooth 或 toggle-power-saver 按钮，load() 就启动 m_refreshTimer（3000ms，src/buttonsmodel.cpp:41-43,133-137），整个守护进程生命周期每 3s 派生 nmcli、rfkill 并查询 D-Bus，面板从未打开也照跑。
证据：src/buttonsmodel.cpp:34（间隔常量）、:41-43、:133-137、:216-298（查询实现）；对照 qml/HistoryPanel.qml:146 只对 SystemControls 调 setPolling(visible)。
建议：增加 setPolling(bool) 并在 QML 面板 visible 变化时调用；或订阅 NetworkManager/rfkill 信号，把轮询降为兜底。
验证：面板关闭 10 秒内不再派生 nmcli/rfkill；打开面板立即刷新一次。

### #5 [P1] 滑块每次移动派生进程且乐观更新会被覆盖

问题现象：滑块 onPositionChanged 每次指针事件调用 SystemControls.setVolume()/setBrightness()（qml/SliderRow.qml:112-118、qml/HistoryPanel.qml:346,1046），每次 runQuery 启动 /bin/sh -c 执行 wpctl/pactl/brightnessctl（src/systemcontrols.cpp:344-348,386）。setVolume 在 :350 直接改 m_volume 但未置 m_volumeDirty，在途的旧读数回调（:203-226）返回后会把 m_volume 覆盖回旧值，造成回弹。
证据：src/systemcontrols.cpp:337-352、378-390、203-226；qml/SliderRow.qml:112-118。
建议：set 路径 40–80ms 尾沿合并只发最终值，并直接以程序+参数启动（不经 /bin/sh）；set 时递增序号或置 dirty，回调丢弃旧结果。setBrightness 同样处理。
验证：快速拖动音量滑块，进程派生次数与拖动频率无关；松手后不会被旧值弹回。

### #6 [P1] 按钮切换竞态与静默失败

问题现象：toggle-wifi/toggle-bluetooth 用 runCommand（detached）下发，500ms 后单次 requestRefresh()（src/buttonsmodel.cpp:444-448）；若此时已有在途查询，refreshWifi()/refreshBluetooth() 在 :219-221、:259 直接 return，刷新被吞，UI 可能停在旧状态最多 3 秒。另外 refreshPowerProfile() 每次轮询都 ++m_powerSeq（:344），用户 setPowerProfile() 的异步 Set 回复（:376-397）若 3s 内返回，因 seq != m_powerSeq 在 :388 被丢弃，失败日志也被吞。
证据：src/buttonsmodel.cpp:216-221、256-262、338-368、376-397、444-448。
建议：在途刷新加 dirty 标志，查询完成后补查一次；Set 回复改用独立序号或在 Set 在途时轮询不递增 m_powerSeq，失败始终记录日志。
验证：快速连点 wifi 开关状态最终正确；给 power profile 设置一个失败路径，确认日志出现。

### #7 [P1] glassosdctl reload 刷新不完整

问题现象：Controller::reloadRequested 回调（src/main.cpp:708-715）只做 applySettings、setNewestFirst、appearance->reload、theme->reload、server->loadRules；对照 KConfigWatcher 路径（:581-613）缺 history->reloadRules()、applySoundSettings()、busy->setEnabled(QuietWhileBusy)、notifications->setLockPrivacyDefault(LockscreenPrivacy)、Language 处理。
证据：src/main.cpp:551-614 与 :708-715 逐分支对比。
建议：抽出统一的 reloadAllFromConfig() 供 watcher 和 reloadRequested 共用，并统一只 reparse 一次（可与 #12 一起改）。
验证：用 glassosdctl 或手改配置后跑 reload 命令，确认音效、规则、QuietWhileBusy、锁屏隐私全部生效。

### #8 [P2] MPRIS 播放控制仍同步构造接口

问题现象：call() 每次点击都 new QDBusInterface（src/mpriscontroller.cpp:455-456），构造函数同步 Introspect；播放器卡顿时按钮点击阻塞 UI 线程。
证据：src/mpriscontroller.cpp:450-458。
建议：构造 QDBusMessage::createMethodCall(m_service, kPath, kPlayerIface, method) 后 QDBusConnection::sessionBus().asyncCall(msg, kQueryTimeoutMs)。
验证：挂起播放器后点击播放/下一首，界面仍可交互。

### #9 [P2] MPRIS 幽灵播放器竞态

问题现象：初始 ListNames 异步返回后直接 addPlayer（src/mpriscontroller.cpp:178-181）；若播放器在 bus 处理请求后、回复到达前退出，NameOwnerChanged 先执行 removePlayer，随后 ListNames 回复又把它加回并创建 watcher，此后不再有事件移除。updateActivePlayer() 在无偏好时选 m_players.first()（:251），available() 为真但属性查询全部失败。
证据：src/mpriscontroller.cpp:170-184、187-201、251。
建议：ListNames 回调中异步 GetNameOwner 校验后再 addPlayer；或 updateActivePlayer 时校验 owner 并清理。
验证：mock 服务快速启动退出，确认 m_players 不留残余。

### #10 [P2] AppCatalog reload 同步扫描桌面目录

问题现象：reload() 在 UI 线程调用 scanDesktopDirs（src/appcatalog.cpp:63-64），后者遍历 ApplicationsLocation 下每个 .desktop 并逐个 new QSettings 解析 INI（:134-177）。桌面条目多或磁盘慢时打开配置页会卡顿，且每次打开都全量重扫。
证据：src/appcatalog.cpp:61-68、134-177。
建议：把扫描移到工作线程（QSettings 在工作线程内创建），结果回 UI 线程赋值；或按目录 mtime 缓存。
验证：构造大量 .desktop 文件后用 QElapsedTimer 测量 reload() 占用 UI 线程时间显著下降。

### #11 [P2] 规则重复加载

问题现象：AppSettings 保存后 sync() 并 emit rulesChanged（src/appsettings.cpp:93-96），main.cpp:538-544 立即 server->loadRules + history->reloadRules；同一写入也触发 KConfigWatcher::configChanged，经 main.cpp:573-576/610-613 再执行一遍 loadRules + reloadRules。
证据：src/appsettings.cpp:93-96；src/main.cpp:538-544、573-576、610-613。
建议：只保留一条刷新路径（例如 rulesChanged 只更新内存状态/写配置，统一由 watcher 刷新），或写入时临时抑制 watcher。
验证：在设置页保存一条规则，确认 loadRules/reloadRules 各只调用一次。

### #12 [P2] 配置重复 reparseConfiguration

问题现象：KConfigWatcher 回调在 src/main.cpp:580 先 reparse 一次，notifications 分支的 applySettings()（:388）又 reparse；启动时 :401 也在刚 openConfig 后再次 reparse。
证据：src/main.cpp:388、401、580。
建议：由调用方负责 reparse，applySettings 不再调用 reparseConfiguration()；启动路径直接读已加载配置。
验证：改一次 Notifications 配置，计数确认 reparse 只发生一次。

### #13 [P2] 通知 tick 定时器条件仍偏宽

问题现象：syncTickTimer() 只检查 m_displayed/m_waiting 非空（src/notificationmodel.cpp:773-783）；当屏幕上是 timeoutMs<=0 的常驻通知、全部处于 hover 暂停（:827-836 跳过）、或 m_userIdle 为真（:821 直接 return）时，250ms 定时器仍持续唤醒。另 :808-816 每 tick 遍历清理 m_recentByGroup。
证据：src/notificationmodel.cpp:773-783、802-841。
建议：wanted 改为“存在未关闭、timeoutMs>0、未被 hover 且非 idle 的显示通知”，或按最近到期时间动态设 interval；空闲恢复时重启同步。
验证：仅显示一条 critical(timeout=0) 通知时 2 秒内 tick 次数为 0；悬停和空闲同理；普通通知仍按时过期。

### #14 [P2] 图标缓存遗漏路径图标与持锁渲染

问题现象：requestPixmap 对绝对路径/file: 图标在 src/iconprovider.h:89-104 提前 return，未写入 m_cache，每次请求都重新读盘解码；同时 :46 的 QMutexLocker 一直持有到函数结束，含 QIcon 解析与 SVG 渲染，其他线程查缓存也会等待。
证据：src/iconprovider.h:46、64-72、89-104、154-161。
建议：路径分支结果也插入缓存（key 可并入文件 mtime）；锁内完成 epoch 检查与缓存查询后释放锁再渲染，最后加锁插入。
验证：历史列表反复滚动，路径图标请求只解码一次；切换主题后旧图不残留。

### #15 [P2] 面板关闭时 always_collapsed 清理遗漏重建

问题现象：setPanelOpen(false) 先做唯一一次 rebuild（src/historymodel.cpp:419-423），之后 :430-436 才从 m_expanded 删除 always_collapsed 组的展开，且没有再次 rebuild；当 m_filter 为空且无已应用搜索时根本不 rebuild，屏幕行仍显示展开态，与 isCollapsed()（:583-599）不一致。
证据：src/historymodel.cpp:410-437、583-599。
建议：把 always_collapsed 清理移到 :419 之前，记录是否改变了展开态，再决定是否 rebuild。
验证：展开一个 always_collapsed 组，关闭再打开面板，该组应处于折叠态；补 tst_historymodel 用例。

### #16 [P2] 音频事件顺带查询亮度

问题现象：pactl subscribe 的 sink/source 事件启动 m_debounce（src/systemcontrols.cpp:143-144），超时连接到 refresh()（:46），而 refresh() 无条件同时调 refreshVolume() 和 refreshBrightness()（:181-185），每次音频变化都额外派生 brightnessctl。
证据：src/systemcontrols.cpp:46、143-144、181-185。
建议：音频防抖槽只调用 refreshVolume()；亮度只由定时轮询刷新或增加标志位。
验证：pwctl/pactl 改变音量，确认不产生 brightnessctl 进程。

### #17 [P2] BusyWatcher 未启用仍查询且不跟踪服务上线

问题现象：main.cpp:465-467 先 new BusyWatcher 再 setEnabled()，构造函数（src/busywatcher.cpp:28-34）无论 QuietWhileBusy 是否开启都会注册 HasInhibitChanged 并查询一次 HasInhibit；且未监听 NameOwnerChanged，若服务稍后注册，状态可能停留在未抑制。
证据：src/busywatcher.cpp:28-34、48-73；src/main.cpp:465-467。
建议：未启用时不发起查询/忽略回调；监听总线 NameOwnerChanged，在服务出现时重新查询。
验证：QuietWhileBusy=false 时抓 D-Bus 日志无 HasInhibit 调用；服务延迟启动后仍能收到状态变化。

### #18 [P2] SoundPlayer 非 canberra 路径硬编码

问题现象：非 canberra 分支默认文件写死 /usr/share/sounds/freedesktop/stereo/%1.oga（src/soundplayer.cpp:150-152），忽略 XDG_DATA_HOME/XDG_DATA_DIRS，且每次 play 都 QFileInfo::exists（:153）。
证据：src/soundplayer.cpp:146-158。
建议：用 QStandardPaths::locate 在 XDG 数据目录解析一次并缓存路径。
验证：把声音文件放到 XDG_DATA_HOME 下确认能播放；一次进程生命周期内只解析一次。

### #19 [P2] 新增 i18n 标签缺少翻译条目

问题现象：qml/NotifyConfigView.qml:1227、1398 已改为 i18n("ThemeFile")、i18n("AccentColor")，但 po/zh_CN/glassosd.po 与 po/en/glassosd.po 中没有这两个独立 msgid（grep '^msgid "ThemeFile"$' / '^msgid "AccentColor"$' 无结果），中文界面仍回退显示英文；另外 :1218 已有 i18n("Theme file")，与 "ThemeFile" 用词不一致。
证据：qml/NotifyConfigView.qml:1218,1227,1398；po/zh_CN/glassosd.po:475（仅有 Theme）。
建议：统一用词，补 ThemeFile/AccentColor 两条 msgid 与中文翻译后重新生成/安装翻译。
验证：Language=zh_CN 打开外观页，两项显示中文。

### #20 [P2] 小型清理

问题现象：ButtonsModel::setTargets() 每次调用都 connect doNotDisturbChanged 而不清理旧连接（src/buttonsmodel.cpp:59-71），多次调用会重复发射 dataChanged；NotificationModel::setHovered() 每次 hover 进出都写 qDebug（src/notificationmodel.cpp:591），常驻运行产生日志噪音。
证据：src/buttonsmodel.cpp:59-71；src/notificationmodel.cpp:585-594。
建议：保存 QMetaObject::Connection 并在重设前 disconnect，或使用 Qt::UniqueConnection；hover 日志改 qCDebug 分类或移除。
验证：调用两次 setTargets 后 DND 切换只触发一次 dataChanged；正常运行时无 hover 日志。

## 5. 已解决项（旧报告 #1–#12）

- 旧 #1 控制中心同步轮询：已修复。src/systemcontrols.cpp:73-117 异步 QProcess + QTimer 超时 kill；:21 轮询降为 5000ms 且 :156 仅 setPolling(true) 启动；:134-148 pactl subscribe + 40ms 防抖；:99-101,285-308 缓存亮度最大值；同一值最多一个在途查询 + dirty 合并（:194-199,278-283）。
- 旧 #2 按钮模型 data() 同步命令：已修复主问题。src/buttonsmodel.cpp:152-194 data(ActiveRole) 只读缓存；:222-253 异步 nmcli、:261-297 异步 rfkill；:47-54,400-419 PropertiesChanged 直接解析；:338-368 异步属性读取。残留见本轮 #3、#4、#6、#20。
- 旧 #3 MPRIS 同步 D-Bus：已修复主问题。src/mpriscontroller.cpp:66-90 异步属性读取 + 500ms 超时；:96-131 每播放器 watcher + :398-448 解析信号参数；:136-185 增量维护播放器 + 异步 ListNames；:159-185 用序号丢弃过期回复。残留见本轮 #8、#9。
- 旧 #4 AppCatalog 进程竞态与 O(n²) 去重：已修复。src/appcatalog.cpp:70-78 旧进程 disconnect + kill + deleteLater；:85-95 回调捕获 QPointer 并校验；:70,99 成员 QTimer 超时并 stop；:110-114 改用 QSet。残留同步扫描见本轮 #10。
- 旧 #5 历史模型全量 reset：已修复主问题。src/historymodel.cpp 搜索 150ms 防抖，折叠使用 rebuildGroup 局部更新（:675-748），并在 rebuild 内先过滤收集。残留见本轮 #1、#15。
- 旧 #6 配置热路径重复读取 KConfig：已修复主问题。src/main.cpp:442-455,550-614 按 group 分流，SoundPlayer 播放路径 :110-158 不再读 KConfig。残留见本轮 #7、#11、#12。
- 旧 #7 BusyWatcher 同步 HasInhibit：已修复。src/busywatcher.cpp:53-58 asyncCall + 1000ms 超时；:60-65 m_refreshSeq 丢弃过期回复；:75-95 失败日志 30s 限频。残留见本轮 #17。
- 旧 #8 NotificationModel 常开 250ms 定时器：已修复主问题。src/notificationmodel.cpp:773-783 syncTickTimer() 在 displayed/waiting 为空时停表。残留见本轮 #13。
- 旧 #9 SoundPlayer 每次 findExecutable：已修复。src/soundplayer.cpp:64-80,110-122 只在 m_playerExe 为空时解析一次并缓存。残留见本轮 #18。
- 旧 #10 启动 msleep 轮询 Wayland socket：已修复。src/main.cpp:141-237 改 inotify_add_watch + poll（:154-165,208-224），失败回退 50ms 起、上限 500ms 指数退避（:174,228-234），保留 10s 超时。
- 旧 #11 IconProvider 无缓存：已修复主问题。src/iconprovider.h:30-40,42-72,154-161 增加 QCache（maxCost 200）+ 主题/DPI epoch 失效 + 命中返回。残留见本轮 #14。
- 旧 #12 NotifyConfigView 三处标签未 i18n：QML 侧已修复。qml/NotifyConfigView.qml:1110,1227,1398 已包 i18n()。翻译条目缺失见本轮 #19。

## 6. 已看过但不建议改的部分

- src/portalbackend.cpp 与 src/portalserver.cpp:59-69：portal 后端已对路径、fd 大小（kMaxFdBytes 8MiB）、memfd 回绕和声音缓存（上限 64）做了边界与上限控制，审计未发现需要立刻改的点。
- src/jobviewmonitor.cpp：已有 wantedKeys 白名单、maxJobs/maxPending 上限与 256 个字典条目保护，再压缩或加缓存收益很小。
- src/jsonstore.h：使用 QSaveFile 原子写并在损坏时保留 .corrupt 备份，已覆盖掉电/半写场景，不建议改成手写文件读写。
- src/surfacewindow.cpp:45-98 的 roundedRegion()：按扫描线构造内接圆角 QRegion 是刻意设计（:59-82 注释说明了原因），只在窗口 geometry 变化时重算，不属于热路径；setPanelRegion（:201-231）已用 m_dirty + singleShot(0) 合并往返。
- src/fnlockwatcher.cpp:14,29-37,56-62：sysfs 的 fn_lock 属性没有变更通知机制，400ms 轮询是必要代价；降到 1s 会牺牲 Fn 锁指示及时性，暂不建议动。
- src/theme.cpp:190-203 的 color()/lookup() 每次解析 key 与颜色串，但主要在首次绑定/主题重载时成批触发，暂列为低收益备选，未列入建议表。
- 其余扫描无新问题的文件：src/rules.cpp、src/themeconfig.cpp、src/notifyconfig.cpp、src/snoozestore.cpp、src/portalrelay.cpp、src/lockwatcher.cpp、src/notifyimageprovider.h、src/osdmonitor.cpp。

## 7. 验证记录

- 分支：`git checkout -b review/optimization-20261223`（从 main 签出，签出前 `git status --porcelain` 为空），EXIT 0。
- 构建：`cmake --build build -j$(nproc)`，EXIT 0（仅生成 ts/mo 翻译，无编译错误）。
- 测试：`ctest --test-dir build --output-on-failure`，16/16 passed，EXIT 0。
- 已用 grep/read 复核：po 中缺少 "ThemeFile"/"AccentColor" 独立 msgid（grep 无结果）；本报告引用的关键行号均已对照当前文件内容核对。
- 收尾 `git status --porcelain`：仅本报告文件修改（提交后为空）。

## 8. 未验证项

- 未在真实 Wayland 合成器/Plasma 会话中运行程序；#1–#20 的 UI 卡顿、耗电、竞态收益均为静态代码审查结论，未做实测或 profiler 测量。
- 未执行 SIGSTOP/慢服务/假 PATH 等手测（对应旧 #1–#4 验证方式）；本轮只确认了构建与现有 16 个 ctest 全部通过。
- 新增的异步/定时器路径没有新增针对性单元测试；现有测试未覆盖 MPRIS、ButtonsModel、SystemControls、TrayIcon、IconProvider、BusyWatcher 的运行时行为。
- docs/ 与翻译源文件只检查了与本报告相关的行，未通读全部文档。

## 9. 执行记录（2026-12-23）

已在分支 `review/optimization-20261223` 上实现第 3 节全部 20 条建议，并补充回归测试。

- #1/#15 `src/historymodel.{h,cpp}`：视图重建/折叠不再启动保存定时器，数据变更路径显式 `scheduleSave()`；`setPanelOpen(false)` 先清理 always_collapsed 展开态再按需重建。`tests/tst_historymodel.cpp` 新增 `viewOperationsDoNotRewriteStore`、`closingCentreFoldsAlwaysCollapsedGroup`。
- #2 `src/trayicon.{h,cpp}`：缓存 `TrayBadge`，由 KConfigWatcher 的 Appearance/空 group 分支刷新，`refresh()` 不再解析配置。
- #3/#4/#6/#20 `src/buttonsmodel.{h,cpp}`：移除 `QDBusInterface` 改为异步消息；`setPolling()` 接面板 visible 且打开即刷新；wifi/蓝牙 dirty 合并、power Get/Set 独立序号且失败必记日志；`setTargets()` 先断开旧 DND 连接。`qml/HistoryPanel.qml` 调用 `ButtonsModel.setPolling(visible)`。
- #5/#16 `src/systemcontrols.{h,cpp}`：程序+参数直接启动，音量/亮度 60ms 尾沿合并，Set 在途互斥 + 序号丢弃旧读数；音频防抖与静音切换只刷新音量。
- #7/#11/#12 `src/main.cpp`：统一 `reloadAllFromConfig()` 与分项重载，配置只 reparse 一次；保存规则时以短时抑制标记跳过自身 watcher 回调。
- #8/#9 `src/mpriscontroller.{h,cpp}`：播放控制改用异步消息；ListNames 结果先异步校验 NameOwner 再添加播放器。
- #10 `src/appcatalog.{h,cpp}`：桌面目录扫描移到 QThreadPool，按 `m_scanSeq` 丢弃过期结果，systemd 单元单独维护并重建服务列表。
- #13 `src/notificationmodel.cpp`：tick 仅在存在等待中或可过期且未悬停/未关闭/非空闲的显示通知时运行；coalesce 超 64 组时清理过期时间戳。
- #14 `src/iconprovider.h`：路径图标按 mtime+size 缓存，锁内查缓存、锁外渲染，失败日志集合加锁。
- #17 `src/busywatcher.{h,cpp}`：未启用不查询；启用时立即刷新，监听 NameOwnerChanged 处理服务上下线。
- #18 `src/soundplayer.{h,cpp}`：`QStandardPaths::locate` 解析 freedesktop 音效并缓存。
- #19 `po/{zh_CN,en}/glassosd.po`：补 `ThemeFile`、`AccentColor` 独立 msgid 及中文翻译。
- #20 `src/notificationmodel.cpp`：hover 日志仅在 `QT_DEBUG` 下输出。

验证：`cmake --build build -j$(nproc)` EXIT 0（无 warning）；`ctest --test-dir build --output-on-failure` 16/16 通过（`tst_historymodel` 25→27 用例）；`git diff --check` EXIT 0。未在真实 Wayland/Plasma 会话中做 UI 与进程派生手测，第 8 节所列运行时验证限制仍然适用。
