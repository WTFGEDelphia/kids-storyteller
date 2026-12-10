# Stories — SOURCE_BIBLE drafts

- `wusong-source-bible-v0.1-draft.md` — superseded by v0.2.
- `wusong-source-bible-v0.2-draft.md` — **approved draft, ingested as v0.2
  (Slice A, 2026-12-10).** 入库报告见
  `docs/ingestion/wusong-v0.2-ingestion-report.md`；来源快照
  `mvp/content/sources/shuihuzhuan-70ch-ch22-wikisource.txt`（维基文库
  70 回本第 22 回，SHA-256 已登记）。生产库入库待 fei 确认后执行。

v0.2 was approved 2026-12-09, and went through the Chapter 13
five-rule publication process on 2026-12-10 (source snapshot
registration, automatic + human review, version locking / rollback /
unpublish) — verified end-to-end on a copy of the production database.
Until the production-database ingestion is run (see the report's
"待办"), the running server uses `mvp/content/world.json` (built from
v0.2) — the draft files here are the reference, not the published source.
