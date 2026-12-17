# 开发与验证

默认成员为 moe。建议使用最新 stable，首次开发时安装 rustfmt 和 clippy。Linux 构建还需要相应的字体、X11 / Wayland、xkbcommon、图形与链接开发环境。Windows 为优先验收平台。

```sh
cargo fmt --all -- --check
cargo test --locked -p moe-core -p moe-platform
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --locked
```

跨目标检查可用 `rustup target add x86_64-pc-windows-msvc` 和 `cargo check --workspace --locked --target x86_64-pc-windows-msvc`。非 Windows 主机可能还需要 LLVM 资源编译器。检查不会生成 Windows 可执行文件。最终应在 Windows 本机构建并运行。

提交前检查 [桌面验收清单](docs/agent/status.md)。使用 `git config --local commit.template .gitmessage` 启用提交模板。建议以 feat、fix、docs、test、refactor 或 chore 开头，按目的拆分提交。不要提交个人配置、构建目录、日志或密钥。
