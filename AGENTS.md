# Moe 仓库协作约定

1. 先读 README、docs/agent/status.md，再按任务查阅 architecture、interaction、command、runtime。以代码、测试和用户最新明确决定为准。出现差异先记录再修订。
2. **版本固定 0.0.1**。只有用户明确要求更新版本时才能调整 workspace.package.version。所有包继承 workspace，界面从 Cargo 获取版本。禁止自动递增、打标签或发 Release。
3. 当前阶段只验证 UI。保留模拟数据和显式模拟提示。不能因为路线图中有真实启动就接入扫描、进程、网络、数据库或更新器。
4. Rust 2024，优先最新稳定工具链和兼容的稳定依赖。提交 Cargo.lock，日常验证使用 --locked。避免无关的依赖刷新。
5. 中文文档和注释。结构体、字段、枚举及其含义、关键方法、平台差异、重要分支和 unsafe 安全条件用中文说明。日志和底层错误用英文，不记录搜索原文、剪贴板、凭据、脚本参数或环境变量值。
6. 业务保持独立于 GPUI。新能力先做小模块，存在真实替代实现再抽 trait。平台调用收拢在 moe-platform。保持命名单数。
7. 修改后按 CONTRIBUTING.md 验证。同步用户可见行为与接手清单，标注未验证的平台和风险。不要把 cargo check 写成已运行或已通过桌面验收。
