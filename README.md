# moe

moe 是使用 Rust 构建的原生终端模拟器，面向 Windows、Linux 和 macOS。在一个窗口内可以打开多个页签，每个页签运行独立的本机 Shell。终端支持基本 ANSI 输出、键盘及输入法输入、粘贴、窗口尺寸同步和会话退出。

终端缺省使用平台等宽字体。Windows 使用 Consolas，macOS 使用 Menlo，Linux 使用 DejaVu Sans Mono。

## 运行

在项目目录执行：

```text
cargo run --locked
```

使用 `cargo build --locked` 构建后，可直接运行 `target/debug/moe`。Windows 的可执行文件为 `target\debug\moe.exe`。Shell 从当前目录启动。执行 `exit` 会结束当前会话。关闭窗口会回收该窗口的所有会话。使用 `moe --version` 可在无图形环境下查询版本。

| 平台 | 构建依赖 | 默认 Shell |
| --- | --- | --- |
| Windows | MSVC C++ 工具和含 `fxc.exe` 的 Windows SDK | 优先 PowerShell 7，随后使用 Windows PowerShell 和命令提示符 |
| Linux | C/C++ 编译工具、pkg-config、Fontconfig、FreeType、X11、XCB、XKB 和 Wayland 开发包 | 当前账户的 Shell，回退到 `/bin/sh` |
| macOS | Xcode 构建工具 | 当前账户的 Shell，依次回退到 `/bin/zsh` 和 `/bin/sh` |

Ubuntu 使用的具体开发包见 [CI 配置](.github/workflows/ci.yml)。Rust 工具链以 `rust-toolchain.toml` 为准。

## 打包与安装

下载源码后，可在目标系统运行 `scripts/` 中对应的脚本生成 Windows 安装器、macOS DMG、Linux DEB 或便携包。依赖、命令及升级说明见[从源码构建安装包](docs/building.md)。

## 选择 Shell

`moe --shell <程序或路径>` 指定本次启动的 Shell。程序名从 PATH 查找，带目录的相对路径从当前工作目录解析。带空格的路径请用当前 Shell 的引用语法包为一个参数。`--` 后的参数按各自边界传给所选 Shell。省略 `--shell` 时使用上表的平台默认值。

Windows 示例

```powershell
moe --shell cmd.exe
moe --shell pwsh.exe -- -NoLogo
```

Linux 和 macOS 示例

```sh
moe --shell /bin/bash
```

构建后尚未把可执行文件加入 PATH 时，可以使用 `cargo run --locked -- --shell <程序>`。用 `moe --help` 查看参数。显式选择启动失败时，错误提示包含程序和原因。

## 用户配置

Moe 首次启动在用户配置目录生成 `config.toml`。它和 `profiles.toml`、`keymap.toml` 同目录。只需在用户文件中填写覆盖项。现有终端会在有效配置保存后更新字体、字号和网格大小。草稿编辑开关在下一个受管提示符生效。

```toml
[terminal]
font_family = "Maple Mono NF CN" # 使用已安装的字体，省略时按平台选择
font_size = 16
line_height = 1.43
font_fallbacks = []

[draft]
multiline = true

[workspace]
restore_on_startup = true
```

```sh
moe config defaults
moe config terminal-font-size
moe config terminal-font-size 16
moe config terminal-font-size --reset
moe config draft-multiline false
moe config workspace-restore-on-startup false
```

`terminal.font_fallbacks` 通过 TOML 修改。若首选字体不可用，使用平台字体并输出诊断。预览各字段说明与范围可运行 `moe config terminal-font-size --help`。改错时当前窗口保留上一份有效设置，CLI 拒绝写入无效配置。修改用户键表后也会校验，合法的新键表才会替换当前绑定。

### 工作区恢复

关窗时保存窗口位置和最后有效的页签、活动项及其目录。普通启动会按当前 Profile 重新打开这些页签。自定义 Profile 通过 `restore = true` 加入恢复，内置的交互式 Profile 默认加入。受管 PowerShell 会报告当前目录，其他会话使用已知的启动目录。显式启动使用本次参数，多个 Moe 实例并行时仅第一个尝试恢复。快照放在本机数据目录下的 `moe/state.toml`。

## Shell Profile

首次打开 Moe 时，程序会在用户配置目录下创建 `moe/profiles.toml`，已有文件按原样保留。Windows 的路径是 `%APPDATA%\moe\profiles.toml`，macOS 是 `~/Library/Application Support/moe/profiles.toml`，Linux 使用 `$XDG_CONFIG_HOME/moe/profiles.toml` 或 `~/.config/moe/profiles.toml`。普通启动、`+` 按钮和新建页签快捷键都使用 `default_profile`，默认是 `system`。每次创建会话会重新读取配置。

```toml
default_profile = "work"

[[profiles]]
id = "work"
name = "开发终端"
program = "bash"
args = ["-i"]
cwd = "./project"

[profiles.env]
MOE_ENV = "development"
```

| 平台 | `system` 的选择顺序 | 可显式选择的内置 ID |
| --- | --- | --- |
| Windows | PowerShell 7、Windows PowerShell、命令提示符 | `pwsh`、`windows-powershell`、`cmd` |
| macOS | 账户 Shell、`/bin/zsh`、`/bin/sh` | `sh`、`bash`、`zsh`、`fish` |
| Linux | 账户 Shell、`/bin/sh` | `sh`、`bash`、`zsh`、`fish` |

内置 ID 在相应程序存在时可用。通过同一个 ID 可以覆盖其显示名、参数或目录，省略 `args` 时继承默认参数，`args = []` 清空。参数逐项传递，`env` 只覆盖新会话的子进程环境。相对 `cwd` 按启动 Moe 时的目录解析，省略时使用该目录，必要时使用用户主目录。

`moe --profile work` 为首个页签选择模板，与 `--shell` 互斥。`--` 之后的参数追加到本次启动。选择的模板找不到或启动失败时，诊断会指出该模板。之后新建的页签仍使用 `default_profile`。

## 使用页签

点击 `+` 使用配置中的默认 Profile 启动会话。命令行指定的 Shell、Profile 和参数用在首个页签。点击页签即可切换，后台命令继续运行。拖动页签标题可以在当前窗口中重排，插入标记显示落点，按 `Esc` 取消拖拽。终端中用滚轮查看当前页签的历史，关闭按钮只结束所属会话。

## PowerShell 多行 Draft

通过 Profile 启动受支持的交互式 PowerShell 7 时，Moe 自动启用 Draft。配置重载后，`draft.multiline = false` 会立即禁止当前草稿新增换行，多行粘贴会提示并保留原文。已有草稿仍可编辑和提交。Windows 的 `system` Profile 选中 PowerShell 7 时也会启用。需要原生编辑器时，可给相应 Profile 设置 `draft = false`。直接用 `--shell` 启动或使用 `-Command`、`-File` 等参数时，由 Shell 自己处理输入。

可以通过 Profile Picker 或 `moe --profile pwsh-draft` 打开以下自定义 Profile。

```toml
[[profiles]]
id = "pwsh-draft"
program = "pwsh"
```

直接在终端提示符后输入或粘贴文本。Shell 报告就绪时，Moe 在终端网格记录这一轮提示符的输入位置。更换提示符主题时沿用同样的定位规则。`Shift+Enter` 换行，`Enter` 提交整段原文。确认接受后，终端保留一次命令回显。提交被拒绝或提示符位置丢失时保留草稿，并在通知区显示原因。运行期间的交互输入交给 PTY，可以使用 `Ctrl+C` 中断。

验收时在同一份多行草稿中赋值并执行 `Set-Location ..`，在下一份草稿用 `Get-Location` 和变量名验证会话状态。运行 `Start-Sleep -Seconds 10` 后按 `Ctrl+C`，再提交一条命令。安装 pwsh 后也可运行 `cargo test --locked pty_pwsh_draft -- --include-ignored --test-threads=1` 检查真实 PTY。

点击 `+` 旁的 `⌄`，或者触发 `profile.picker.open`，可以从当前可用的内置与自定义 Shell Profile 中选择一个。上下键移动高亮，按 `Enter` 或点击列表项打开新页签。按 `Esc` 或点击列表外关闭，焦点回到当前终端。列表在每次打开时重新读取 `profiles.toml`。

在终端输出中左键拖拽可选中文本，历史输出也可以选择。启用了鼠标上报的程序接收普通拖拽，按住 `Shift` 开始拖拽可使用 Moe 的选区。

可以用持续运行的命令验证。Windows 运行 `ping -t 127.0.0.1`，macOS 或 Linux 运行 `ping 127.0.0.1`。拖选一行输出，按 `Ctrl+C` 后把剪贴板粘贴到其他应用，确认命令仍在运行。回到 Moe，按 `Esc` 清除选区，再按 `Ctrl+C` 停止命令。

## 快捷键

| 动作 ID | Windows / Linux | macOS |
| --- | --- | --- |
| `tab.new` | `Ctrl+Shift+T` | `Cmd+Shift+T` |
| `tab.close` | `Ctrl+Shift+W` | `Cmd+W` |
| `tab.select.next` | `Ctrl+Tab` 或 `Ctrl+PageDown` | `Ctrl+Tab` 或 `Ctrl+PageDown` |
| `tab.select.previous` | `Ctrl+Shift+Tab` 或 `Ctrl+PageUp` | `Ctrl+Shift+Tab` 或 `Ctrl+PageUp` |
| `terminal.paste` | `Ctrl+Shift+V` | `Cmd+V` |
| `terminal.copy`（有选区） | `Ctrl+C` | `Ctrl+C` 或 `Cmd+C` |
| `terminal.selection.clear`（有选区） | `Esc` | `Esc` |
| `draft.submit`（受管提示符） | `Enter` | `Enter` |
| `draft.newline`（受管提示符） | `Shift+Enter` | `Shift+Enter` |
| `profile.picker.open` | `Ctrl+Alt+P` | `Cmd+Option+P` |

默认键表在 [`assets/keymap.toml`](assets/keymap.toml)。在用户配置目录的 `moe/keymap.toml` 写入要覆盖的动作，重启后生效。新版文件缺失时读取原有的 `moe/keybindings.toml`。配置目录在 Windows 通常是 `%APPDATA%`，Linux 是 `$XDG_CONFIG_HOME` 或 `~/.config`，macOS 是 `~/Library/Application Support`。

```toml
[bindings]
"tab.select.next" = ["control-tab", "alt-right"]
"tab.select.previous" = ["control-shift-tab", "alt-left"]
"terminal.copy" = ["primary-shift-c", "primary-c", "control-c"]
```

每个数组替换该动作的可修改默认键位，`[]` 清除这些键位。数组中的每个字符串是独立键位，空格分隔的是同一条多步序列。`primary` 在 macOS 表示 Command，在 Windows/Linux 表示 Ctrl。`control` 始终表示实体 Control，`alt` 在 macOS 表示 Option。旧拼法 `secondary` 和 `ctrl` 仍能读取。用户键位优先于同一作用域的普通默认键位，互相冲突的用户键位会报告错误并采用默认表。拖拽的 `Esc` 和 Picker 内的上下键、`Enter`、`Esc` 是固定绑定。终端正文里，未被快捷键接管的 `Ctrl+C` 和 `Ctrl+V` 仍会送入会话。

## 查看诊断日志

从控制台运行 `moe --log-level debug`，可在 stderr 查看会话启动、页签切换和终端尺寸等事件。可用级别为 `trace`、`debug`、`info`、`warn` 和 `error`，默认是 `warn`。

## 开发和验证

下一版本范围与后续待办见 [开发路线图](docs/roadmap.md)。

动作注册集中在 [`src/interaction/actions/`](src/interaction/actions/)，按业务域分文件。每条记录声明稳定 ID、作用域、生效条件和改键权限。新增动作后，在 `assets/keymap.toml` 为该 ID 配置默认键位。

```text
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

真实 PTY 验收覆盖默认 Shell、Unicode、实际行列数、`Ctrl+C` 后继续使用、自然退出和关闭清理，可以单独运行：

```text
cargo test --locked session::tests::pty_ -- --test-threads=1
```

图形验收时检查中文输入法、窗口缩放、字体对齐及运行命令时关窗。可用 `stty size` 或 PowerShell 的 `[Console]::WindowHeight` 与 `[Console]::WindowWidth` 检查 Shell 看到的尺寸。

CI 默认使用 Windows、Linux 和 macOS 的托管 runner。在 `main` 手动运行 **CI** 时，可以选一个已注册的自托管操作系统。自托管机器需提前准备相应的构建依赖。

## 许可

moe 的自有源码采用 [BSD Zero Clause License（0BSD）](LICENSE)。依赖包按各自许可证使用。
