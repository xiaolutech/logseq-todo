# Changelog

Notable changes to Logseq Todo are listed here, newest version first.

## [0.9.15] - 2026-12-28

### Added

- On windows wider than 1180px, Zoom opens in a pane beside the list instead of replacing it: the list stays in view and follows `j`/`k`, and the pane can be resized by dragging, from the keyboard, or reset to its default width.

### Fixed

- Blocks edited in the Zoom outline keep their bullet and first line on the same centre line, instead of the bullet sitting above the text.
- The Zoom title and breadcrumb render inline Markdown (wiki links, emphasis, tags and external links) rather than showing raw syntax; clicking the title still opens it for editing.

<!-- lang:zh -->

### 新增

- 窗口宽度超过 1180px 时，Zoom 会在列表右侧分栏显示而不是替换列表：列表保持可见并跟随 `j`/`k`，分栏支持拖拽、键盘调整以及恢复默认宽度。

### 修复

- 在 Zoom 大纲中编辑块时，bullet 与首行文字保持同一中心线对齐，不再出现圆点偏上的情况。
- Zoom 标题和面包屑会渲染内联 Markdown（双链、强调、标签、外链），点击标题仍可进入编辑，未点击时不再显示原始语法。

## [0.9.14] - 2026-12-28

### Changed

- Task row actions moved to the row end: the priority flag and an explicit Edit button sit at the right edge, and the scheduled and deadline actions appear there on hover or focus. Titles no longer reserve a priority column on the left.

### Fixed

- The row-end action icons line up with each other, and their pickers open from their own triggers: the priority menu opens leftwards from the flag, and the scheduled and deadline menus align with their icons.

<!-- lang:zh -->

### 变更

- 任务行的操作移到行尾：优先级旗标和明确的「编辑」按钮常驻右端，悬停或聚焦时再显示计划与截止日期操作。标题左侧不再预留优先级列。

### 修复

- 行尾操作图标互相对齐，菜单也从各自的触发位置弹出：优先级菜单从旗标向左展开，计划与截止日期菜单与对应图标对齐。

## [0.9.13] - 2026-12-17

### Fixed

- Subtask progress no longer counts `CANCELED` children as either completed or outstanding work; `WAITING` and other unfinished children remain in the total, and the progress fill follows the corrected share.

<!-- lang:zh -->

### 修复

- 子任务进度不再把 `CANCELED` 计入已完成数或总数；`WAITING` 等其他未完成任务仍计入总数，进度条按修正后的比例填充。

## [0.9.12] - 2026-12-17

### Added

- Edit a task's status, scheduled date or deadline straight from its list row: hovering or focusing a row reveals status, scheduled and deadline actions, with the full status menu and a date picker.
- Settings now offers the graph's preferred workflow (`TODO / DOING` or `LATER / NOW`, stored as `:preferred-workflow` in the graph's `logseq/config.edn`) and a `Show WAITING` option that adds WAITING to status menus and a Waiting view below Today. Reopening a completed task uses the workflow's marker.
- Search keeps the query as you move into the results: Down/Up select a filtered row, Enter opens it, typing returns to the search field, and Ctrl/Cmd+F focuses search. An active filter names the view it filters and shows a Clear control.
- When an external Logseq edit conflicts with an unsaved title, the draft is kept until you copy or dismiss it: the notice shows the title Logseq holds, and "Open the conflicting task" reopens it with your text to compare and retry. Copying no longer clears the draft.
- If the file watcher cannot start, a notice stays until you reconnect it; "Refresh & Reconnect" starts a new watcher and reloads the graph.

### Changed

- Status and priority menus follow the redesigned pills and tags, and date menus offer Today, Tomorrow, a calendar picker and Clear, reachable from the keyboard.

### Fixed

- Leaving a graph, closing the window, or restarting for an update now saves an unsaved Zoom title and any open outline block first; if the write fails, you stay on the current screen with the draft.
- Card review recovers after an external page edit: the queue is reconciled with the page as it is now, unchanged cards retry, changed cards have to be read again, and cards graded elsewhere leave the queue. Esc while a grade is saving no longer exits the review, and a new review can no longer lose its first card to an old save's callback.
- A failed grade no longer leaves the review stuck: Back, Esc and retry work again.
- File-watcher path matching uses path components, so Windows separators and nested paths behave correctly.

<!-- lang:zh -->

### 新增

- 可直接在任务列表行上修改状态、计划日期或截止日期：悬停或键盘聚焦一行时会显示状态、计划日期和截止日期操作，包含完整的状态菜单与日期选择器。
- 设置中可以选择图谱偏好的工作流（`TODO / DOING` 或 `LATER / NOW`，保存在图谱 `logseq/config.edn` 的 `:preferred-workflow` 中），以及「显示 WAITING」选项：状态菜单会加入 WAITING，并在「今天」下方显示「等待」视图。重新打开已完成的任务时会按工作流使用对应的标记。
- 搜索并进入结果时仍保留查询：上下方向键选择筛选后的行，回车打开，继续输入会回到搜索框，Ctrl/Cmd+F 聚焦搜索。筛选生效时会标明所筛选的视图并显示「清除」控件。
- Logseq 的外部修改与未保存的标题冲突时，草稿会保留到复制或丢弃为止：提示会显示 Logseq 当前的标题，「打开冲突的任务」会带着你的文本重新打开它，以便对比并重试。复制不再清空草稿。
- 文件监听器无法启动时，提示会一直保留到重新连接为止；「刷新并重连」会重新创建监听器并刷新图谱。

### 变更

- 任务状态与优先级菜单改为重新设计的标签样式；日期菜单提供今天、明天、日历选择器和清除，并可用键盘操作。

### 修复

- 切换图谱、关闭窗口或为更新而重启时，会先保存任务详情中未保存的标题以及打开的大纲块；保存失败时会留在当前界面并保留草稿。
- 卡片复习在外部编辑页面后可以恢复：队列会按当前页面重新整理，内容未变的卡片自动重试，内容有变的卡片需要重新阅读，已在别处评分的卡片会离开队列。评分保存期间按 Esc 不再退出复习，新的复习也不会被上一次保存的回调误删第一张卡片。
- 评分失败后复习不再卡住：返回、Esc 和重试都恢复可用。
- 文件监听的路径匹配改为按路径组成部分判断，Windows 分隔符和嵌套路径也能正确识别。

## [0.9.11] - 2026-12-16

### Changed

- Edit task fields and outline blocks directly in the task detail view. The breadcrumb lets you open parent tasks, and a progress badge shows subtask completion in both the task list and the detail view.
- In the task outline, use Enter to add a block, Tab or Shift+Tab to change its indentation, and Backspace to remove an empty block.

### Fixed

- Subtasks can be marked complete again from the task detail view. Editing a note trims surrounding whitespace without removing its properties.
- Unsaved block drafts are kept when the graph reloads or you leave the task detail view. If an external rename means a subtask title can no longer be saved safely, you can copy the unsaved draft.

<!-- lang:zh -->

### 变更

- 可直接在任务详情中编辑任务字段和大纲块。顶部的面包屑可打开上级任务，任务列表和详情都显示子任务完成进度。
- 在任务大纲中，按回车添加块，按 Tab 或 Shift+Tab 调整缩进，按退格键删除空块。

### 修复

- 任务详情中的子任务可以再次标记为完成。编辑笔记会去除首尾空白，同时保留笔记属性。
- 图谱重新加载或离开任务详情时，会保留未保存的块草稿。如果外部重命名导致子任务标题无法安全保存，可以复制未保存的草稿。

## [0.9.10] - 2026-12-15

### Changed

- Task status pills line up in a narrower column. DONE is green, and CANCELED has a larger cross and a strikethrough title.
- Use the Up and Down arrow keys to move the selection in task lists. Switching directly to another task saves any unsaved title first, and a row leaving the list no longer blocks interaction with other rows.
- Task rows highlight the date that puts them in the current view. Deadline highlighting uses the configured Due Soon window.

### Fixed

- Tasks that repeat daily or more often no longer appear in Today’s Due Soon group before their due date. They still appear in Today when due or overdue.
- The MCP port and token are saved when you press Enter or leave the field, not while you type. Invalid values show an error without replacing the saved setting.

<!-- lang:zh -->

### 变更

- 任务状态标签在更窄的一列中对齐。DONE 使用绿色，CANCELED 的叉号更大，任务标题带删除线。
- 在任务列表中，可以用上、下方向键移动选中项。直接切换到另一个任务时，会先保存尚未保存的标题；某一行退出列表时，不再阻挡对其他行的操作。
- 任务行会高亮决定它出现在当前视图中的日期。截止日期的高亮遵循设置中的近期到期天数。

### 修复

- 每天一次或更频繁重复的任务，不再提前出现在「今天」的近期到期分组中；到期或逾期时仍会显示在「今天」。
- MCP 端口和令牌在按回车或离开输入框时保存，不再边输入边保存。无效的值会显示错误，不会覆盖已保存的设置。

## [0.9.9] - 2026-12-14

### Fixed

- Opening a graph no longer triggers a full scan after a page rename that only changes letter case.

<!-- lang:zh -->

### 修复

- 仅修改页面名称中的字母大小写后，再次打开图谱不再触发全量扫描。

## [0.9.8] - 2026-12-14

### Fixed

- The graph index now refreshes after a page rename that changes only capitalization. These renames could previously make refresh fail with `UNIQUE constraint failed: pages.name_key`.

<!-- lang:zh -->

### 修复

- 页面重命名时如果只改变字母大小写，图谱索引现在可以正常刷新。此前这类重命名可能导致刷新失败，并报错 `UNIQUE constraint failed: pages.name_key`。

## [0.9.7] - 2026-12-14

### Changed

- The sidebar is simpler: Today includes overdue tasks and shows their count, Completed keeps a history of done and canceled tasks, and Calendar and Cards are in the footer.
- Task rows show the date that puts them in the current view, whether it comes from a schedule, a deadline, or a journal page. Task list sections fade in and out as they appear and disappear.

### Fixed

- Waiting tasks with no date now appear in Anytime.
- Concurrent page saves are handled more reliably, especially on Windows. If another app changes the page before Logseq Todo can confirm the edit, Logseq Todo asks you to refresh before trying again.
- When permissions or page encryption prevent an edit from being saved, the error explains what to check before retrying.

<!-- lang:zh -->

### 变更

- 侧栏更简洁：「今天」包含逾期任务并显示数量，「已完成」保留已完成和已取消任务的历史，日历和卡片移到了侧栏底部。
- 任务行会显示它进入当前视图所依据的日期，无论是计划日期、截止日期，还是日志页日期。任务列表的分组在出现或消失时会淡入淡出。

### 修复

- 没有日期的等待任务现在会出现在「随时」。
- 多个应用同时保存页面时，处理更可靠，尤其是在 Windows 上。如果其他应用在 Logseq Todo 确认修改前又改写了页面，Logseq Todo 会提示先刷新，再尝试修改。
- 页面权限或加密设置导致修改无法保存时，错误提示会说明重试前需要检查什么。

## [0.9.6] - 2026-12-11

### Added

- On macOS, the app menu opens About and Settings and lets you quit. Quitting saves drafts and waits for queued graph edits to finish.
- Settings lets you choose how many days ahead Today and Upcoming look. They default to 2 and 14 days, respectively.

### Changed

- Today puts overdue tasks at the top and shows tasks due soon in their own group. Overdue tasks completed from Today stay in its completed section only on the day you finish them.
- Search names the view it filters and matches Logseq task tags as well as text. The separate tag filter and theme toggle are gone from task views; theme is still in Settings.
- MCP connection details are under Advanced. The client setup shows the installed executable and its arguments separately, and you can reveal the token with the keyboard.

### Fixed

- A failed edit now says whether nothing was saved and you can retry, or the edit is already on disk and you should refresh instead. Unsaved title drafts are kept.
- If a concurrent change or an interrupted page replacement leaves a recovery copy, task edits and source-link actions tell you where to find it.
- Unreadable pages are listed instead of silently disappearing, and subtasks and notes appear in their original order under the parent task.

<!-- lang:zh -->

### 新增

- macOS 的应用菜单可打开「关于」和「设置」，也可退出应用。退出时会保存草稿，并等待排队中的图谱修改完成。
- 设置中可以调整「今天」和「即将到期」分别往后看多少天，默认分别是 2 天和 14 天。

### 变更

- 「今天」把已逾期任务放在最上面，近期到期的任务单独分组。在「今天」完成的逾期任务，只在完成当天显示在已完成区。
- 搜索框会标出正在筛选的视图，除了文字也能搜 Logseq 任务标签。任务视图不再单独提供标签筛选和主题切换，主题仍可在设置里调整。
- MCP 的连接细节移到了「高级」。客户端配置分别显示已安装的可执行文件和参数，也可以用键盘显示令牌。

### 修复

- 修改失败时，现在会说明是尚未写入、可以重试，还是已经写入磁盘、只需刷新。未保存的标题草稿会保留。
- 编辑任务或获取原文链接时，如果并发修改或页面替换中断留下了恢复副本，应用会提示副本的位置。
- 无法读取的页面会列出来，不再悄悄跳过；子任务和笔记也会按原文顺序显示在父任务下面。

## [0.9.5] - 2026-12-10

### Changed

- Settings answers a check inside the row that asked: the state and the one action it allows sit beside the switch, so the page keeps its height instead of jumping when an answer arrives. The version row's link now reads "Version history", because it opens every release's notes.
- The review page's three grades are now equal tiles, each carrying the date it schedules; the date no longer floats under a button, and F/T/R appear as keycaps.

### Fixed

- Settings names the graph this window has open, and the startup row shows the pinned graph or says the last one opens. Pinning is the open graph, so no folder picker opens.
- A check started in Settings now reports under the row that asked, instead of on the banner behind the page.
- Cards show their front, answer and source blocks the way the task list does: inline Markdown, tags, links and block quotes are rendered rather than shown as syntax.
- A block holding more than one quote, note or code directive no longer gives them the same element ids, so the second one keeps its own rendered subtree.
- Overdue and Someday list only the work that is left: a finished task no longer piles up there as an ever-growing completed section. Today still logs the day's completions, and Upcoming still keeps work finished ahead of its day.
- A row keeps the whole outline its task carries: a sub-task the current view has no row for — an undated step under a task you started today — is listed under its parent, with its circle, its title and the notes beneath it, instead of vanishing. Its circle completes it and its title opens it, like any other row.
- A block's fenced code is drawn as written — backticks, emphasis markers and template literals intact — on the surface inline code already uses, in the task list and in card answers.
- The review's grades answer the keyboard again: Tab reaches each tile, Enter and Space rate it, and a ring shows where the keyboard is. Focus moves on as the review advances, so S and Escape keep working.
- On Windows the update row names the step that platform takes — "Close app and install" — instead of offering the restart only macOS has.

<!-- lang:zh -->

### 变更

- 设置页的检查结果直接在那一行里作答：状态和它唯一允许的操作就排在开关旁边，页面不用再因为答案到达而抖动。版本那一行的链接改成「版本历史」，因为它打开的是所有版本的说明。
- 复习页的三档评分改成三张等宽的操作卡，每张卡直接带着它换来的复习日期；日期不再挂在按钮下方飘着，F/T/R 也做成键帽的样子。

### 修复

- 设置页现在会说出这个窗口打开的是哪个图谱，启动项显示固定的图谱，没固定就说下次打开上一次那个。固定就是当前打开的图谱，不再弹文件夹选择器。
- 在设置页发起的检查，结果现在显示在发起它的那一行下面，不再落到页面背后列表的横幅上。
- 卡片的正反面和来源区块现在与任务列表一样渲染：行内 Markdown、标签、链接和引用会正常显示，而不是显示原始语法。
- 一个块里有多个引用、提示或代码指令时，它们不再共用同一套元素 id，第二个不会再顶掉第一个的渲染。
- 「已逾期」和「以后」只列还没做完的事：已完成的任务不再在里面越堆越多、变成一份只增不减的记录。当天完成的仍在「今天」里，提前做完的仍在「即将到期」里。
- 一行现在带着任务下面的整段大纲：当前视图里没有自己那一行的子任务（比如今天开工的父任务下面那个还没排期的步骤）会挂在父任务下面，连同它自己的圆圈、标题和它下面的笔记一起显示，不再消失。点圆圈可以完成它，点标题可以进去，和其他行一样。
- 区块里的代码围栏按原样显示：反引号、强调符号、模板字符串都不再被当成行内语法吃掉，底色用的就是行内代码那一套；任务列表和卡片答案里都一样。
- 复习页的三档评分又能用键盘了：Tab 能走到每一张卡片上，回车和空格就是评分，焦点有圈显示出来。复习往后推进时焦点跟着走，S 和 Esc 一直有效。
- Windows 上设置里那一行说的是它自己那一步——「关闭应用并安装」，而不是只有 macOS 才有的重启。

## [0.9.3] - 2026-12-08

### Fixed

- Reviews now save card dates and numbers in Logseq 0.10.9's format, including millisecond timestamps, so Logseq can read reviews saved by Todo.

<!-- lang:zh -->

### 修复

- 卡片复习记录现在按 Logseq 0.10.9 的格式写入日期和数值（时间精确到毫秒），以便在 Logseq 中读取 Todo 保存的复习记录。

## [0.9.2] - 2026-12-08

### Added

- Enable Cards in Settings to review Logseq `#card` blocks in Todo. Cards are off by default.
- Browse due, new, or all cards. Press S to show the answer, then F, T, or R to rate your recall. Forgotten cards are scheduled for tomorrow, not repeated in the same session.
- Reviews save back to your Logseq graph, so you can continue reviewing in Logseq.

<!-- lang:zh -->

### 更新日志

- 在设置中开启「卡片」，即可在 Todo 中复习 Logseq 的 `#card` 区块。此功能默认关闭。
- 可查看到期、新建或全部卡片。按 S 显示答案，再按 F、T 或 R 评分。「忘记了」的卡片会安排到明天，本轮不会再次出现。
- 复习记录会写回 Logseq 图谱，可以回到 Logseq 继续复习。

## [0.9.1] - 2026-12-08

### Changed

- Settings opens in the main window instead of a separate window.
- Release notes have their own page under Settings. See what's new after upgrading and browse past releases, even offline.

### Fixed

- When you start an update from the release notes page, that page shows the installation progress, any errors, and when to restart.
- On macOS, builds that can't install updates in the app now open the release page instead of offering an install that would fail.
- Settings shows an error if a change can't be saved.

<!-- lang:zh -->

### 更新日志

- 设置现在直接在主窗口中打开，不再弹出单独的窗口。
- 设置中新增了独立的发布说明页面。升级后可以查看当前版本的新内容，离线时也能浏览历史版本的更新说明。
- 从发布说明页面启动更新后，可以在同一页面查看安装进度、错误提示和重启提示。
- macOS 版无法在应用内安装更新时，现在会打开发布页面，不再提供无法完成的安装选项。
- 设置更改无法保存时，设置页面会显示错误提示。

## [0.9.0] - 2026-12-08

### Added

- Install updates from inside the Windows app when an installer is available.
- Read release notes before installing an update and see what's new after upgrading.

<!-- lang:zh -->

### 更新日志

- Windows 版在有可用安装程序时，可以直接在应用内安装更新。
- 安装更新前可以查看发布说明，升级后也可以了解当前版本的新功能。

## [0.8.0] - 2026-12-07

### Added

- See how often a task repeats and set, change, or clear its repeater in the task detail page.

<!-- lang:zh -->

### 更新日志

- 在任务详情中查看重复频率，也可以设置、更改或清除重复规则。

## [0.7.3] - 2026-12-05

### Changed

- Deadlines are colored by urgency. Hover over a deadline to see how soon it is due.
- Completed tasks now have their own section, and the app's header and sidebar share a consistent design.

### Fixed

- The sidebar starts at the top of the page on Windows.

<!-- lang:zh -->

### 更新日志

- 截止日期会根据紧急程度显示不同颜色，鼠标悬停时可查看还剩多少时间。
- 已完成任务有了独立分区，应用标题栏与侧边栏的样式也更加统一。
- 修复 Windows 侧边栏没有从页面顶部开始显示的问题。

## [0.7.2] - 2026-12-05

### Fixed

- Tasks without a priority show an empty priority slot even when you aren't hovering over them.

<!-- lang:zh -->

### 更新日志

- 未设置优先级的任务会一直显示空的优先级入口，无需鼠标悬停。

## [0.7.1] - 2026-12-05

### Changed

- The priority picker is more compact and can be opened directly from an empty priority slot.
- The task detail outline now uses the same bullet styling as the task list.

<!-- lang:zh -->

### 更新日志

- 优先级菜单更紧凑，可以直接点击空的优先级入口打开。
- 任务详情大纲与任务列表使用相同的项目符号样式。

## [0.7.0] - 2026-12-05

### Added

- Task titles and notes render inline Markdown.
- MCP clients can create a task under a named section of a page.

### Changed

- Task lists group each page in a card and show metadata beneath the title.
- The task detail page has a fixed header and compact controls for task fields.

<!-- lang:zh -->

### 更新日志

- 任务标题和备注支持行内 Markdown。
- MCP 客户端可以在页面的指定分区下创建任务。
- 任务列表按页面分卡片显示，任务信息移到标题下方。
- 任务详情页固定显示标题栏，字段控件也更紧凑。

## [0.6.1] - 2026-12-04

### Fixed

- The sidebar brand shows the app icon again.
- A stale MCP endpoint file no longer routes clients around the running app.

<!-- lang:zh -->

### 更新日志

- 恢复侧边栏顶部的应用图标。
- 过期的 MCP 端点文件不再导致客户端绕过正在运行的应用。

## [0.6.0] - 2026-12-04

### Changed

- MCP clients can claim and release tasks for coordinated work.

### Removed

- MCP tools for editing and deleting existing note bullets were withdrawn.

### Fixed

- The task list no longer shifts down to show a loading line on every edit.

<!-- lang:zh -->

### 更新日志

- MCP 客户端可以认领和释放任务，便于多个客户端协作。
- 移除了编辑和删除已有备注条目的 MCP 工具。
- 编辑任务时不再插入加载提示，列表不会因此跳动。

## [0.5.1] - 2026-12-04

### Added

- Use the MCP tools without opening the app via the standalone stdio server. Platform wheels are available on PyPI.
- MCP clients can read, edit, and delete existing note bullets.

### Fixed

- MCP status changes reject stale reads, and note writes better preserve multiline content.

<!-- lang:zh -->

### 更新日志

- 无需打开应用即可通过独立的 stdio 服务使用 MCP 工具；PyPI 提供各平台的安装包。
- MCP 客户端可以读取、编辑和删除已有的备注条目。
- MCP 不再根据过期数据修改任务状态，写入备注时也能更好地保留多行内容。

## [0.4.0] - 2026-12-03

### Added

- Open a dedicated Settings window and start, pause, or configure the MCP server without restarting.
- MCP clients can create and complete tasks.
- The sidebar shows the installed version.

<!-- lang:zh -->

### 更新日志

- 新增独立的设置窗口，无需重启即可启动、暂停或配置 MCP 服务。
- MCP 客户端可以创建和完成任务。
- 侧边栏显示当前安装的版本。

## [0.3.0] - 2026-12-03

### Added

- Open a full-width task detail page with an outline of notes and subtasks.
- Expand and collapse subtasks in lists without changing Logseq's saved fold state.
- Connect a local MCP client to read tasks and append progress notes.

### Changed

- Today focuses on the day's work and includes in-progress tasks.
- Theme and density choices are remembered across restarts.

<!-- lang:zh -->

### 更新日志

- 全宽任务详情页用大纲展示备注和子任务。
- 在任务列表中展开或折叠子任务，不会改变 Logseq 保存的折叠状态。
- 可以连接本地 MCP 客户端读取任务并追加进度备注。
- 「今天」视图更聚焦于当天的工作，并显示进行中的任务。
- 重启后会保留主题和显示密度设置。

## [0.2.0] - 2026-12-02

### Added

- Browse dated tasks in month and week calendars. Undated tasks from journal pages use the journal date.

### Changed

- Task and calendar views share a notebook-style layout.

<!-- lang:zh -->

### 更新日志

- 在月视图和周视图中查看有日期的任务。日记页中没有单独设置日期的任务会使用该页日期。
- 任务视图和日历采用统一的笔记本风格。

## [0.1.2] - 2026-12-02

### Added

- A Windows installer is available alongside the macOS app.
- Check for updates automatically and install them in-app on supported macOS setups.
- Reopen the last graph at startup and see nested bullets under task rows.

### Changed

- The app has a new icon and refined task detail and filter controls.

<!-- lang:zh -->

### 更新日志

- 除了 macOS 版本，现在也提供 Windows 安装包。
- 支持自动检查更新，在符合条件的 macOS 安装中可以直接从应用内更新。
- 启动时可重新打开上次使用的图谱，任务行也会显示嵌套条目。
- 换用了新图标，并改进了任务详情和筛选控件。

## [0.1.1] - 2026-12-01

### Fixed

- Restore text rendering in the macOS app.

<!-- lang:zh -->

### 更新日志

- 修复 macOS 应用无法显示文字的问题。

## [0.1.0] - 2026-12-02

### Added

- Search tasks, filter by tag, and jump from a task to its source block in Logseq.

### Fixed

- Open unindexed graphs faster and refresh date-based views at midnight.

<!-- lang:zh -->

### 更新日志

- 支持搜索任务、按标签筛选，以及从任务跳转到 Logseq 中的原始块。
- 加快首次打开未建立索引的图谱，按日期划分的视图会在午夜自动刷新。

## [0.0.1] - 2026-12-01

### Added

- First macOS release for file-based Logseq graphs: browse tasks by planning horizon or status, edit them in the app, and see changes made in Logseq.
- The interface is available in English and Simplified Chinese.

<!-- lang:zh -->

### 更新日志

- 首个 macOS 版本，支持文件型 Logseq 图谱。可以按计划时间或状态浏览和编辑任务，Logseq 中的改动也会同步显示。
- 界面支持英语和简体中文。
