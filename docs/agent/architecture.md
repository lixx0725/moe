# 工程边界与决策

## 当前实现

| 包 | 责任 | 限制 |
| --- | --- | --- |
| moe | 组装版本、路径、英文日志和 GPUI 事件循环 | 只做组合入口 |
| moe-core | Entry、Session、Action、固定样例和单元测试 | 纯 Rust，不引用 GPUI 和 OS |
| moe-ui | MoeContext、Launcher、输入订阅、按键、列表、主题、反馈 | UI 状态在窗口内，业务动作统一进入 Session |
| moe-platform | AppPaths、Position、Windows 热键和窗口句柄 | 原生句柄只在 UI 线程临时使用 |

当前数据流为 InputEvent → Session.search → 列表 → Session.execute → 窗口轻提示。静态样例允许使用原始数组下标作为本次运行的身份，排序后的行号只代表位置。当前 MoeContext 只传入路径和版本。窗口状态文件缺失按首次启动处理，格式错误时记录警告并回到默认位置，日志失败退回标准错误。

## 规划 · 何时增加抽象

保持内置、个人使用、扩展收敛。无动态库插件或插件市场。用户脚本有受限的进程与数据协议，不能直接挂载 UI 或读取内部对象。初期四包足够。数据库、CLI 或其他可独立编译且有明确依赖方向的组件真正出现再拆包。每个小工具优先单独模块。

- Query 是一次搜索请求，含原文、作用域、上下文快照和递增序号。Provider 按作用域产出 Item。输入 chr 走默认路由，无需拼装一串 app.search 命令。内部可显式调用同一搜索服务。
- Item 持有稳定 ID、展示数据、类型化 Value 及可用动作。Action 描述作用于目标的操作，Command 负责执行。Invocation 记录命令、目标、校验后参数、调用来源和上下文。Outcome 表示结果列表、值、反馈、导航或任务句柄。CLI、输入框、快捷键调用同一实现。
- Value 最小集合为 Text、Url、File、Image、Entity、List。磁盘图片、exe、lnk 都是 File，通过元数据和能力判断动作。没有路径的剪贴板位图使用 Image 引用，保留原始来源。Entity 通过领域和 ID 指向应用、书签等。避免将大图复制到每行。
- 优先用枚举描述封闭集合，结构体管理状态，自由函数负责纯转换。候选 trait 为 SearchProvider、CommandHandler、Platform 与 WeatherProvider。只有出现并行实现或隔离测试需求时才提取。避免通用 Repository<T>。例如 todo::Store 提供按业务命名的查询和事务。存储对象不持有 GPUI 实体。
- thiserror 定义各模块可判断的错误，保留 source。顶层附操作上下文并统一记录一次。界面通过消息 ID 和参数本地化，日志持续英文。避免用户数据进入 Display 和日志。重复声明明确后再考虑 macro_rules! 生成元数据；过程宏仅在确有必要时使用。CLI 可见性、类型、默认值、校验与帮助属于同一声明。

## 规划 · 身份和生命周期

稳定语义 ID 用单数领域，例如 app.launch、system.recycle_bin.empty、weather.refresh_interval。复杂域用 domain.group.name，简单域允许 domain.name。区分 ActionId、CommandId、SettingId、EntityId，不能用翻译、快捷键、数组序号或路径充当长期身份。内置功能可用 uuid、weather 等短命令名指向规范 ID。

用户应用和书签等记录采用 10 位小写 NanoID，候选字母表为 23456789abcdefghjkmnpqrstuvwxyz。数据库唯一约束，冲突重新生成。脚本声明使用用户定义的稳定 key，另加来源命名空间，修改标题不改变身份。扫描通过平台标识、规范化目标及参数区别实例，维护来源集合。相同 exe 的不同启动参数不可随意合并。重复扫描更新已有记录并保存收藏、别名、隐藏和新增标记。扫描来源不可直接删除，可隐藏或禁用；手动添加的 exe、快捷方式、书签和用户声明可以删除。移除一个来源不能误删其他来源的绑定。
