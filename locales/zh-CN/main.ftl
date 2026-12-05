app-name = Logseq Todo
open-task = 打开任务
expand-subtasks = 展开子项
collapse-subtasks = 收起子项
language-name = 简体中文
today = 今天
overdue = 已逾期
upcoming = 即将到期
anytime = 随时
someday = 以后
working-group = 进行中
calendar = 日历
calendar-month = 月
calendar-week = 周
calendar-previous-month = 上个月
calendar-next-month = 下个月
calendar-previous-week = 上一周
calendar-next-week = 下一周
calendar-week-day = { weekday-short-name } { $day }日
calendar-week-month = { $year }年{ $start }–{ $endDay }日
calendar-week-months = { $year }年{ $start }–{ $end }
calendar-week-years = { $start }–{ $end }
calendar-empty-day = 当天没有任务
calendar-close-day = 关闭当天任务
calendar-more = 另有 { $count } 项
today-group = 今天
upcoming-range = 未来 14 天
no-graph = 未选择图谱
no-graph-title = 尚未打开图谱
by-status = 按状态
shortcuts = 快捷键
shortcut-move = 移动
shortcut-complete = 完成 / 重开
shortcut-work = 开始 / 暂停
shortcut-edit = 编辑
shortcut-view = 切换视图
shortcut-search = 搜索任务
shortcut-clear-filters = 清除筛选
shortcut-appearance = 主题 / 密度
settings = 设置
automatic-update-checks = 自动检查更新
check-for-updates = 检查更新
update-checking = 正在检查更新…
update-current = Logseq Todo 已是最新版本。
update-check-failed = 无法检查更新，请稍后重试。
update-available = Logseq Todo { $version } 已发布。
update-install = 下载并安装
update-release = 打开发布页面
update-installing = 正在下载并验证更新…
update-install-failed = 无法安装更新，可从发布页面下载。
update-installed = 更新已安装，重启后生效。
update-finish-editing = 更新已安装，请完成编辑后再重启。
update-restart = 重启
update-restart-failed = 无法自动重启，请退出并重新打开 Logseq Todo。
update-dismiss = 关闭更新提示
error-save-updates = 无法保存更新设置：{ $detail }
density = 显示密度
language = 语言
theme = 主题
light = 浅色
dark = 深色
theme-light = 主题：深色 → 浅色
theme-dark = 主题：浅色 → 深色
untitled-block = 未命名块
untitled-task = 未命名任务
no-priority = 无
tomorrow = 明天
next-week = 下周
overdue-days = 逾期 { $count } 天
days-from-now = { $count } 天后
task-details = 任务详情
task-text = 任务内容
back-to-list = 返回列表
page = 页面
progress = 进度
saving = 正在保存…
save-hint = 按 Ctrl/⌘ + 回车或移开焦点即可保存
status = 状态
priority = 优先级
scheduled = 计划日期
deadline = 截止日期
scheduled-short = 计划
deadline-short = 截止
scheduled-label = 计划
deadline-label = 截止
written = 写于日记
no-date = 无日期
source = LOGSEQ 来源
open-in-logseq = 在 Logseq 中打开
block-number = 块 #{ $count }
more-bullets = 还有 { $count } 条
opening-graph-title = 正在读取图谱…
opening-graph-hint = 页面在后台解析，第一遍扫描完成后任务会自动出现。
open-graph-hint = 打开 Logseq Markdown 图谱以查看任务。
no-tasks = 此视图没有任务。
search-tasks = 搜索任务…
all-tags = 所有标签
clear-tag-filter = 清除标签筛选
close-details = 关闭详情
no-filter-matches = 此视图中没有任务符合筛选条件。
empty-today = 今天没有待办
empty-today-hint = 进行中或日期是今天的任务会显示在这里。
open-graph = 打开图谱
open-graph-action = 打开图谱…
completed-count = 已完成（{ $count }）
recent-activity = 近期操作
unknown-time = 时间未知
task-updated = 任务已更新
task-completed = 任务已完成
undo = 撤销
refresh = ↻ 刷新
comfortable = 宽松
compact = 紧凑
error-load-activity = 无法读取本地任务记录：{ $detail }
error-open-graph = 无法打开图谱：{ $detail }
error-open-logseq = 无法在 Logseq 中打开任务：{ $detail }
error-folder-picker = 无法打开文件夹选择器。你可以通过命令行指定图谱文件夹：{ $detail }
error-record-activity = 已保存任务，但无法记录操作时间：{ $detail }
error-refresh = 无法刷新任务：{ $detail }
error-watch-graph = 无法监控图谱文件。请手动刷新以加载外部更改：{ $detail }
error-save-language = 无法保存语言设置：{ $detail }
error-save-theme = 无法保存主题设置：{ $detail }
error-save-density = 无法保存密度设置：{ $detail }
error-save-last-graph = 无法记住此 graph，下次启动不会自动打开：{ $detail }
error-startup = 无法打开 Logseq Todo：{ $detail }
error-edit-task = 无法修改任务：{ $detail }
error-invalid-title = 请输入非空的任务内容。
error-stale-task = 此任务已在 Logseq 中更改，请刷新图谱后重试。
copy-draft = 复制未保存的草稿
error-task-metadata = 请使用专用控件修改优先级或日期，而不是在任务内容中修改。

task-count = { $count } 项任务
date-heading = { date-short } { weekday-name }
date-short = { $month }月{ $day }日
date-full = { $year }年{ date-short }
date-month = { $year }年{ $month }月
weekday-short-name = { $weekday ->
     [1] 周一
     [2] 周二
     [3] 周三
     [4] 周四
     [5] 周五
     [6] 周六
    *[7] 周日
    }
journal-date = 日记 / { date-full }
weekday-name = { $weekday ->
     [1] 星期一
     [2] 星期二
     [3] 星期三
     [4] 星期四
     [5] 星期五
     [6] 星期六
    *[7] 星期日
    }
month-long-name = { $month }
month-short-name = { $month }

# 设置窗口
settings-open = 设置…
settings-subtitle = 应用在两次启动之间记住的所有选项。
settings-appearance = 外观
settings-theme = 主题
settings-theme-light = 浅色
settings-theme-dark = 深色
settings-theme-system = 跟随系统
settings-density = 密度
settings-language = 语言
settings-updates = 更新
settings-updates-hint = 启动时检查 GitHub Releases。
settings-graph = 图谱
settings-graph-none = 未选择
settings-graph-choose = 选择…
settings-graph-clear = 清除
settings-graph-rescan = 重新扫描
settings-graph-hint = 启动时优先打开，取代上次打开的图谱。
settings-mcp = MCP 服务
settings-mcp-enabled = 启用
settings-mcp-hint = 只监听本机，通过 --mcp-stdio 桥接访问。
settings-mcp-port = 端口
settings-mcp-port-hint = 留空使用端口 41234；填 0 则自动分配。改动立即生效。
settings-mcp-token = Token
settings-mcp-token-hint = 首次启动生成一次。改动立即生效。
settings-mcp-current = 当前监听
mcp-port-placeholder = 默认端口
mcp-token-placeholder = 每次启动生成
mcp-not-listening = 未监听
settings-about = 关于
settings-on = 开
settings-off = 关
error-save-settings = 无法保存设置：{ $detail }
error-mcp-listen = 无法启动 MCP 服务：{ $detail }
