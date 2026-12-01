# Moe 使用的 Alacritty Terminal 0.26.0

此目录保存 crates.io 的 Alacritty Terminal 0.26.0 源码与 Apache 2.0 许可证。Moe 增加了同步接收应用报告的事件入口，以及随终端网格滚动、重排的单元格标记。标记由应用持有，覆盖单元格时失效，活动锚点消失后不再参与重排。

同步新版时以 crates.io 源码为基线，核对 `src/event.rs`、`src/term/mod.rs` 与 `src/term/cell.rs` 中的兼容改动。Moe 的锚点定位、Shell 报告以及可见行为在应用侧测试。
