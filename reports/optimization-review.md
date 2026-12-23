# glassosd 优化审查报告

审查范围：src/（32 个 .cpp 及头文件）、qml/（15 个 .qml）、CMakeLists.txt、tests/（16 个测试文件）、docs/ 目录。基线 commit 9aa9290，分支 main，开始前工作区干净。本报告只读审查，未改动任何已跟踪文件。

## 1. 摘要

整体上代码的防御性做得不错：D-Bus 超时、JSON 原子写、图片与 fd 边界、测试覆盖（16/16 通过）都比较完整，没有发现必须立刻重写的大模块。最该先做的三件事是：**把 UI 线程上的同步 QProcess/QDBus 调用改成异步**（控制中心轮询、按钮面板、MPRIS、BusyWatcher，对应 #1、#2、#3、#7），**修掉应用目录刷新时的进程竞态**（#4），以及**降低历史模型全量重建和配置热路径的重复读取**（#5、#6）。其余为低成本的 P2 打磨项。

## 2. 建议清单表

| 编号 | 优先级 | 位置（文件:行） | 问题 | 建议做法 | 代价与风险 |
|---|---|---|---|---|---|
| 1 | P0 | src/systemcontrols.cpp:20,54-65,102-155 | 面板可见时每 1.5s 在 UI 线程同步跑 wpctl/pactl/brightnessctl（最多 5 次 waitForFinished(400)） | 改异步 QProcess + 超时；缓存亮度最大值；轮询降为兜底 | 中低，约 80–150 行；需处理异步回调乱序与关闭时取消 |
| 2 | P0 | src/buttonsmodel.cpp:120-133,146-163,179-205 | data(ActiveRole) 同步跑 nmcli/rfkill、同步建 QDBusInterface 读属性 | data() 只返回缓存，后台异步刷新并 emit dataChanged | 低，约 60–100 行；需定义未知态与刷新周期 |
| 3 | P1 | src/mpriscontroller.cpp:28-43,79-82,86-135 | 任意播放器 PropertiesChanged 都触发同步 D-Bus 读取（每次 500ms×N） | 解析信号参数或用 QDBusPendingCallWatcher；增量维护播放器 | 中，约 100–150 行；异步回复需处理乱序 |
| 4 | P1 | src/appcatalog.cpp:53-86,96-110 | reload 旧进程未 disconnect，旧 2s 定时器会 kill 新进程，finish 回调读错当前进程 | 用 QPointer 绑定本次进程，保存并 stop 旧定时器，去重改 QSet | 低，约 30–50 行；注意旧进程清理顺序 |
| 5 | P1 | src/historymodel.cpp:326-340,417-540 | 每次搜索输入/折叠都整模型 reset 并重建全部行 | 搜索防抖；折叠局部更新；避免重复过滤 | 中，约 60–120 行；需保持视图定位与分组语义 |
| 6 | P1 | src/main.cpp:377-394,486-529 | 每次播放音效重读 KConfig；KConfigWatcher 对所有 group 无条件 applySettings + appearance->reload | 按 group 过滤后只执行对应刷新，音效设置缓存 | 低，约 20–40 行；保留空 group 全量刷新兜底 |
| 7 | P1 | src/busywatcher.cpp:54-63 | 构造及信号回调里同步 HasInhibit，无超时（默认约 25s） | 改异步调用 + 1s 超时，构造时不阻塞 | 低，约 30 行；初始短暂按未抑制处理 |
| 8 | P2 | src/notificationmodel.cpp:28-44,790 | 250ms 定时器无条件常开，无通知时也持续唤醒 | 仅当有显示/排队通知时启停，或按最近到期时间调整间隔 | 低，约 15–30 行；防漏启停导致不过期 |
| 9 | P2 | src/soundplayer.cpp:101-150 | 每次播放都 findExecutable，尽管 haveBackend() 已判断过 | 首次解析可执行文件路径并缓存 | 低，约 15–25 行；安装/卸载播放器后需重查或重启 |
| 10 | P2 | src/main.cpp:133-172 | 启动时在 QApplication 前同步 msleep(250) 轮询 Wayland socket，最长 10s | 改用 inotify/QFileSystemWatcher 或更细粒度退避等待 | 低，约 20–40 行；保留轮询兜底 |
| 11 | P2 | src/iconprovider.h:32-119 | requestPixmap 无缓存，每次请求重走主题解析与渲染 | 加 QCache<QString, QPixmap> 按 id+尺寸缓存，主题变化清空 | 低，约 20–30 行；注意主题/DPI 变化失效 |
| 12 | P2 | qml/NotifyConfigView.qml:1110,1227,1398 | "Theme"/"ThemeFile"/"AccentColor" 三处标签硬编码英文，未 i18n | 改为 i18n(...) 并补翻译条目 | 极低，3 行 + 翻译；无风险 |

## 3. 逐条说明

### #1 [P0] 控制中心同步轮询阻塞 UI 线程

问题现象：面板可见期间 m_poll 每 1500ms 触发 refresh()，run() 在 UI 线程同步执行 `/bin/sh -c` 调用 wpctl/pactl/brightnessctl，pactl 路径一次刷新会跑 3 次（音量、静音等），亮度再跑 2 次（g 和 m），每次最长 waitForFinished(400)。音频服务卡顿或 pactl 响应慢时，中心面板会明显掉帧。
证据：src/systemcontrols.cpp:20（1500ms 间隔）、:54-65（run 同步 waitForFinished(400)）、:102-155（refresh；:112 wpctl、:123-128 pactl、:137-138 brightnessctl -m g/-m m）。
建议：把 run() 改成 QProcess 异步调用 + QTimer 超时，回调里更新成员并 emit 信号；brightnessctl -m m 的最大值缓存，不必每次重查；已有 `pactl subscribe` 推送，轮询降为低频兜底（如 5s）。
验证：用 SIGSTOP 挂起 pactl 后打开/操作控制中心，界面仍可点击滑动；或在 read-only 分支加调试计时确认 UI 线程单次 refresh 不再等待进程；现有 ctest 无此模块测试，需手测。
代价与风险：中低，约 80–150 行；异步回调可能乱序，setPolling(false) 时需取消在途查询并防止悬空指针。

### #2 [P0] 按钮面板 data() 中同步执行外部命令与 D-Bus

问题现象：QML 读取 ActiveRole 时，data() 直接调用 wifiOn()/bluetoothOn()，内部用 readProcess() 同步 nmcli/rfkill 并 waitForFinished(400)；profilesInterface() 每次新建 QDBusInterface 并同步调用 property()。QML 绑定重算频繁，易在打开面板时卡住 UI 线程。
证据：src/buttonsmodel.cpp:120-133（data 调 wifiOn/bluetoothOn/powerProfile）、:146-163（profilesInterface 每次新建接口并同步 property）、:179-205（readProcess 与命令构造）。
建议：ActiveRole 只返回缓存成员（如 m_wifiOn/m_btOn/m_powerSaver），后台用 QProcess 异步查询后 emit dataChanged；复用 profiles 的 QDBusInterface 成员，属性改异步读取或监听 PropertiesChanged。
验证：挂起 nmcli 后打开按钮面板，界面应仍可交互且显示上次缓存值；为缓存状态机补单元测试（可参考 tests/tst_appsettings.cpp 的编译方式，在 tests/CMakeLists.txt 中引用按钮模型源）。
代价与风险：低，约 60–100 行；需要定义查询失败时的未知/回退状态与刷新周期，避免高频轮询。

### #3 [P1] MPRIS 属性变化触发同步 D-Bus 读取

问题现象：PropertiesChanged 以空 service 连接，任何播放器的信号都会触发 refresh()；refresh() 内部同步读 PlaybackStatus、Metadata（含 readMetadata）、Identity，findPlayer() 还逐个遍历已注册服务并同步 readProperty，单次最长 500ms×N，播放器卡顿时 UI 线程冻结。
证据：src/mpriscontroller.cpp:28-43（QDBus::Block, 500）、:79-82（空 service 连接 PropertiesChanged）、:86-135（findPlayer 循环与 refresh 的同步读取）。
建议：PropertiesChanged 槽直接解析信号参数（Metadata/PlaybackStatus/Identity 已在参数中），或改 QDBusPendingCallWatcher 异步读取；用 NameOwnerChanged 增量维护播放器列表，首次扫描也异步化。
验证：dbus-run-session 下起 mock MPRIS 服务并触发 PropertiesChanged，主线程无阻塞；或在 readProperty 处打时间戳确认单次调用不进入事件循环阻塞。当前 tests/ 下无 mpris 测试。
代价与风险：中，约 100–150 行；异步回复需按玩家名合并顺序，避免旧响应覆盖新状态。

### #4 [P1] AppCatalog 刷新竞态与 O(n²) 去重

问题现象：reload() 仅对旧 m_systemctl 调 deleteLater()，没有 disconnect/kill；旧进程 finished 回调调用 finishSystemdScan()，读取的是当前 m_systemctl。另外每次 reload 都安排 2000ms 的 singleShot，若 2 秒内再次 reload，旧定时器会 kill 掉新启动的进程。finishSystemdScan 用嵌套 toMap 去重，复杂度 O(n²)。
证据：src/appcatalog.cpp:53-86（:62-65 旧进程清理、:72-74 回调读 finishSystemdScan、:81-85 singleShot kill 当前 m_systemctl）、:96-110（去重循环）。
建议：把本次 QProcess 用 QPointer 捕获进回调，只处理自身结果；reload 开头 disconnect 并 kill 旧进程；singleShot 改成成员 QTimer 并在每次 reload 时 stop/restart；去重改用 QSet<QString>。
验证：连续触发两次刷新（快速点刷新或测试中调用两次 reload），结果正确且第二个进程不被旧定时器杀死；在 tests/tst_appcatalog.cpp 增加时序用例。
代价与风险：低，约 30–50 行；需注意 deleteLater 与 lambda 生命周期，避免回调访问已销毁对象。

### #5 [P1] 历史模型搜索/折叠时全量 reset 重建

问题现象：setSearch() 每次文本变化直接 rebuild()；rebuild() 以 beginResetModel/endResetModel 重建全部 Row，每次折叠切换、新记录 arrival 也走同一路径。默认上限 200 条历史下，逐字符输入搜索会反复销毁并重建列表委托，造成输入卡顿；同时行数据整份复制。
证据：src/historymodel.cpp:326-340（setSearch）、:417-540（rebuild，:419 beginResetModel、:537 endResetModel）。
建议：在 C++ 侧对 setSearch 做约 150ms 防抖（或 QML 输入框加 Timer）；折叠/展开只改变可见行时用 dataChanged 或局部 insert/remove；rebuild 内先做一次过滤收集再 reset，避免循环中重复 matchesSearch。
验证：构造 200 条历史，连续输入关键词，用 QElapsedTimer 或 Qt Quick profiler 对比 rebuild 次数与帧时间；在 tests/tst_historymodel.cpp 增加 "setSearch 防抖/重置次数" 类测试（需先引入对应注入点）。
代价与风险：中，约 60–120 行；改局部更新时要保持当前视图定位、分组头与 collapsible 语义一致。

### #6 [P1] 配置热路径重复读取 KConfig

问题现象：每次播放通知/OSD 音效前都调用 applySoundSettings() 重新读 [Sounds] 配置；main 的 KConfigWatcher 回调对所有 group 变化都先执行 applySettings()、history->setNewestFirst、appearance->reload()，之后才判断本 group 是否影响 theme/rules，导致改无关配置也触发全量刷新。
证据：src/main.cpp:377-394（音效前 applySoundSettings）、:486-529（watcher 回调无条件 applySettings 与 appearance->reload，:510-523 才做 group 过滤）。
建议：watcher 回调先按 group 名字分流（空串/Notifications/Appearance/Sounds/Rule*/Focus*），再执行各自刷新；音效配置仅在 Sounds 或空 group 变化时更新，播放路径直接读已缓存成员，不再重读 KConfig。
验证：用 kwriteconfig6 修改一个无关 group 的键，在 applySettings 与 appearance->reload 处加临时计数确认不再触发；修改 Appearance/ThemeFile/Rule 后仍即时生效；现有 tst_appsettings/tst_themeconfig 回归。
代价与风险：低，约 20–40 行；保留空 group 或未识别 group 的全量刷新，避免漏掉未知调用方。

### #7 [P1] BusyWatcher 同步 HasInhibit 无超时

问题现象：refresh() 用 QDBusInterface::call("HasInhibit") 同步调用且未传超时（默认约 25s）。它在构造函数与 HasInhibitChanged 回调中调用，若会话总线上服务无响应，会阻塞启动或 UI 线程。
证据：src/busywatcher.cpp:54-63（构造函数路径见同文件 :22 起的接口创建与连接）。
建议：改用 QDBusConnection::asyncCall 或 QDBusPendingCallWatcher，并指定 1000ms 超时；构造时不要同步等待，结果回来前按未抑制处理，超时日志限频。
验证：dbus-run-session 下启动一个不回复 HasInhibit 的 mock 服务，构造 BusyWatcher 应在约 1s 内返回且不阻塞事件循环；正常服务仍能收到状态变化。
代价与风险：低，约 30 行；初始短暂状态可能为 false，避免在超时后重试风暴。

### #8 [P2] NotificationModel 常开 250ms 定时器

问题现象：构造函数无条件 m_tick.start()（250ms），即使没有显示中或排队中的通知也持续触发 expireTick()，作为常驻守护进程会持续唤醒 CPU；expireTick 内部还会遍历当前显示列表。
证据：src/notificationmodel.cpp:28-44（:44 m_tick.start()）、:790（expireTick 实现入口）。
建议：只在 m_displayed 非空或 m_waiting 非空时启动定时器，在 insert/update/finishClose 等路径统一维护启停；或按最近到期时间动态设置下一次 interval。
验证：无通知时用日志/计数器确认 2 秒内 tick 次数为 0，收到通知后恢复；在 tests/tst_notificationmodel.cpp 添加空闲不触发 tick 的用例。
代价与风险：低，约 15–30 行；风险是某条路径漏启停导致通知不过期，需覆盖 hideForCentre/清除/锁屏等分支。

### #9 [P2] SoundPlayer 每次播放重复查找可执行文件

问题现象：play() 每次调用 QStandardPaths::findExecutable 查找 canberra-gtk-play/paplay/pw-play，而 haveBackend() 已在 backend 缓存阶段做过同样判断；每条通知和每次 OSD 都会多次扫描 PATH。
证据：src/soundplayer.cpp:101-150（:118 与 :142 的 findExecutable）、:67-69（haveBackend 缓存）。
建议：构造或首次播放时解析一次并缓存可执行文件路径（及对应播放参数），play() 直接使用缓存；仅在缓存为空且需要播放时重查一次。
验证：在 PATH 前置假 canberra-gtk-play 脚本并记录调用次数，确认一次运行只解析一次；单元测试可验证首次解析后修改 PATH 不影响本次实例（或按约定重查）。
代价与风险：低，约 15–25 行；安装/卸载播放器后需重查或重启进程。

### #10 [P2] 启动阶段同步 sleep 轮询 Wayland socket

问题现象：WAYLAND_DISPLAY 为空时，在 QApplication 构造前用 while 循环 + QThread::msleep(250) 轮询 XDG_RUNTIME_DIR 下的 wayland-* socket，最长 10 秒。冷启动时通常很快，但最坏情况下进程启动被拖慢，且 CPU 轮询不必要。
证据：src/main.cpp:133-172（:169 msleep(250)）。
建议：优先用 inotify（或 Qt 事件循环外的 QFileSystemWatcher 需先构造 QApplication，可调整顺序）等待目录事件，保留 50ms 指数退避轮询作为兜底；记录首次到 socket 出现的时间。
验证：清空 WAYLAND_DISPLAY 启动，用 time 确认 socket 已存在时延迟小于 200ms；无 runtime dir 时立即退出；10s 超时路径仍保留。
代价与风险：低，约 20–40 行；inotify 在少数文件系统不可用，轮询兜底不可删。

### #11 [P2] IconProvider 无图片缓存

问题现象：requestPixmap 每次请求都完整解析：绝对路径读图、QIcon::fromTheme、-symbolic 回退、尺寸裁剪后生成 QPixmap，没有任何按 id+尺寸的缓存。历史列表滚动、面板重绘时会重复渲染同一图标（尤其 SVG）。
证据：src/iconprovider.h:32-119。
建议：增加 QCache<QString, QPixmap>，key 由 id 与 requested 尺寸组成，限制条目数（如 200）；监听主题/缩放变化时清空（可把 Theme.revision 或 iconStyle 纳入 key）。
验证：打开历史列表反复滚动，在 requestPixmap 入口加临时计数确认重复请求命中缓存；切换主题/图标风格后旧图不残留。
代价与风险：低，约 20–30 行；缓存失效时机（主题切换、DPR 变化）需处理。

### #12 [P2] NotifyConfigView 三处标签未 i18n

问题现象：外观页的 "Theme"、"ThemeFile"、"AccentColor" 三处标签直接写成英文字符串，未包 i18n()，中文界面仍显示英文；同文件其余 153 处均已使用 i18n/翻译。
证据：qml/NotifyConfigView.qml:1110（"Theme"）、:1227（"ThemeFile"）、:1398（"AccentColor"）。
建议：分别改为 i18n("Theme")、i18n("ThemeFile")、i18n("AccentColor")，并在现有翻译流程中补充 zh_CN 条目。
验证：切换 Language=zh_CN 后打开外观页，三个标题显示中文；用 grep 搜索 qml/*.qml 中 text: " 后跟字母的常量，确认不再有新漏网。
代价与风险：极低，3 行加翻译条目；无风险。

## 4. 已看过但不建议改的部分

- src/portalbackend.cpp 与 src/portalserver.cpp:59-69：portal 后端已对路径、fd 大小（kMaxFdBytes 8MiB）、memfd 回绕和声音缓存（上限 64）做了边界与上限控制，审计未发现需要立刻改的点。
- src/jobviewmonitor.cpp：已有 wantedKeys 白名单、maxJobs/maxPending 上限与 256 个字典条目保护，再压缩或加缓存收益很小。
- src/jsonstore.h：使用 QSaveFile 原子写并在损坏时保留 .corrupt 备份，已覆盖掉电/半写场景，不建议改成手写文件读写。
- src/surfacewindow.cpp:45-98 的 roundedRegion()：按扫描线构造内接圆角 QRegion 是刻意设计（:59-82 注释说明了原因），只在窗口 geometry 变化时重算，不属于热路径。
- src/fnlockwatcher.cpp:14,29-37,56-62：sysfs 的 fn_lock 属性没有变更通知机制，400ms 轮询是必要代价；降到 1s 会牺牲 Fn 锁指示及时性，暂不建议动。

## 5. 未验证项

- 构建未重跑：仅使用已有 build/ 目录执行了 `ctest --output-on-failure`，16/16 通过（EXIT:0）；未执行 `cmake --build` 全量重编译。
- 未在真实 Wayland 合成器/Plasma 会话中运行程序，也没有用 SIGSTOP/慢服务实际复现 #1、#2、#3、#7 的 UI 卡顿，阻塞耗时均来自代码阅读与超时参数推断。
- #5、#8、#11 的性能/功耗收益未做基准或 Qt Quick profiler 测量，属静态推断。
- QML 方面只做了结构与关键字扫描及少量段落阅读（NotifyConfigView、HistoryPanel、NotificationCard 局部），其余交互路径未逐页核对。
- docs/ 仅列出文件名与行数，未通读 docs/compositors.md、docs/portal-routing.md、docs/troubleshooting.md 与 docs/zh-CN，文档与实现一致性未验证；翻译源文件（.po/.ts）未检查。
