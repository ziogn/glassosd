# 阶段 0/1 golden 旧格式样本与回归测试

本文件记录 notiHub 重写项目阶段 0（含阶段 1 初 theme/font 模块落地后的 API 级补充）的旧格式 golden 样本来源、脱敏方法、覆盖的格式点、与旧 C++/Qt 行为的预期差异、测试命令及已知风险。

- 测试文件：`crates/notihub-core/tests/tst_golden.rs`（32 个测试；含主题与字体的 API 级 golden）
- 样本目录：`crates/notihub-core/tests/fixtures/golden/`
- 关联 PRD：`docs/prd/PRD-notiHub重写与打包.md` 7.3 第 31 条、7.4「数据与格式」与「命名与路径映射」、8.4 阶段 0 退出标准
- 采集时间：2027-01-01；采集方式：只读读取当前用户的旧 glassosd 文件，未修改任何源文件

## 1. 样本来源（真实旧数据，只读采集）

下表路径均以 `$HOME` 占位，不包含真实用户名。

| 旧文件（`$HOME` 下） | 本机是否存在 | 样本文件 | 说明 |
| --- | --- | --- | --- |
| `.config/glassosdrc` | 存在（321 字节，2 个 section，17 个键） | `real/glassosdrc` | 原样复制；不含通知内容、路径或用户名 |
| `.config/glassosd/fonts.json` | 存在（951 字节，`version: 1`，panel/popup） | `real/fonts.json` | 原样复制；含中文/ASCII 字体族名与整数/浮点字段 |
| `.config/glassosd/themes/*.json` | **缺失**（本机无此目录） | 无 | 缺失情况已记录；主题格式由数据目录主题与 `boundary/themes/` 覆盖 |
| `.local/share/glassosd/themes/*.json` | 存在（11 个 JSON 文件） | `real/themes/*.json` | 原样复制；含 `_comment`、`@` 引用、`#rrggbb`/`rgba()`、bool/int/float/列表字段 |
| `.local/share/glassosd/history.json` | 存在（64 条记录） | `real/history.json`（原始顺序）、`real/history.canonical.json`（按到达时间倒序的规范写出） | 已脱敏，见第 2 节；64 条、12 个合成应用、5 条带 `repeats`、含空正文、长文本、Unicode/emoji、同时间戳与一对乱序时间戳 |
| `.local/share/glassosd/snoozed.json` | 存在（内容为 `[]`） | `real/snoozed.json` | 原样复制；非空/损坏/到期场景由 `boundary/snoozed/` 覆盖 |

本机真实旧数据未出现：`.config/glassosd/themes/`、门户大 id 历史、带 `actions`/内联图片/未知键的历史、非空 `snoozed.json`。这些由边界样本补齐，属未从真实数据验证项。

## 2. 脱敏方法

1. `glassosdrc`、`fonts.json`、11 个主题 JSON 不含应用名、通知正文、通知标题或用户路径，按原字节复制，仅改存放位置。
2. `history.json` 逐条重写敏感字段，保留全部格式特征：
   - `app` → `合成应用 NN`（按原应用名确定性映射，保留重复应用与分组关系，共 12 个）；
   - `desktopEntry` → `org.example.demoN`（空值保持为空）；
   - `icon` → `synthetic-icon-NN` 或 `/usr/share/icons/hicolor/scalable/apps/synthetic-NN.svg`（保留图标名与绝对路径两种形态）；
   - `summary` → `合成通知标题 NN`，每 7 条追加 ` ✨`（保留 Unicode）；
   - `body` → 合成正文：第 1 条含引号 `"`、反斜杠 `\`、制表符、换行与中文/emoji `🚀`；每 5 条为空字符串；其余为不同长度的重复片段（保留长文本、空值、转义与 Unicode）；
   - `id`、`at`、`urgency`、`repeats`、条目数量与原始顺序保持不变。
3. `real/history.canonical.json` 由脱敏后的 `real/history.json` 按 `at` 降序稳定排序生成（与 `HistoryModel::load` 的排序一致），作为写回字节基准；原始乱序样本保留用于验证读取排序。
4. 测试 `fixtures_contain_no_real_user_data` 扫描整个 golden 目录，禁止出现真实用户名、真实应用名、真实通知标题/正文及常见家目录绝对路径前缀等真实路径标记。为避免守卫本身泄露真实数据，真实标记以 FNV-1a 哈希清单保存（不含明文），当前用户名在运行时取 `$HOME` 的 basename 加入扫描；新增真实标记时需同步更新哈希清单。
5. 未写入仓库的内容：真实通知正文、真实通知标题、真实应用名、真实图标路径、真实桌面条目、真实用户名与家目录路径。主题注释中提到旧命令 `glassosdctl` 属于产品文案，不含用户数据。

## 3. 边界样本与覆盖点

### 配置（INI，`boundary/config/`）

| 样本 | 覆盖格式点 |
| --- | --- |
| `comments_unknown_quotes.ini` | `#`/`;` 注释、未知键、带引号值（去外层引号）、单/双反斜杠路径、中文与重音字符、`\uXXXX` 转义（解码为中文）、空值、`true/false/YES/off/maybe` 布尔、重复键、未知 section |
| `missing_section.ini` | section 前孤儿键（忽略）、缺失 `[Notifications]` section、只有部分 section |
| `empty_values.ini` | 空字符串值与缺省回退 |

### 字体（JSON，`boundary/fonts/`）

| 样本 | 覆盖格式点 |
| --- | --- |
| `missing_fields.json` | 仅 panel 少量字段；popup 缺失回退默认；`shared` 默认 true 时标题族镜像到正文；缺失 `version` |
| `unknown_fields.json` | 未知顶层/区域字段写回保留、非 ASCII 字体族、`shared=false`/`shared=true`、Unicode/emoji 族名、整数/浮点/布尔/数组字段 |
| `invalid_values.json` | 越界字号/字重/字距、含换行的族名、非法 fallback 数组、`shared` 非布尔、区域非对象 → 重置默认并报告错误 |

API 级覆盖（`font_reload_and_family_resolution_api`）：对 `real/fonts.json` 与 3 个 boundary 字体文件调用 `FontConfig::new`/`reload`/`panel`/`popup`/`region`/`family_list`/`font`，验证字段兼容、默认回退、错误信息与 revision 递增。

### 主题（JSON，`boundary/themes/`）

| 样本 | 覆盖格式点 |
| --- | --- |
| `missing_fields.json` | 仅 `accent`，其余字段缺失 |
| `unknown_fields.json` | 未知键与嵌套对象、非 ASCII `displayName`/`_comment`、`#abc`、`#rrggbbaa`、`rgba(...)`、`@accent` 引用、bool/int/float |

API 级覆盖（`theme_*` 5 个测试）：对 11 个真实主题与 2 个 boundary 主题调用 `Theme::load`/`Theme::from_json_str`/`lookup`/`color`/`num`/`str`/`flag`/`list`/`ThemeTokens::from_theme`/`parse_color`，验证回退、颜色与数值解析、`@` 引用深度/循环、错误 offset/line/column 以及加载候选顺序。

### 历史（`boundary/history/`）

| 样本 | 覆盖格式点 |
| --- | --- |
| `empty.json` | 空数组 |
| `empty_file.json` | 零字节文件（按空处理，不生成 `.corrupt`） |
| `duplicate_app.json` | 重复应用、字节相同条目折叠并累加 `repeats`、显式 `repeats`、`desktopEntry` 分组键 |
| `portal_big_id.json` | 门户大 id（`1<<31`、`1<<31+1`、`u32::MAX`）与普通 id，`max_loaded_portal_id` 分离 |
| `unknown_keys.json` | 未知键（`image-data`/`futureField`/`category`/`timeout`）与缺失字段默认值 |
| `corrupt.json`、`not_array.json` | 损坏 JSON 与非数组 JSON → 另存 `<name>.corrupt` 并返回空表 |

### 稍后提醒（`boundary/snoozed/`）

| 样本 | 覆盖格式点 |
| --- | --- |
| `missing_defaults.json` | 缺省字段（`urgency=0`、`timeout=-1`、空 actions）与完整 11 字段、`actions` 中文、键序/紧凑 JSON |
| `invalid_wake_at.json` | 无效/缺失/非字符串 `wakeAt` 被跳过，有效条目保留，不生成 `.corrupt` |
| `empty_file.json`、`corrupt.json` | 零字节按空处理；损坏 JSON 另存 `.corrupt` 并返回空表 |
| `due_and_future.json` | 已到期/未到期/带 `+08:00` 偏移的 `wakeAt`、`wake_due` 顺序与保存、`next_delay_ms` 上限钳制 |

## 4. 与旧 C++/Qt 行为的预期（已通过测试验证）

- **配置**：`#`/`;` 注释与未知键在单键写回时保留；section 与键顺序保持；重复键读取时后者生效、写回时折叠为单行并保留注释与未修改行的原始转义文本；缺失 section 写回时追加；空值可区分「键存在但为空」；布尔解析接受 `true/1/yes/on/false/0/no/off`（大小写不敏感），无法识别时用调用方默认值。读取按 KConfig 兼容超集解码：去掉匹配的外层双引号（单引号按普通字符），解码 `\s`/`\t`/`\n`/`\r`/`\\`/`\xHH`/`\,`/`\;`/`\"`/`\'` 以及有效 `\uHHHH`（含代理对）与 `\UHHHHHHHH`；未知/不完整转义（如 `\q`、`\U`、`\D`、`\u12`）原样保留，因此 fixture 中 `PathValue=C:\Users\Demo\theme.json` 的 `\t` 解码为制表符而 `\U`/`\D` 保留。
- **字体**：缺失/非法字段重置为默认并给出错误；`shared` 默认 true；共享模式下编辑 body 族名会作用到 title 并镜像回 body；未知字段在写回时保留；`version` 写为 1；写回为原子替换；字体解析按「已安装主字体 → 已安装 fallback → 系统字体」去重排序。
- **字体（API 级）**：`FontConfig::new(path)` 初始 `revision=1`，`reload()` 重读磁盘并令 revision 递增；真实 `fonts.json` 解析为 panel `title_size=20`/`title_weight=900`/`title_spacing=1.4`/`body_size=16`，popup `title_size=18`/`body_size=14`，`shared=true`；`unknown_fields.json` 保留未知字段且 `shared=false` 时 title/body 分离、`shared=true` 时标题族镜像到正文；`invalid_values.json` 返回含 `invalid` 的错误并重置默认；文件缺失/损坏分别返回含 `not found`/`not valid JSON` 的错误并重置默认；`family_list` 跳过未安装主/fallback 字体，按「主 → fallbacks → system」去重，共享模式 body 用 title 列表，未知 region 回退 panel、未知 role 按 body 解析；`font()` 的 `pixel_size=max(1, size+delta)`、`letter_spacing=(spacing-1.0)*0.1*pixel_size`（panel title `spacing=1.5`/`size=22` → `1.1`；`delta=-100` → `pixel_size=1`/`spacing=0.05`；body `spacing=1` → `0`）。
- **历史**：读取按 `at` 降序稳定排序，字节相同条目折叠并累加 `repeats`；写出为紧凑 JSON、键按字典序、`repeats` 仅在 `>1` 时写出、`at` 秒精度 UTC `Z`；`repeats` 与 `id` 原值保留；损坏/非数组文件另存 `.corrupt`；空/零字节文件不生成备份。
- **稍后提醒**：读取跳过无效 `wakeAt`；缺失字段按旧加载默认值（`urgency=0`、`timeout=-1`）；写出为紧凑 JSON、键按字典序、`wakeAt` 秒精度 ISO-8601；`wake_due` 先保存缩减后的列表再返回到期项，无到期项时不改写文件；`next_delay_ms` 钳制到 `[0, 1h]`。
- **迁移**：6 条映射与 PRD 7.4 一致；已映射文件逐字节复制并保留权限位（测试 `0o640`）；目标已存在时跳过且不覆盖；源目录中非 JSON、符号链接、子目录忽略并计数；单个条目失败（如源路径是目录）不阻断其他条目；坏 JSON 的已映射文件仍逐字节复制；旧文件全部保留原位；重复执行幂等。
- **主题（API 级）**：`Theme::load(requested, &ThemePaths)` 的空请求读 `config_dir/theme.json`，绝对路径直接加载，否则按搜索目录顺序先 `name.json` 后 `name`；11 个真实主题均 `loaded=true`、`name` 为文件名去 `.json`、`values` 与 JSON 原文相等；缺失主题 `loaded=false`、`errors` 为空并使用默认 tokens；坏候选记入 `errors` 并继续下一候选（靠前目录的合法候选优先）。`Theme::from_json_str` 对非对象返回 `NotObject`（offset/line/column 均为 0），对非法 JSON 返回 `InvalidJson`（offset 为字节偏移，line/column 来自 serde_json；样例 `{\n  "accent": "#fff",\n  "radius.card": ,\n}\n` 报 line 3、column 18、offset 指向 `,`）。`lookup` 扁平根键优先于嵌套点路径；`@key` 最多 `MAX_REF_DEPTH=8` 跳（8 跳成功、9 跳失败、循环返回 None），单字符 `@` 不解析；`list` 仅解析对象成员的 `@ref` 并丢弃 null/数组/对象成员，原始字符串/数字/布尔条目原样返回、不解析 `@ref`。`parse_color` 支持 `#rgb`/`#rrggbb`/`#rrggbbaa`/`rgb()`/`rgba()`/命名色，通道大于 255 钳制、负数 `rgba` 返回 None。`ThemeTokens::from_theme`：`glass.*` 覆盖 card/panel/osd.background，`link` 显式值优先否则用 `accent`，`accent_on` 缺省白，`glass.enabled` 缺省 true，`radius.card` 缺省 16、`radius.panel=radius.card+4`、`radius.chipRatio` 缺省 0.32、`radius.pill` 缺省 true、`motion.in=225`、`motion.out=195`、`blur.intensity` dark 0.92/light 1.12、`text.primary` dark `#f4f6f8`/light `#16181c`；真实 `glass-light` 有 2 个 `background.spots`、`glass.fallback=#F7F9FC`、`glass.card=rgba(255,255,255,0.62)`，`rose.control.edge="@glass.edge"` 解析为 `rgba(255,214,236,0.24)`；`luxury-dark` accent `#C9A86A`、`radius.card=12`；`nord` `radius.pill=false`、`font.family="JetBrains Mono"`。

## 5. 阶段 1 字段差异清单（评审状态）

下表逐条记录旧格式差异/风险、兼容性结论、是否阻断阶段 1 及评审状态。**「阶段1字段差异清单评审」需 lead 逐条给出「接受」或「要求修复」的结论并闭环；未闭环项不得视为阶段 1 完成。** 本次评审结果：D1/D2 已由 cfg 代理修复并经 golden 复核关闭；D3/D4/D6/D7 由 lead 接受；D5 由 lead 接受并记录为异常输入、阶段 1 不阻断、后续评估；仅 D3 仍以「KNOWN DIFFERENCE」注释固定 2 空格空白格式；D8 已由 lead 接受并关闭闭环。

| 编号 | 差异 / 风险（位置与最小复现） | 兼容性结论 | 是否阻断阶段 1 | 评审状态 |
| --- | --- | --- | --- | --- |
| D1 | 配置引号/转义未按 KConfig 解码（`config.rs` 的 `IniDoc::get`/`key_value`）。**已修复**：按兼容超集去外层双引号并解码 `\s`/`\t`/`\n`/`\r`/`\\`/`\xHH`/`\,`/`\;`/`\"`/`\'`/`\uHHHH`（含代理对）/`\UHHHHHHHH`，未知/不完整转义原样保留；fixture 中 `Quoted` → `bottom-left`、`DoubleBackslash` → `C:\temp`、`EscapedUnicode` → `中文`、`PathValue` 中 `\U`/`\D` 保留而 `\t` 解码为制表符。 | 兼容性：高风险已消除；读取语义与旧 KConfig 及兼容超集一致。 | 否（已修复） | **已修复并经 golden 复核关闭**（`config_boundary_comments_quotes_unicode_duplicates`、`config_escape_decoding_compat_superset`）。 |
| D2 | 配置重复键写回只更新最后一行（`config.rs` 的 `IniDoc::set`）。**已修复**：对 `Limit=4`/`Limit=9` 写入 `Limit=10` 后文件中只保留一行 `Limit=10`，原重复行折叠删除，其他键/注释/未修改行的原始转义文本保留。 | 兼容性：写回残留已消除；读取仍为最后值。 | 否（已修复） | **已修复并经 golden 复核关闭**（`config_write_preserves_comments_unknown_keys_and_escapes`）。 |
| D3 | 字体写回缩进为 2 空格（`font.rs` 的 `write_candidate` 使用 `serde_json::to_string_pretty`），旧 `src/fontconfig.cpp` 使用 `QJsonDocument::Indented`（4 空格）。 | 语义兼容，仅空白格式不同；未知字段保留正确。 | 否 | **lead 接受**（理由：与旧行为语义兼容）；测试固定 2 空格行为，若未来要求字节级兼容再改为 4 空格。 |
| D4 | 历史写回丢弃未知键（`HistoryEntry::to_json_value` 只写 8 个已知字段，`repeats` 条件写出），与旧 `HistoryModel::save` 一致。 | 与旧写出一致；风险是未来版本新增字段会被旧写入器丢弃。 | 否 | **lead 接受**（理由：与旧 `HistoryModel::save` 一致）；`history_boundary_unknown_and_missing_keys` 已固定。 |
| D5 | 历史 `id` 转换风险（`HistoryEntry::from_json_value` 使用 `json_i64(...) as u32`）：超 `u32` 或负值会截断回绕；样本只覆盖 `1<<31` 到 `u32::MAX`，未覆盖超界值。 | 风险：真实旧数据未出现；lead 记录 `id` 超出 `u32` 属于异常输入，阶段 1 不阻断，由 lead 后续评估。 | 否（异常输入，lead 接受） | **lead 接受并记录**（阶段 1 不阻断，后续评估是否加范围校验或显式保留语义）。 |
| D6 | 历史乱序输入写回会重排：`HistoryModel::load` 按 `at` 降序稳定排序，`real/history.json`（原始顺序）与 `real/history.canonical.json`（规范顺序）字节不同。 | 符合旧加载排序语义。 | 否 | **lead 接受**（理由：符合旧加载排序语义）。 |
| D7 | snooze 缺失 `urgency` 加载默认 0，而 `SnoozedNotification::default()` 为 1；旧加载默认 0。 | 兼容旧加载默认语义；需明确「加载缺省」与「新建默认」的区别。 | 否 | **lead 接受**（理由：与旧加载默认一致）。 |
| D8 | 主题/字体模块已落地：先前「`theme.rs` 占位」项关闭；11 个真实主题 + 2 个 boundary 主题、真实 + 3 个 boundary 字体文件的 API 级 golden 均通过，未发现新的源码差异。 | 符合旧格式与旧回退行为。 | 否 | **lead 接受并关闭**（理由：API 级 golden 通过、未发现新源码差异且不阻断阶段 1）。 |

已验证的旧格式行为（非差异，测试固定）：主题 `@key` 最多 8 跳、单字符 `@` 不解析、`list` 原始标量条目不做 `@ref` 解析；字体/主题的非法值回退与错误报告；`parse_color` 对 `rgba` 负值返回 None、通道大于 255 钳制。

## 6. 未覆盖项 / 风险

- 本机缺少 `$HOME/.config/glassosd/themes/`，真实“配置目录主题”未采集；仅由边界样本与数据目录主题覆盖格式。
- 真实旧历史未包含门户大 id、`actions`、内联图片、未知键；这些仅由人工边界样本覆盖。
- 真实旧 `snoozed.json` 为空数组；非空旧文件与损坏场景仅由边界样本覆盖。
- 迁移测试只在 `tempfile` 临时目录执行，未对真实 `$HOME` 运行（按任务要求）；`/etc/xdg/glassosdrc` 与旧 `portals.conf` 的只读提示不在本文件范围（见 `tst_migration.rs`）。
- 主题写回（`ThemeConfig::set_theme` 等）与主题目录扫描/写回优先级未纳入本次 golden（由 theme 模块单测覆盖）；历史 `id` 超出 `u32` 属于异常输入（lead 已接受、阶段 1 不阻断，后续评估）；snoozed 未知字段保留策略仍待阶段 1 评审。配置 KConfig 转义兼容与重复键写回已修复并由 golden 复核关闭。
- 本次新增文件均为未跟踪的新文件（`crates/notihub-core/tests/tst_golden.rs`、`crates/notihub-core/tests/fixtures/golden/**`、`docs/notihub/golden-samples.md`）；未改动 `src/`、`Cargo.toml` 或其他代理文件。

## 7. 测试命令与结果

```bash
cargo test -p notihub-core --test tst_golden
```

- 结果：`33 passed; 0 failed; 0 ignored`，EXIT 码 `0`；`tst_golden.rs` 无编译警告。
- 全 core 测试：`cargo test -p notihub-core` → 8 个 test suite 合计 `254 passed; 0 failed; 0 ignored`，EXIT 码 `0`。
- 编译仅出现仓库既有警告（workspace `rust-version` 未使用、unused dependencies `glob`/`unicode-segmentation`）。

## 8. 如何重跑 / 重新生成规范样本

```bash
# 只运行 golden 回归
cargo test -p notihub-core --test tst_golden

# 仅重跑隐私扫描测试
cargo test -p notihub-core --test tst_golden fixtures_contain_no_real_user_data

# 全 core 回归（含主题/字体模块单测与 golden）
cargo test -p notihub-core
```

若阶段 1 更新了真实脱敏样本，规范历史样本可用以下方式从脱敏后的 `real/history.json` 重新生成（按 `at` 降序稳定排序、紧凑 JSON、UTF-8 原文）：

```bash
python3 - <<'EOF'
import json
p = 'crates/notihub-core/tests/fixtures/golden/real/history.json'
data = json.load(open(p, encoding='utf-8'))
sorted_data = sorted(data, key=lambda e: e['at'], reverse=True)
out = json.dumps(sorted_data, ensure_ascii=False, separators=(',', ':'))
open('crates/notihub-core/tests/fixtures/golden/real/history.canonical.json', 'w', encoding='utf-8').write(out)
EOF
```

真实数据采集脚本不随仓库提交；重采集时须先按第 2 节脱敏，再运行 `fixtures_contain_no_real_user_data` 验证。
