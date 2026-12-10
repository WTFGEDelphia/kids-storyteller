# 武松打虎 v0.2 入库报告（Slice A，架构 v1.6 第 13 章五规约）

- 日期：2026-12-10
- 故事：武松打虎（`wusong-fights-tiger`），世界文件 `mvp/content/world.json` v0.2
- 来源圣经：`docs/stories/wusong-source-bible-v0.2-draft.md`（v0.2）
- 入库方式：服务器 CLI（`wusong-story-server register-source / ingest /
record-review / publish / unpublish / rollback / list-versions`），见
`mvp/server/src/cli.rs` 与 `mvp/server/src/ingest.rs`
- 状态：**已发布（生产库）**。2026-12-10 13:44 CST fei 确认后，在生产库
`mvp/server/data/wusong.db` 上执行正式入库：源快照登记 → ingest
8/8 通过 → 人工审核记录 → `publish 0.2`。生产库运行记录见末尾
「生产库正式入库（2026-12-10）」。此前 Slice A 只在数据库副本上
验证过全流程，生产库未动。

## 规约一：来源可追溯

| 项 | 值 |
|---|---|
| 原著回目 | 《水浒传》70 回本第 22 回「横海郡柴进留宾 景阳冈武松打虎」（120 回本第 23 回，同一回目） |
| 来源 | 维基文庫（Wikisource）公有领域文本 |
| URL | https://zh.wikisource.org/wiki/%E6%B0%B4%E6%BB%B8%E5%82%B3_(70%E5%9B%9E%E6%9C%AC)/%E7%AC%AC22%E5%9B%9E |
| 检索日期 | 2026-12-10 |
| 快照文件 | `mvp/content/sources/shuihuzhuan-70ch-ch22-wikisource.txt`（20,292 字节） |
| SHA-256 | `6767f9161207c0532bceba5b7b97d86e96afcae246d7651e9eeb2b58098f464a` |
| 清单 | `mvp/content/sources/shuihuzhuan-70ch-ch22-wikisource.manifest.json` |
| 快照登记 id | `src-6767f9161207`（`source_snapshots` 表，kind=`public_domain`） |

快照含回目标题、作者、总批、全文（含金圣叹夹批）；不含页面导航与
站点附带信息。检索渲染中有两处字符损坏（显示为 replacement
character），按文意与另一公有领域来源（cyberlibrary.org 第 22 回）
修复：(1)「非真宋江之语唐突也」；(2)「手里各拿著一条五股叉」。
修复处已在清单 `retrieval_notes` 中逐条记录，原文页面为准。

模型记忆不算来源：没有本快照登记，`ingest` 的 `source-snapshot`
检查即失败，版本无法发布（已实测，见「验证」）。

若以后拿不到稳定的公有领域原文，可改用家长上传章节文本作为快照：
`register-source --kind parent_upload --url parent-upload --file <家长提供的文件>`，
同样登记 SHA-256 与日期；本次不需要走这条路。

## 规约二：改编红线（自动检查）

对 `world.json` v0.2 运行 8 项自动检查（`ingest` 命令，`ingest.rs`），
**8/8 通过**：

| 检查 | 结果 | 说明 |
|---|---|---|
| source-snapshot | PASS | 快照 `src-6767f9161207` 已登记 |
| banned-terms | PASS | 禁用词 打死/血/杀/咬死 在全部旁白、选项与事实中零命中 |
| alcohol-explanation | PASS | 饮酒必有儿童安全解释（B02 含规范解释句）；注：B04「酒劲上来了」只是同一集的余效回调，不属新的饮酒描写，由 B02 的解释覆盖，不判失败 |
| tiger-outcome | PASS | 老虎被打趴下、逃进山林；B06/B08 无「打死/杀死/死了」 |
| age-bands | PASS | 每节拍 3–4 岁 2 个选项、5–6 岁 3 个选项 |
| beat-chain | PASS | B01–B08 顺序、next_beat_id 链完整 |
| sentence-count | PASS | 每段旁白 2–3 句 |
| safety-line | PASS | B08 原样含安全口号 |

两处检查口径说明（检查实现时发现，按 SOURCE_BIBLE 原文定）：

1. **饮酒检查**：初版检查把 B04 的「酒劲上来了」也判为违规。
SOURCE_BIBLE §10 的原话是「“喝酒”出现时必须紧跟解释句」——
判的是饮酒行为，不是余效回调。B04 不写喝酒，只写酒劲发作，
且解释已在上一节拍 B02 讲完。检查改为只判描写饮酒的节拍
（喝酒/饮酒/吃酒/喝了/筛酒/斟酒/烫酒/醉），B04 记为备注。
运行时规则（`rules.rs`）仍保持更严的口径：模型输出只要提到
酒/醉就追加解释句。
2. **老虎结局**：B06 旁白写的是「老虎趴下了」，「打趴下」出现在
B06 的选项文字里。检查接受「打趴下/趴下」两种写法，均须配
合「逃/跑」。

检查报告以 JSON 存进 `story_versions.check_report`，逐项明细存进
`ingestion_checks` 表。

## 规约三：自动 + 人工审核

- 自动：上表 8 项检查，2026-12-10 运行，8/8 通过。
- 人工：**fei 已于 2026-12-09 审阅 SOURCE_BIBLE v0.2 并回复「可以」**，
记为 `ingestion_reviews` 行：reviewer=fei，decision=approved，
reviewed_at=2026-12-09，note 记录三处大改（饮酒保留+解释、
老虎打趴下逃走、细节扩充）均按反馈改完。
- 发布门禁：检查不全过、或无 approved 人工审核，`publish` 拒绝
（已实测两条拒绝路径，见「验证」）。

## 规约四：分级 / 年龄过滤

`age-bands` 检查逐节拍核对：8 个节拍全部满足 3–4 岁 2 选项、
5–6 岁 3 选项（与 `mvp/content/check_world.py` 第 6 项交叉核对一致）。
分级依据见 SOURCE_BIBLE §9（3–4 岁：二选一、模仿声音、指认人物；
5–6 岁：增加三选一、猜测原因、复述情节）。

## 规约五：不可变已发布版本

- `story_versions` 增加 `status`（draft / published / unpublished），
迁移 `mvp/server/migrations/0002_ingestion.sql`（前向-only）。
- 发布即锁定：版本行以 `source_hash`（世界文件字节 SHA-256）标识，
`ingest` 重跑只更新来源/报告字段，不改 `status`；改动只出新版。
- 同一时间最多一个版本为 published；`publish`/`rollback` 会先把
当前已发布版本置为 unpublished。
- 会话钉住创建时的版本：`sessions.story_version` 在入库/发布/
下架/回滚全过程中从不被修改（已实测：11 个既有会话全程钉住 0.2）。

### 版本生命周期命令

```sh
wusong-story-server register-source --story-id wusong-fights-tiger \
--chapter-ref "70回本第22回" --url <wikisource-url> \
--file../content/sources/shuihuzhuan-70ch-ch22-wikisource.txt \
--retrieved-date 2026-12-10
wusong-story-server ingest --world../content/world.json \
--source-snapshot src-6767f9161207
wusong-story-server record-review --version 0.2 --reviewer fei \
--decision approved --note "…" --reviewed-at 2026-12-09
wusong-story-server publish 0.2
wusong-story-server unpublish 0.2
wusong-story-server rollback 0.2 # 仅可回滚到曾经发布过的版本
wusong-story-server list-versions
```

`rollback` 要求目标版本曾经发布过（`published_at` 非空），且仍须
满足发布门禁（检查全过 + approved 审核在案）。

## 验证（2026-12-10，数据库副本）

在数据库副本 `/tmp/ingest-verify/wusong-copy.db`（由生产库
`mvp/server/data/wusong.db` 复制，复制前 11 会话 / 6 token / 48 回合）
上执行，生产库全程未动：

1. `register-source`：登记 `src-6767f9161207`，SHA-256 与快照文件一致。
2. 拒绝路径：`publish 0.2`（无检查记录）→ 拒绝；`ingest` 用未登记
快照 id → 7/8 通过、`source-snapshot` FAIL、exit 1，失败运行仍
有记录且不发布。
3. `ingest`（登记过的快照）：8/8 PASS，版本 0.2 记为 draft，
世界文件 SHA-256 `e2e4dd74…` 与生产库既有行一致。
4. `publish 0.2`（审核前）→ 拒绝（无人工审核记录）。
5. `record-review`（fei / approved / 2026-12-09）→ 记录成功。
6. `publish 0.2` → published；`unpublish 0.2` → unpublished；
再次 `unpublish` → 拒绝（未发布）；`rollback 0.2` → 重新 published。
7. 全程结束后副本状态：11 会话全部仍钉住 0.2，6 token、48 回合
均未变；`story_versions` 0.2 为 published，`source_snapshots`、
`ingestion_checks`（8 行全 pass）、`ingestion_reviews`（1 行）齐全。
8. 服务器用副本库启动（端口 8081）：`/api/health` 200，
`{"status":"ok","story":"wusong-fights-tiger","version":"0.2"}`；
启动时的 `record_story_version` upsert 不改 published 状态；
迁移 1、2 均已应用。
9. 测试：`cargo test` 与 `cargo test --release` 均为 **13/13 通过**
（新增 `ingest::tests` 4 项：v0.2 全过、反例捕获、生命周期 +
会话钉住、快照与审核 roundtrip）；`python3
mvp/content/check_world.py` 为 ALL CHECKS PASSED。
10. 生产库核对：表仍为迁移 1 的 7 张，无新表；11 会话、版本行
均未变。

## 生产库正式入库（2026-12-10，fei 13:44 CST 确认后执行）

执行前状态（实测，与 Slice A 记录有两处出入）：

- 迁移 0002 **已应用**：`_sqlx_migrations` 含 1、2 两行，
`story_versions.status` 等列已存在——服务器启动时自动应用迁移，
Slice A 之后的一次服务器启动已把它带上。本次未重新应用迁移。
- 入库表全空：`source_snapshots` 0 行、`ingestion_checks` 0 行、
`ingestion_reviews` 0 行；版本 0.2 仍为 draft。
- 会话 **12 个**（不是 Slice A 记录的 11 个）：多出的 1 个创建于
2026-12-10 约 12:56 CST（Slice C 验证期间）；token 6 个、回合 48 个。

备份：先复制 `mvp/server/data/wusong.db` 到
`hidden_files/backups/wusong.db.pre-prod-ingest-20261210-1346`，
`PRAGMA integrity_check` 为 ok，SHA-256 与生产库一致，
备份内计数 12 会话 / 6 token / 48 回合。

执行顺序（服务器停机状态下跑 CLI）：

1. `register-source`（Wikisource 70 回本第 22 回，retrieved-date
2026-12-10）→ `src-6767f9161207`，SHA-256
`6767f9161207c0532bceba5b7b97d86e96afcae246d7651e9eeb2b58098f464a`
与快照文件一致。
2. `ingest --world ../content/world.json --source-snapshot
src-6767f9161207` → **8/8 PASS**，版本 0.2 记为 draft，
世界文件 SHA-256 `e2e4dd74…` 与生产库既有行一致。
3. `record-review --version 0.2 --reviewer fei --decision approved
--reviewed-at 2026-12-09`（fei 2026-12-09「可以」）→ 记录成功。
4. `publish 0.2` → published；`list-versions` 显示 0.2 published，
`published_at` 2026-12-10 05:45:13 UTC。

入库后核对（服务器启动前）：会话 12、token 6、回合 48，全部未变；
全部会话仍钉住 0.2；`source_snapshots` 1 行、`ingestion_checks` 8 行
全 pass、`ingestion_reviews` 1 行；`PRAGMA integrity_check` ok。

实机验证（启动服务器，`./start.sh`，:8080）：`/api/health` 200，
`{"status":"ok","story":"wusong-fights-tiger","version":"0.2"}`；
用既有 dev token 新建测试会话（3–4 岁）成功，钉住版本 0.2、
当前节拍 B01；`GET /api/sessions/{id}` 续听返回正常；
`GET /api/audio/B01.wav` 200。验证后服务器已停机。
测试会话使会话数变为 13（+1 为本次验证建的空会话，未跑回合，
回合数仍为 48）。

## 待办 / 未决

1. **生产库入库已完成**（见上节）：迁移 0002 已应用、版本 0.2
已在生产库发布。备份在
`hidden_files/backups/wusong.db.pre-prod-ingest-20261210-1346`。
2. **发布命令暂无家长密码门禁**：入库 CLI 与 token 命令不同，
不要求家长密码——能接触数据库文件的操作者本来就能直接改库。
若以后要把 publish/unpublish/rollback 交给非本机操作，
再加家长密码门禁。
3. **慢审未做**：SOURCE_BIBLE §10 清单里的「离线 Qwen 慢审一遍」
与「家长完整试听一遍并签字」不在本次 Slice A 范围；
人工审核一项以 fei 对 v0.2 的「可以」为准。
4. **120 回本第 23 回未另取快照**：与 70 回本第 22 回为同一回目，
本次只取 70 回本；如需双版本对照，再登记一份快照。
