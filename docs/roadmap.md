# Moe 路线图

Moe 用真实 Shell 执行命令，把草稿编辑、执行状态和输出操作连起来。本文记录下一版已经确认的范围，以及从旧版 `v0.5.0` 和重建设计保留下来的待办。待办按依赖推进，进入排期时补上真实验收场景。完成后在这里记录对应版本与验证结果。

`0.0.10` 基线，已有单窗口多页签、同栏拖拽、终端选区复制、Shell Profile、Profile Picker 和统一动作目录。旧版行为以 [v0.5.0 开发交接](https://github.com/lixx0725/moe-mirror/blob/backup/pre-rebuild/docs/development/README.md) 为参考，产品方向见 [重建主旨](https://github.com/lixx0725/moe-mirror/blob/docs/rebuild-design/design/product.md)。

## 0.0.11 多行 Draft 与最小 Run

首个受管 Shell 用 PowerShell 7 验证。终端在解析受管提示符的就绪报告时记录输入锚点，Draft 围绕这一轮提示符编辑与提交。Run 状态用于在 Draft 和 PTY 之间交接输入。开工先修 `TabShortcut` 变体同后缀触发的 Clippy 告警。 [0.0.10 CI](https://github.com/lixx0725/moe/actions/runs/46420147053)

| 部分 | 本版范围 |
| --- | --- |
| Draft | 在确认已就绪的受管提示符接收键盘文本、IME 和粘贴。每个会话拥有独立草稿。`Shift+Enter` 换行，`Enter` 走统一的 `draft.submit`，提交完整原文。 |
| Shell 接入 | 把请求送给原会话的 Shell，沿用它的目录、变量及命令语义。以会话、提示符和提交身份核对确认。待确认时阻止重复提交，确认缺失时保留原稿及待确认状态。 |
| Run | 跟踪执行开始与提示符重新就绪。遇到确认缺失时保留草稿和待确认状态。 |
| 输入归属 | 受管提示符就绪时交给 Draft。运行中的交互输入及 `Ctrl+C` 交给 PTY。确认回到受管提示符后恢复 Draft。未启用集成的会话使用原生终端模式。 |
| 输出边界试验 | 验证前一条执行结束紧接下一条 Prompt，以及标记跨 PTY 读包的情形。跟踪可以确认的边界，记录无法判定的范围。 |

验收先用现有两个页签。在 A 页签提交多行命令，执行 `Set-Location ..` 后用 `Get-Location` 确认仍在同一 Shell。在 B 页签运行 `Start-Sleep -Seconds 10` 并按 `Ctrl+C`，确认回到提示符能继续编辑。另测快速连按 `Enter`、多行粘贴、等待确认时切换页签，以及两个会话的草稿和 Run 独立。格式检查、Clippy、真实 PTY 和图形实机结果分别记录。

下一种适配优先用 Bash 验证同一份提交和事件语义。参见 [Draft 与提交](https://github.com/lixx0725/moe-mirror/blob/docs/rebuild-design/design/draft.md) 和 [执行适配与终端输出](https://github.com/lixx0725/moe-mirror/blob/docs/rebuild-design/design/execution-output.md)。

## 0.0.12 用户配置与工作区恢复

- `config.toml` 保存终端字体、字号、行高、回退字体、多行编辑开关和自动恢复偏好。
- 配置 CLI 通过 `moe config <字段命令> [值]` 查询和写入，`--reset` 移除覆盖。过程宏从字段声明集中生成默认值、校验和帮助。
- `state.toml` 保存窗口与最近的工作区，按 [恢复约定](workspace-state.md) 使用当前 Profile 重开会话。
- `moe-app` 管理输入、窗口和业务，`moe-macros` 生成配置与动作声明。默认键位沿用独立的 TOML 键表。

## 后续待办

| 方向 | 保留的能力与设计 | 开始时先验证 |
| --- | --- | --- |
| 目录与文件 | 本机 `cd` 子目录补全、最近目录和别名跳转，恢复旧版 `go` 和 `:go` 的使用场景。文件拖入 Draft，可把文件、目录或输出引用拖到另一个会话。引用携带所属环境，插入时按目标 Shell 处理路径。 | 用带空格和中文的本机路径验收局部替换、引号、取消和原生补全回退。 |
| 历史与候选 | `hist.picker.open` 打开独立搜索界面，确认回填 Draft。和 Profile Picker 共用导航、确认、取消动作。以后按当前项启用 `picker.remove`。保留旧版的历史筛选、排除规则、行内预测和管理 CLI 作为参考。 | 在运行过 `git status` 后搜索并回填，再由用户提交。删除作用于选中的历史记录，搜索框保留自己的文本编辑键。 |
| 草稿增强 | 会话与实例变量、变量候选、命令模板和可注册脚本，复用候选入口与有序提交处理。保留原始草稿，把展开后的执行文本交给当前 Shell。 | 先用一个真实内置转换验证顺序、取消、错误后继续编辑，以及迟到查询失效。 |
| Run 与统计 | 运行／完成状态和耗时、终端或页签的 Run 提示、按规则的命令统计及 `stat` 管理入口。长命令显示一行摘要，可实时展开，失败时定位已确认的错误。 | 用普通 `cargo build` 验证运行、成功、失败和中断。有可靠数据时显示百分比，其余用运行状态表示。 |
| 输出操作 | 区分 Prompt、命令回显、执行正文与未知输出。支持滚屏搜索、复制本次输出、URL 和文件行列识别、有限的本地预览，以及把输出引用带回 Draft。 | 让报错、回显和 Prompt 出现相同路径，只识别可靠的正文。切换目录后重开旧报错，路径仍按当次执行的目录解析。 |
| 工作区 | 多窗口、最小分屏、分隔线调整、侧栏与分组、页签搜索与原地改名。保留跨界面拖拽、落点预览和取消。快照与启停规则见 [工作区保存与恢复设计](workspace-state.md)。 | 先移动正在运行的窗格，确认保留原 PTY、名称、目录与输出。再验证重启后按快照启动新 Shell。 |
| 输入与外观 | 词／逻辑行选区、边缘拖选滚动、菜单显示生效键位、焦点与键盘可访问性、中文及英文资源、窗格字号、Maple Mono NF CN 随包默认字体的方案。 | 验证 IME、宽字符、Emoji、字体回退、DPI 缩放和开启鼠标上报时的本地选区。 |
| 配置与数据 | SQLite 历史／目录／统计、旧数据兼容。日志支持文件持久化、结构化查看、筛选和有限缓冲。 | 首次持久化前确定各类数据的作用域、共享范围、保留期、删除和迁移。校验失败保留上一份有效配置。 |
| 安装与更新 | 延续三平台打包、升级与 Windows 同版本修复。以后补更新检查、下载校验和安装交接，保留发行渠道、签名与回退的待办。 | 分别记录可构建、可打包、实机安装和升级结果，参照旧版更新 CLI 的交互。 |
| 远程与扩展 | WSL、SSH 的会话与文件环境，断线重连、跨环境引用、长期滚屏或输出归档，以及候选、执行观察和输出识别的扩展能力。 | 用本机内置场景先验证接口，再设计远程文件、重连和第三方扩展权限。 |

工作区和会话布局可以独立推进。历史、目录、变量、统计和输出功能按上面列出的数据来源接入。新增共用动作时沿用现有动作目录与稳定 ID，具体业务由当前组件执行。

## 参考资料

[旧版操作与命令](https://github.com/lixx0725/moe-mirror/blob/backup/pre-rebuild/docs/development/terminal.md) · [旧版数据与配置](https://github.com/lixx0725/moe-mirror/blob/backup/pre-rebuild/docs/development/data.md) · [输入、选区与拖拽](https://github.com/lixx0725/moe-mirror/blob/docs/rebuild-design/design/interaction.md) · [Run 与进度视图](https://github.com/lixx0725/moe-mirror/blob/docs/rebuild-design/design/run-view.md) · [重建实施顺序](https://github.com/lixx0725/moe-mirror/blob/docs/rebuild-design/design/roadmap.md)
