# 命令、参数与用户脚本 · 规划

以下 TOML 是设计样例，0.0.1 没有解析器，也不会执行这些内容。

## 来源

内置命令由代码注册，元数据可由随包资源提供。内置 uuid 属于工具分组，有独立开关与 guid 别名。uuid 默认 v4，显式 uuid v4 解析到同一调用。base64 encode hello 可提供 b64e hello 快捷别名，解码独立 b64d，别名能绑定子命令。天气与 weather 指向同一命令，默认位置来自设置，显式位置只覆盖本次请求。

普通网址书签由用户管理，存 SQLite。需要参数的搜索模板与启动规则写进 command.toml。用户命令显示自己的标题，不能依赖内部翻译 key。系统内置高风险命令由代码提供，不允许用同名声明覆盖安全策略。

```toml
[gh]
title = "搜索 GitHub"
aliases = ["github"]
open = "https://github.com/search?q={query}"
params = [{ name = "query", rest = true, required = true }]

[zed]
title = "用 Zed 打开"
exec = ["zed", "{path}"]
params = [{ name = "path", kind = "path", default = "." }]

[serve]
title = "本地文件服务器"
exec = ["python", "-m", "http.server", "{port}", "--bind", "127.0.0.1"]
mode = "service"
params = [{ name = "port", kind = "port", default = 8080 }]

[lookup]
title = "查询本地资料"
exec = ["python", "lookup.py", "{query}"]
mode = "query"
params = [{ name = "query", rest = true, required = true }]
cache = { namespace = "result", ttl = "30m", vary = ["query"] }
```

## 调用约定

- 以互斥字段 open、exec 或 invoke 区分打开目标、进程参数数组、调用公开内置能力。无需重复 type。用户添加程序无需预注册 handler。Python、PowerShell、Node 等通过解释器加脚本路径统一走 exec。首选明确解释器绝对路径或虚拟环境。将来若有 shell 能力，需单独显式开启并提示风险。
- 参数声明顺序对应位置参数，模板用命名占位符。serve 8080 与 serve --port 8080 产生相同类型化参数。支持引号、带空格路径、-- 结束选项、尾部 rest。相同参数重复赋值直接提示。解析后补默认值并校验类型、必填、端口 1 到 65535 和路径能力。在输入框里显示下一个参数的轻提示，缺少必要参数时 Enter 进入补全。
- gh rust gpui 将整个尾部作为 query，按 URL 组件编码一次。exec 每个数组成员始终是一个参数，禁止把插值再按 shell 命令解析。zed . 使用调用者明确的 cwd 或确认可用的前台目录，无法获取时提示选择，避免意外使用安装目录。相对脚本路径以声明所在目录为基准。
- 拟用 {env:NAME}、{ctx:cwd} 指明外部值，和普通参数分离。只允许声明过的变量，不递归展开。机密优先通过子进程环境传递，避免进入命令行、缓存、提示和日志。模板解析失败保留上一份有效定义，显示字段位置。
- 注册时可由设置表单写入同一个文件，手工编辑先做哈希去重、解析和冲突检查。变更可执行内容需重新确认信任。普通程序和服务只有用户执行才启动。允许边输入边执行的查询必须单独授权，限制运行时间、返回大小、并发和进程树。服务显示运行状态、工作目录、停止入口及端口占用错误。文件服务示例仅绑定本机地址。
- 查询可返回文本或带协议版本的 JSON 数据，映射到受控 Item 和动作白名单。stderr 用于脱敏诊断。脚本不能把任意 UI、命令串或提权请求伪装成普通结果。工作流先支持顺序组合与类型校验，失败即停，复杂编排后置。
