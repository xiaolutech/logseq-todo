# 评审：多 Agent 共用 Logseq 任务账本

**两仓分工、真实缺口与协调顺序**

- 日期：2026-12-04
- 基线：`logseq-todo` @ `8882a20`（`mcp-no-id`，工作树 `/private/tmp/logseq-todo-no-id`）、`logseq-graph` @ `8ee0b68`（`bounded-shadow-publication`）与 `cee4cb3`（`reuse-block-ids`，即 `mcp-no-id` 钉住的 rev）
- **事实核对基线（本版）**：2026-12-04 收口把 `feat/mcp-dev` 的独有工作并入主干 `main`，本文的事实以**合并后的主干**为准，见 §10。原文里的行号属于 `8882a20` 检出，已过时；§1–§9 的行号保留原始核对口径，§10 以收口提交为准。
- **基线可达性（OBSERVED）**：`git branch -a --contains 8882a20` 为空——`mcp-no-id` 基线不在任何分支上；`logseq-graph` 的 `8ee0b68` 同样已无分支包含，`cee4cb3` 只剩 `reuse-block-ids` 一个分支。即：这份评审的原基线已经不可达，照原文行号去改会改错地方。
- 方法：只读源码审计，两个仓各一遍；文中 **OBSERVED** 表示我读到了代码或 ADR 原文，**INFERRED** 表示由读到的内容推断，**未核对** 表示该断言在当前环境无法验证。行号来源见上一条。

---

## 0. 结论先行

1. **方案的方向是对的，但要改的不是它写的那几处。** 你列的 P0 里，`原子写盘` 已经实现，`start_task 静默翻转` 已经不成立，`幂等键` 是你刚主动拿掉的（**本分支还没拿掉**，见第 4 条）。真正的缺口只有一个：**任务级所有权（lease + fencing）**，外加一个不那么显眼但同仓并发的真正瓶颈——**页级 CAS 让同页写者互相失效**。

2. **`id::` 的去属性化，顺手换来了一层页级 CAS。** 无 `id::` 的块用 ephemeral id 寻址，ephemeral id 携带“投影它时那一页的内容指纹”；任何写之前，引擎在锁内重读文件、比对指纹，不符即 `StaleVersion`，**零字节落盘**（`engine/write/target.rs:156-173`，注释即 ADR-0012 的原文）。所以“人类改一行、agent 盲写覆盖”的主路径已经堵住了——代价是下面第 3 条。（**OBSERVED**：本分支 pin `c11520c` 上位置不变，`crates/graph/src/engine/write/target.rs:156-173`，哈希仍是 FNV-1a，见 `crates/graph/src/source/file.rs:152-162`。）

3. **真正的结构性问题：CAS 的粒度是“页”，不是“块”。** 仓库页是天然的共享面：A 任务写一条进度，B 任务手里的 selector 立即失效，必须重读整页。同仓 2 个 agent 就会互相踢；5–10 个会变成重读风暴。这不是 bug，是“页指纹 + 单页多任务”这个组合的必然结果。方案 B4 的“稳定锚点”不是 P1 优化，而是**同仓并发的入场券**。
   **分支限定（OBSERVED）**：机制有一半变了，结论仍在。句柄那半已经不成立——按 ADR-0019，同页别人的写不会让 B 的 ephemeral id 失效（块自身文字未变即保留，写入时按**行里记的**页指纹复核：`crates/graph/src/engine/write/target.rs:156-173`、`:341`）。仍然成立的是**读侧**：`PageCache` 以页的投影 revision 为键（`src/tasks/store.rs:83-95`、`:237`），同页任何一次重投影都会让该页条目失效，下一次 list/get 必须重读整页重建 children/outline。跨进程且写入方尚未发布索引的改动，仍会在写时以 `StaleVersion` 被拒——`begin_write` 只 `reopen_if_published`，并不重扫盘（`crates/graph/src/engine/reprojection.rs:166-176`）。所以本分支上“同页互相踢”的表现是**缓存失效 + 重读**，不是**句柄失效**；“稳定锚点”要解决的是前者的成本，这个判断不变。

4. **幂等不能再写进块里。** `98f2a96` 的提交说明写得很清楚：`source::` 与 `op::` 只为两次相同调用之间服务，却永久留在文件里、出现在每一次 outline 和 context 读取中，所以被拿掉；`retired_op_id` 现在只拒绝、不忽略。要幂等，只能进图外存储；不接受图外存储，就接受“重试会重复写，调用方先读再决定”。
   **分支限定（OBSERVED）**：这条只在 `origin/main` 成立，**`feat/mcp-dev` 上尚未发生**。本分支 `insert_under_task` 仍然写三个属性——`source:: agent` 与（调用方给了 `op_id` 时）`op:: <key>`，外加 `ensure_block_id` 落的 `id::`（`src/tasks/store.rs:992-1000`；单测 `src/tasks/store/tests.rs:807-808` 断言 `source:: agent` 与 `op:: step-1` 都在）；`98f2a96` 不是 HEAD 的祖先（`git merge-base --is-ancestor 98f2a96 HEAD` 为假），`retired_op_id` 在本分支 `src/mcp/tools.rs` 里不存在。所以对本分支而言「幂等已移除」是**待做项**，不是既成事实。

5. **一句话分工：graph 补三个机制原语，todo 承载全部策略，Markdown 一个字节不加。** graph 是通用库（还有 `crates/server` 这一层消费方），它不该知道 agent、租约、任务；todo 是产品与 MCP 边界，租约语义只在这里成立。（“Markdown 一个字节不加”是**目标态**，不是本分支现状：本分支每次 append/create 落 `id::`、`source::`、`op::` 三行，见 §0 第 4 条与 §10。）

---

## 1. 逐条核对原方案的承重前提

| # | 原方案断言 | 代码现状 | 判定 |
|---|---|---|---|
| 1 | `start_task` 无前置校验，并发调用把 DOING 翻回 TODO | `work_status` 给出方向，方向不符时返回 `changed:false` 且不写盘（本分支 `tools.rs:405-421`；原文 `485-500` 属基线） | **不成立**。翻转风险在 `pause_task`（DOING→TODO 合法）与 `complete_task`（无 `expected_status`，只有 DONE/CANCELED 分组护栏，`tools.rs:529-542`），不在 `start_task` |
| 2 | 无幂等键，重试必然重复 | 曾是 `op_id` + `op::` 块标记回放；`98f2a96` 主动移除，`47c90f7` 加拒绝式护栏 | **成立**，且本分支**仍然是这个状态**：`op_id` 参数与 `op::` 回放都在（`tools.rs:374`、`src/tasks/store.rs:950-987`），移除只在 `origin/main`（OBSERVED） |
| 3 | 落盘非原子，崩溃产生半写 | `source/write.rs:1-9`：同目录临时文件 → `create_new` → `sync_all` → 复制权限 → `rename` → 父目录 fsync | **不成立**（OBSERVED，本分支 pin `c11520c`：`crates/graph/src/source/write.rs:3-12` 模块注释即该序列，`:48` 是唯一写路径，`:107-110` 是 `create_new(true)`） |
| 4 | 无删除工具，重复项永久残留 | 基线 12 个工具里有 `delete_bullet{block_id, version}`，且 version 必填 | **基线不成立；本分支成立**（OBSERVED：`1ddb5c1` 的工具表有 **10** 个工具且没有 `delete_bullet`，`src/` 内 grep 无此名；随后删掉 `pause_task` 后为 9 个）。两种情况下都没有 `delete_task` / `mark_duplicate`，物理删任务本来也不该有 |
| 5 | 句柄是 ephemeral uuid，人类一改全失效 | ephemeral id 在投影时随机生成；**本分支 pin `c11520c` 上 ADR-0019 已在主干生效**：内部写沿 lineage、外部编辑走有序对齐 pass 复用 id，块自身文字不变就保留（`docs/adr/0019-block-identity-alignment-abstains-rather-than-guesses.md`「Decision」）。写入门仍是整页指纹比对，证明不了才拒（`engine/write/target.rs:156-173`） | **本分支已基本不成立**：句柄不再因邻居改动而整页失效，只有「块自身文字变了」或「改动没有索引证据」时才失效。页级拒绝仍在，但那是**取证明不了**，不是**任何字节变化**；净效果是重读变少（见 §10 b） |
| 6 | 存在人类外部写者，可能静默覆写 | 跨进程 `write.lock`（`source/lock.rs`）+ 锁内重读比对；但 **durable（`id::`）选择器直通，不做版本检查**；且校验在写前、`rename` 在后，中间仍有窗口（ADR-0004 明确不做沙箱） | **成立但比你写的窄**：窗口是“校验后到 rename 之间”，不是“完全没有校验”。本分支 OBSERVED：锁文件名 `write.lock`（`crates/graph/src/source/lock.rs:42`）；durable 直通见 `engine/write/target.rs:40-47`（durable 的 `page_fingerprint()` 恒为 `None`）与 `engine/write/edit.rs:183-184`（注释原文：durable 不需要这一步，因为它是按被编辑字节里写着的 id 定位的）。补充：durable 的失效模式是**丢更新**，不是**写错块**——id 在文件里随块移动 |
| 7 | 双工作流 LATER/NOW 污染 | MCP 写面能产出 6 个 marker，不是 4 个：`create_task.status` 接受 TODO/DOING/LATER/NOW/WAITING（`WAIT` 为别名，`tools.rs:479-497`），`complete_task` 写 DONE（`tools.rs:543`）；但 `start_task` 在 LATER 上产生 NOW、`pause_task` 在 NOW 上产生 LATER（`presentation.rs:256-265` 的 `work_status` 四向映射） | **成立**，废弃 `pause_task` 仍然对 |
| 8 | 无来源标记、无法审计 | 与你“去属性化”的决策一致；`events` 只能落在图外 | **在本分支不成立**（OBSERVED：本分支每次写都落 `source:: agent`，这本身就是来源标记，`src/tasks/store.rs:996-1000`）。“刻意如此”只对 `origin/main` 成立；本分支要先做完 §0 第 4 条那一步，才谈得上这一条 |

**结论修正**：把 P0 从「CAS + 幂等 + 原子写」改成「**所有权 + 状态语义 + 同页干扰**」。前者三项里两项已存在，剩下一项与你的产品决策冲突。

> 行号说明：表中未标「本分支」的行号都属 `8882a20` 检出，只用于核对当时的判断；按 `feat/mcp-dev` 改代码请用 §10 给出的行号。

---

## 2. 现在的并发模型实际长什么样

```
list_*            → 命中应用快照（session.rs:89 的 tasks.clone()），可能不是磁盘现状
get_task_context  → 同快照；fresh_task 才 CheckNow
start/pause/complete → fresh_task(CheckNow) → 方向检查 → graph.edit_task(selector, TaskEdit)
append_progress   → 不走 fresh_task，走 LastScan 的索引快照 → graph.insert_block(LastChildOf(selector))
```

写入的锁内序列（`engine/write/edit.rs` → `commit.rs` → `source/write.rs`）：

1. `begin_selector_write` 拿图级跨进程写锁
2. 解析 selector：durable 走索引，ephemeral 走唯一索引 + 命中即拒
3. 读盘、`check_ephemeral_freshness`（**只有 ephemeral 有这一步**）
4. 在内存里算出新字节
5. 原子替换 + fsync

（OBSERVED，本分支 pin `c11520c`：`engine/write/edit.rs:160-192` 的 `write_block_content` 逐步对应 1–5；第 2 步见 `engine/write/target.rs:324-344`，第 3 步见 `edit.rs:186`。）

由此得到三个必须写进设计的事实：

- **单进程内是单写者，多进程不是。** 原文的证据（两个 GUI 进程共享 `mcp.lock`、`transport.rs` 断言“app windows coexist”）**在本分支查不到**：全仓 `src/` 没有 `mcp.lock`，`transport.rs` 没有该测试，反而有 `full_server_refuses_until_the_admitted_client_leaves`（`src/mcp/transport.rs:428`）——单个 MCP 服务同一时刻只接纳一个客户端。多写者仍然成立，但依据是另一条：图侧有跨进程 `write.lock`（`crates/graph/src/source/lock.rs:42`），而这个锁只有在“同图可能被多个进程同时写”时才有意义。**INFERRED**：本分支没找到单实例守卫（`src/main.rs`、`src/ui/session.rs`、`src/tasks/store.rs` 内无相关代码），所以两个应用实例各开一次同图应当成立——这一点是推断，不是读过验证。结论（租约必须假定多写者进程）不变，证据需换。
- **`append_progress` 读的是索引快照，不是盘。** 它不 `CheckNow`，安全性完全落在 selector 自带的页指纹上（本分支：`tools.rs:375` 直接进 `store.append_child`，`src/tasks/store.rs:933` 用 `list(today, false)`＝`Freshness::LastScan`，`store.rs:207-211`；最终是 `insert_block(MoveTarget::LastChildOf(..))`，`store.rs:990`）。但**它不是唯一一条**：`create_task` 同样不 `CheckNow`——`ensure_page` 走 `pages()` 的 `LastScan`（`store.rs:642`），`insert_under_task` 也走 `list(today, false)`（`store.rs:933`）。真正 `CheckNow` 的只有 `start/pause/complete`（`fresh_task` → `store.list(today, true)`，`tools.rs:155-163`）。
- **durable 任务没有页级 CAS。** 只要块里有 `id::`，写就按 id 定位、不做任何版本比对（OBSERVED，本分支 pin `c11520c`：`engine/write/target.rs:40-47`、`engine/write/edit.rs:183-184`）。你停止写 `id::` 之后，账本里存量带 id 的块是这条路径，值得单独确认一遍。

---

## 3. 真正的缺口（按层）

| 缺口 | 层 | 现状 | 为什么必须 |
|---|---|---|---|
| L1 任务所有权：claim / heartbeat / release / 过期回收 | todo | 无 | 两个 agent 都读到 TODO，都能成功写 DOING；页没变，CAS 放行，两边都以为自己是 owner |
| L2 fencing：旧持有者的迟到写被拒 | todo | 无 | 卡顿的 A 复活后写进度，与 B 的交接内容互相覆盖 |
| L3 状态 CAS（`expected_status`） | todo | 无（只有方向检查） | 人把任务改 DONE 后，agent 的 `complete`/`start` 仍会按自己读到的旧值写；ephemeral 下页指纹能兜住，durable 下兜不住 |
| L4 同页干扰：块级锚点 | graph | 无公开 API；ADR-0019 的对齐实现是 `pub(crate)`（`crates/graph/src/index/projection.rs:36`） | 同仓多 agent 共用一页时的重读风暴，唯一的结构性解 |
| L5 外部变更通知 | graph | watcher 只在 `crates/server` 内私有，无订阅 API | 抢占（PREEMPTED_BY_HUMAN）没有触发源，只能靠写时 stale 被动发现 |
| L6 幂等 / 去重 | todo | 本分支**有**：`op_id` 参数 + `op::` 块标记回放（`tools.rs:374`、`store.rs:950-987`）；“刻意移除”只发生在 `origin/main` 的 `98f2a96` | 重试重复建单；只能图外做，或放弃 |
| L7 完成证据门禁 | todo | 无 | 纯 MCP 参数校验，零侵入，独立可做 |

**已经解决、不要再做的**：原子写盘、崩溃半写、start 反向翻转、页级 stale 检测（对 ephemeral）。（原文这里还列了“删除工具”——那是基线的 `delete_bullet`；**本分支没有删除工具**，见 §1 第 4 条与 §10。）

---

## 4. 关键决策：租约状态放哪

三个候选，先说被排除的两个：

- **A. 放进 graph 目录**（像 `write-intent.json`）。graph 是共享知识库，会被 iCloud / Git / Logseq Sync 同步出去；租约是**机器本地**状态，同步出去就是错的。而且 graph 库不该认识 agent 概念。**否**。
- **C. 复用 graph 的 index SQLite。** graph ADR-0002 明确：index DB “always deletable as a cache family”，不可重建的状态（recovery intents）明确放在图侧 journal。租约是不可重建状态，放进去违反已接受的 ADR。**否**。

- **B. todo 侧 sidecar（推荐）**：`config_dir` 下，按图根的 sha256 分库（`paths.rs` 已有 `cache_dir/<sha256(root)>.sqlite` 的键规则，照抄即可，但放 `config_dir` 因为它是状态不是缓存），SQLite WAL + 事务。理由：
  - 本地性正确：租约就该按机器隔离；
  - 多进程安全：WAL + `BEGIN IMMEDIATE` 覆盖“两个 GUI 进程”这个真实场景；
  - 可丢弃：删掉 sidecar = 全部租约过期，失败方向安全；
  - 与“Markdown 零侵入”完全兼容。

`claim` 的事务体：`BEGIN IMMEDIATE` → 该任务无未过期租约 → 插入租约、`fencing = coalesce(max(fencing),0)+1` → `COMMIT` → 再写 Markdown 状态。**先写侧车、后写文件**：文件写失败则回滚租约（或让 Reconciler 回收），比反过来安全。

---

## 5. 两仓接口契约（建议直接写成 ADR）

### graph 侧（三个原语，按优先级）

```rust
// G1 所有写路径接受预期版本；今天只有 commit_page / rename_page 接受
//    （OBSERVED，本分支 pin c11520c：commit_page 的版本在 PageCommit.base_version 里，
//     crates/graph/src/engine/batch.rs:98；rename_page 显式收 base_version，write/rename.rs:26）
pub fn edit_task_at_version(&mut self, selector: &BlockSelector,
    edit: TaskEdit<'_>, base: PageVersion) -> Result<Read<BlockView>, WriteError>;

// G2 外部变更通知（watcher 已在 crates/server 内，需上提 + 导出）
pub enum GraphEvent { PageChangedOnDisk { page: String, version: PageVersion },
                      PageProjected { page: String, revision: u64 } }
pub fn subscribe(&self) -> mpsc::Receiver<GraphEvent>;

// G3 内容锚点（最大的一项；复用了 reuse-block-ids 的 alignment）
pub struct BlockAnchor { pub text_fingerprint: u64, pub child_path: Vec<u32> }
pub fn locate_block(&mut self, page: &str, anchor: &BlockAnchor) -> Result<Option<BlockView>, EngineError>;
```

G1 只是把已有的隐式指纹门变成显式前置（`check_ephemeral_freshness` 已经写好，见 `target.rs:156`），改动最小、收益最直接，**应先合**。G3 不要现在做：它是“同仓多 agent 共页”才需要的，先让 todo 用 G2 + re-list 撑住。

### todo 侧（MCP 表面）

```jsonc
// 用 transition_task 取代 start_task / pause_task（start 的正向语义保留，pause 删除）
transition_task { task_id, expected_status, target_status, fencing_token? }
// 返回 { id, status, previous_status, changed, fencing_token }

claim_task        { task_id, actor_id, pid, worktree, ttl_sec }   // → { lease_id, fencing_token, version }
claim_next_task   { actor_id, pid, repo_whitelist, worktree, prefer_tags }  // 后置：这是产品决策
heartbeat_task    { lease_id, fencing_token }                     // 只动 sidecar，不碰 Markdown
release_task      { lease_id, fencing_token, reason }
complete_task     { task_id, fencing_token, evidence: { commit_sha?, pr_url?, verification } }
```

错误码要能区分、能重试：`STALE_PAGE`（带 `current_version`）、`CONFLICT_STATE`（带 `current_status`）、`LEASE_HELD`（带 `expires_at`）、`FENCING_REJECTED`、`PREEMPTED_BY_HUMAN`。**不要沿用现在这套把 `WriteError` 折叠成单个 `stale` 的做法。** 本分支没有名为 `is_stale_write` 的函数——原文的 `tools.rs:66-89` 在本分支是 `ok` / `tool_error` 等辅助函数；该行为实际只出现在 `append_progress` 的错误映射里：任何 `logseq_graph::engine::WriteError`（含 `Lock`、`BlockNotFound`）都变成 `stale`，其余变成 `write`（`tools.rs:381-391`）。而 `start_task`/`pause_task` 一律 `write`（`tools.rs:435`），`complete_task` 也一律 `write`（`tools.rs:559`）——这两个连 stale 与普通写失败都不分。两个方向都让调用方无法判断该重读还是该停，是现有代码里一个会放大重试风暴的小坑。

---

## 6. 落地顺序（每步可独立合入、可独立回退）

| 步 | 仓库 | 内容 | 依赖 | 验收 |
|---|---|---|---|---|
| 0 | todo | 删 `pause_task`；`start/complete/transition` 改成显式目标状态 + `expected_status`（ephemeral 已有页指纹，durable 需 G1 或拒绝） | 无 | 两 agent 同时 start，恰一个 `changed:true`；`pause_task` 从 schema 消失 |
| 1 | graph | G1：`edit_task_at_version` + 其余 15 个写可选版本前置 | 无 | 版本不符 → `StaleVersion`，零字节；durable 任务同样被拒 |
| 2 | todo | sidecar（B）+ `claim/heartbeat/release` + fencing 校验；Reconciler 15s | 无（不依赖 graph） | 杀进程后 ≤30s 回收；旧 token 写 100% 被拒 |
| 3 | graph | G2 `subscribe` | 无 | 外部脚本改页 → 事件到达，含新版本 |
| 4 | todo | 抢占：收到 `PageChangedOnDisk` → 比对是否落在租约任务的块 → 吊销 + 递增 fencing | 步 3 | 人改任务行后 agent 写被拒，返回 `PREEMPTED_BY_HUMAN` + diff |
| 5 | graph | G3 `locate_block`，仅在“同仓 2 agent 共页”成为真实痛点时 | 步 2 数据 | 同页两任务交替写 100 次，无一次 stale 重读 |

> G1 的命名要注意：graph 现在已有 `edit_task_at(selector, edit, now: TaskTime)`，`_at` 在那里指**时钟时间**而非版本（`c11520c`：`crates/graph/src/engine/write/edit.rs:148`）。另，“其余 15 个写”的数目**未核对**。

协调机制（这是“怎么跟两个仓配合”的答案）：

- **graph 永远向下兼容，todo 用 `rev =` 钉住**（现在是 `c11520c`，`Cargo.toml:20`；原文写的 `cee4cb3` 已过时，且该 rev 现在只剩 `reuse-block-ids` 分支）。每个 graph 原语单独发版、单独 bump pin，一个 PR 只做一件事；不要在一个 PR 里同时改 graph 行为和 todo 调用面。
- **两个 ADR 先写**：graph 侧「Writes take an expected page version」（G1 的依据），todo 侧「机器状态住在图旁边，不进图」（sidecar 的依据）。没有这两条，后面每个 review 都要重吵一次。
- **测试要成对**：每个并发机制都要有一个“注入失败”的测试（并发写、人类编辑、进程被杀、时钟跳过），而不是只测 happy path。
- **在步 0–2 期间，仍然执行“单仓库单 agent”硬约定**。租约是单机的，跨机不成立；这条红线由架构决定，不是谨慎。

---

## 7. Markdown 零侵入：允许与禁止

| | 内容 |
|---|---|
| **禁止写入** | `id::`、`source::`、`op::`、任何 `key:: value` 机器属性；租约、fencing、幂等键、审计事件 |
| **允许写入** | 人类可读的一行进度：`2026-12-04 18:40 [@claude-a7f2] 里程碑：… — 证据：commit 9f3c1a2`；`验收/验证/范围/依赖` 四个子 bullet；`待验收：…` |
| **状态** | 只用 `TODO / DOING / WAITING / DONE`（均为 Logseq 原生 marker） |
| **前缀** | `认领：` / `退让：` 在步 2 之后应当停止写入——那是 A 类阶段的替代品，留着只是账本噪声 |
| **解析** | 计算内容指纹、标题匹配前剥离 `:LOGBOOK: … :END:`；Logseq 在 UI 切 DOING/NOW 时会写它 |

一个必须承认的代价：**锚点只能存在图外，而图外锚点会失联**。没有 `id::`，任务一旦在 Markdown 里被重写、移动或合并，sidecar 里按 `(page, 指纹, 路径)` 记的锚点就找不到原块。失联时**不要猜**——把任务标成“待人工重绑”，比把租约错绑到另一个任务上安全一个数量级。

> 与现状的差距（OBSERVED）：本节是一份**目标约定**，不是对当前实现的描述。本分支每个 append/create 都会往块里写 `id::`、`source::`、`op::` 三行（`src/tasks/store.rs:992-1000`），正落在上表的“禁止写入”里。也就是说“Markdown 零侵入”在本分支尚未开始执行；`origin/main` 的 `98f2a96` 已拿掉 `source::`/`op::` 且保留 `id::`，但那不是本分支。

---

## 8. 风险与反例

1. **页级 CAS 的粒度是单页，不是单任务。** 同页多 agent 时，每次 append 都让别人的 selector 失效（本分支已收窄为“让别人的**读缓存**失效”，见 §0 第 3 条的分支限定）。缓解：仓库分片（不同页）；同仓多 agent 必须等 G3。这是“同仓并发”的真正门槛，不是锁。
2. **FNV-1a 64 不是密码学哈希。** 做 CAS 足够（碰撞需要构造），做防篡改不够。不要把它当安全边界。
3. **校验到 rename 之间仍有窗口**，且 Logseq 不守 `write.lock`。CAS 降低概率，不消灭；兜底是 G2 抢占 + 图的 Git/备份。（本分支 OBSERVED 到窗口那半：`engine/write/edit.rs:186` 校验指纹，随后 `:192` 才 `commit_page_edit` 换盘；“Logseq 不守 `write.lock`”说的是外部程序行为，**未核对**。）
4. **两个 GUI 进程并存是被允许的**，sidecar 必须多进程安全，不能假设单写者。（**未核对**：本分支找不到“允许并存”的证据，反而 MCP transport 同一时刻只接纳一个客户端，`src/mcp/transport.rs:428`。要求 sidecar 多进程安全本身仍成立——跨进程 `write.lock` 就是为这个场景存在的——但这条的论据需要重立。）
5. **跨机即失效。** sidecar 的租约、PID 检查都是本机的；这正好与方案文档“路线 1 单机 5–10 agent、路线 2 才跨机”的边界一致，别提前许诺跨机。
6. **`claim_next_task` 让 todo 变成调度器**，那是产品决策而非技术必然。先做 `claim_task(task_id)`，把“派单”留给下一轮。
7. **`WAITING` 与 Logseq 的 `:LOGBOOK:` 计时**：切成 DOING 时 UI 会写计时块；解析要剥离，否则人类一动状态，指纹就变、句柄失效——这会把“抢占”误报成常态。（本分支按 ADR-0019 已收窄：计时块是任务块的**子块**，任务块自身文字未变，id 保留；失的是页指纹与读缓存，不是全部句柄。）

---

## 9. 与原方案的差异汇总

| 原方案 | 本报告 |
|---|---|
| B1 显式目标态 CAS + page_hash | **降级**：ephemeral 已有页级指纹 CAS；只需补 `expected_status`（durable 路径）与废除 `pause_task` |
| B2 幂等键 + 标题去重 + 原子写盘 | **拆开**：原子写盘已完成；幂等只能进 sidecar 或放弃；标题去重可在读侧做，不必写盘。（本分支 `op_id` 仍在，见 §10 第 3 条；移除只发生在 `origin/main`） |
| B3 租约 + fencing + Reconciler | **保留，升为唯一 P0** |
| B4 稳定锚点 | **分解**：sidecar 锚点是 todo 的事；`locate_block` 是 graph 的事，且只在同页并发时必要 |
| B5 抢占 + 证据门禁 | **保留**；证据门禁可立刻做（纯参数校验），抢占依赖 G2 |
| B6 清理工具 + flock | **降级**：`delete_bullet` 在基线已有、**本分支没有**（`1ddb5c1` 的 10 个工具里无删除工具；删掉 `pause_task` 后为 9 个）；`mark_duplicate` 有价值；同 checkout 的 flock 建议先落成文档约定，不必写代码 |
| 单机 5–10 agent | **修正预期**：单机多 agent 可以，但**同页**多 agent 在 G3 之前不成立；分片的单位是页，不是仓库 |

---

## 10. 合并到主干之后的现状

2026-12-04 收口时确认：**主干是 `main`**（`nightly` 标签在它上面，最新 `5e37544`），而 `feat/mcp-dev` 从 `v0.4.0` 岔出、从未跟上主干。于是把支线的独有工作并入了主干，而不是反过来。

这一节取代此前对 `feat/mcp-dev` 的逐条核对：**技术判断不变，但凡以支线为基线的"本分支"事实都作废**。以下为合并后的实测，行号以收口提交为准。

### 10.1 合并后的真实状态（OBSERVED）

| # | 事实 | 证据 |
| --- | --- | --- |
| 1 | MCP 工具 **12** 个，含 `get_bullet`、`edit_bullet`、`delete_bullet`；`pause_task` 已删除 | `src/mcp/protocol.rs` 的工具表 |
| 2 | `start_task` / `complete_task` 必须带 `expected_status`，与图里不符即 `conflict_state`，零字节 | `src/mcp/tools.rs` 的 `addressed_task` / `still_holds` / `conflict_state` |
| 3 | agent 记账属性 `source::` / `op::` 已从写入路径消失；`op_id` 已退役，带它的调用在任何写之前被拒 | `grep` `src/tasks/store.rs` 无命中；`src/mcp/tools.rs` 的 `retired_op_id` |
| 4 | `id::` 仍会被写，但只在 `source_link`——用户点"在 Logseq 中打开"时的**显式授权**（ADR-0003），不是 agent 记账 | `src/tasks/store.rs` 的 `source_link` |
| 5 | `PageCache` 以 `PageSummary::revision`（该页块最后一次被投影的 revision）为准，并有一个兄弟重排的回归测试 | `src/tasks/store.rs` 的 `PageCache::matches`；`tests.rs::a_sibling_reorder_keeps_each_tasks_own_context` |
| 6 | "两个 agent 都读到 TODO 都能 start" 现在不成立：恰一个 `changed:true`，另一个 `conflict_state` | `two_agents_that_read_the_same_status_cannot_both_start_a_task` |
| 7 | graph pin `c11520c`（ADR-0019 在内） | `Cargo.toml` |

### 10.2 并入前的核对里，哪几条在主干上是相反的

上午那一轮核对的是支线，其中三条与主干**方向相反**，照抄会改错：

- 「`source::` / `op::` 仍写入」——主干已由 `98f2a96` 移除（该提交说明同时指出 `id::` 保留，理由见上表第 4 条）。
- 「没有 `delete_bullet`，10 个工具」——主干有，现在是 12 个。
- 「`PageCache` 由支线的 `1ddb5c1` 修」——主干的 `4c0c7ba` 已用同一个 `PageSummary::revision` 修过，**早于支线**。并入时只补了主干缺失的那个重排回归测试，没有重复修复。

仍然成立、并入后照做的：§3 的 L1–L7 缺口表、§10.2c（durable 选择器不做版本前置，失效模式是**丢更新**而非写错块）、§10.3#11（watcher 无订阅 API，`alignment` 仍是 `pub(crate)`）。

### 10.3 并入本身暴露的一个缺陷（已修）

`origin/main` 的 `docs/mcp-design.md` 里**提交了未解决的 diff3 冲突标记**：`ce3ae0b` 的解是对的，但 `|||||||` / `=======` / `>>>>>>>` 三段残留被一起提交，导致同一段文字在公开发布的文档里出现三次。收口时已删除残留块。

### 10.4 仍未核对

- 外部程序（Logseq、git）是否遵守 `write.lock`——本机未验证。
- "两个 GUI 进程并存"——主干上找不到允许的证据，`src/mcp/transport.rs` 反而只接纳一个客户端。
- §6 步 1 的"其余 15 个写"——没有逐个核对。
- §1 第 1 条：`complete_task` 不是完全裸写，它有 DONE/CANCELED 分组护栏；缺的是 `expected_status`，现已补上。
