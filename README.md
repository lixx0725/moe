# Moe

个人桌面启动器 · Rust / GPUI · **0.0.1**

这一版用来试输入、选择和操作的手感。14 条应用数据都在程序内，点击或按 Enter 只会显示「模拟启动」。无需安装这些应用，Moe 也不会扫描系统、执行程序或请求网络。

## Windows 快速开始

准备 Git、Rust stable（MSVC 工具链）、Visual Studio Build Tools 的「使用 C++ 的桌面开发」和 Windows SDK。在 PowerShell 运行以下命令。

```powershell
git clone https://github.com/lixx0725/moe.git
cd moe
rustup update stable
cargo +stable run --locked
```

首次构建需要下载并编译 GPUI 依赖。后续可直接运行 `target\debug\moe.exe`。需要无控制台窗口时，运行 `cargo +stable build --release --locked`，然后打开 `target\release\moe.exe`。没有安装器或自动更新。

输入 `ch` 选中 Chrome，按 Enter 看反馈。试试 `wx`、`微信` 或 `weixin`。清空输入再按 ↓ 浏览全部样例。Ctrl+K 查看操作，Ctrl+Q 退出。Windows 尝试注册 Alt+Space。

## 阅读入口

- [使用指南与故障排查](docs/user/guide.md)
- [项目约定](AGENTS.md) · [当前进度与接手清单](docs/agent/status.md)
- [工程边界](docs/agent/architecture.md) · [交互与视觉](docs/agent/interaction.md)
- [命令、脚本与参数](docs/agent/command.md) · [存储、缓存与运行时](docs/agent/runtime.md)
- [开发与验证](CONTRIBUTING.md)

用户指南只描述可以试用的行为。设计文档中标为「规划」的内容不构成当前功能承诺。
