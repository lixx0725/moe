//! 单窗口启动器。业务状态与 GPUI 控件分离。
use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{Input, InputEvent, InputState},
};
use moe_core::{ACTIONS, Action, Session};
use moe_platform::{AppPaths, Position};
use std::time::Duration;
mod clock;
mod icon;
mod motion;
mod view;
use std::time::Instant;

const WIDTH: f32 = 600.;
const HEADER: f32 = 62.;
const ROW: f32 = 44.;
const BOTTOM: f32 = 9.;
const RADIUS: f32 = 20.;
const PAGE: usize = 8;

/// 从启动入口注入的只读运行信息。
pub struct MoeContext {
    /// 用户目录不可用时仍可试用
    pub paths: Option<AppPaths>,
    /// 来自 Cargo 的统一版本
    pub version: &'static str,
}

/// 恢复时预留展开高度，拔掉外接显示器后回到主屏。
fn initial_bounds(paths: Option<&AppPaths>, cx: &App) -> Bounds<Pixels> {
    let saved = paths.and_then(|p| {
        p.load().unwrap_or_else(|e| {
            tracing::warn!(error=%e,"Ignoring invalid position");
            None
        })
    });
    let size = size(px(WIDTH), px(HEADER));
    let max_height = px(HEADER + ROW * PAGE as f32 + BOTTOM);
    if let Some(pos) = saved {
        let origin = point(px(pos.x), px(pos.y));
        for d in cx.displays() {
            let b = d.visible_bounds();
            if b.contains(&origin) && b.size.width >= size.width && b.size.height >= max_height {
                return Bounds::new(
                    point(
                        origin.x.min(b.right() - size.width),
                        origin.y.min(b.bottom() - max_height),
                    ),
                    size,
                );
            }
        }
    }
    let mut b = Bounds::centered(None, size, cx);
    if let Some(d) = cx.primary_display() {
        let area = d.visible_bounds();
        b.origin.y = area.origin.y + (area.size.height - max_height).max(px(0.)) * 0.42;
    }
    b
}

/// Windows 的原生亚克力会覆盖矩形非客户区，改由客户区单独绘制背景。
pub fn open(context: MoeContext, cx: &mut App) {
    gpui_component::init(cx);
    let dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    apply_theme(dark, cx);
    #[cfg(windows)]
    let (tx, rx) = async_channel::bounded(1);
    #[cfg(windows)]
    let manager = moe_platform::native::register(tx)
        .map_err(|e| tracing::warn!(error=%e,"Alt+Space unavailable"))
        .ok();
    #[cfg(windows)]
    let registered = manager.is_some();
    #[cfg(not(windows))]
    let registered = false;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(initial_bounds(
            context.paths.as_ref(),
            cx,
        ))),
        titlebar: None,
        is_resizable: false,
        kind: if registered {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        #[cfg(windows)]
        window_background: WindowBackgroundAppearance::Transparent,
        #[cfg(not(windows))]
        window_background: WindowBackgroundAppearance::Blurred,
        ..Default::default()
    };
    let result = cx.open_window(options, move |window, cx| {
        window.set_window_title("Moe");
        #[cfg(windows)]
        if let Err(status) = moe_platform::native::disable_frame(window) {
            tracing::warn!(status, "Failed to disable non-client rendering");
        }
        let view = cx.new(|cx| Launcher::new(context, dark, window, cx));
        #[cfg(windows)]
        if let Some(manager) = manager {
            view.update(cx, |this, cx| {
                this.registered = true;
                cx.spawn_in(window, async move |weak, cx| {
                    let _manager = manager;
                    while rx.recv().await.is_ok() {
                        if cx
                            .update(|w, cx| {
                                weak.update(cx, |this, cx| {
                                    if w.is_window_active() && !this.hidden {
                                        this.dismiss(w, cx);
                                    } else {
                                        moe_platform::native::visible(w, true);
                                        this.hidden = false;
                                        this.motion.intro.settle(0.);
                                        this.motion.intro.target(1., Instant::now());
                                        cx.notify();
                                        w.activate_window();
                                        this.focus(w, cx);
                                    }
                                })
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            });
        }
        cx.new(|cx| Root::new(view, window, cx).bg(rgba(0x00000000)))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = result.await {
            tracing::error!(error=%e,"Failed to open window");
            cx.update(|cx| cx.quit());
        } else {
            cx.update(|cx| cx.activate(true));
        }
    })
    .detach();
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit()
        }
    })
    .detach();
}

fn apply_theme(dark: bool, cx: &mut App) {
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    if let Some(font) = cx
        .text_system()
        .all_font_names()
        .into_iter()
        .find(|f| f.eq_ignore_ascii_case("Maple Mono NF CN"))
    {
        Theme::global_mut(cx).font_family = font.into();
    }
}

/// 窗口私有的交互状态，重建窗口即重置。
struct Launcher {
    /// 所有动效共享一条绘制时间线
    motion: motion::Motion,
    #[cfg(windows)]
    /// 原生窗口区域与内容圆角保持一致
    corners: moe_platform::native::Corners,
    /// 路径和版本
    context: MoeContext,
    /// 原生输入组件负责选区与输入法
    input: Entity<InputState>,
    /// 模拟数据与选择状态
    session: Session,
    /// 当前颜色方案
    dark: bool,
    /// 按住 Ctrl 才展示编号
    ctrl: bool,
    /// 轻提示文字
    notice: Option<String>,
    /// 仅在隐藏提示可见时覆盖输入框的撤销键
    can_restore: bool,
    /// 新提示替换旧提示时取消定时器
    timer: Option<Task<()>>,
    /// 合并连续的窗口拖动
    saving: Option<Task<()>>,
    /// 是否可以安全隐藏到后台
    #[cfg(windows)]
    registered: bool,
    #[cfg(windows)]
    /// 记录系统窗口隐藏状态
    hidden: bool,
}
impl Launcher {
    fn new(context: MoeContext, dark: bool, w: &mut Window, cx: &mut Context<Self>) -> Self {
        clock::start(w, cx);
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("搜索应用或输入关键词"));
        // 组件自带的按键绑定早于普通键盘事件。先处理启动器快捷键，
        // 其余按键继续走输入组件的编辑、选区与撤销逻辑。
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let _ = weak.update(cx, |this, cx| this.key(event, window, cx));
        })
        .detach();
        cx.subscribe_in(&input, w, |this, i, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                this.session.search(&i.read(cx).value(), false);
                this.notice = None;
                this.sync(w, cx);
            }
        })
        .detach();
        cx.observe_window_bounds(w, |this, w, cx| {
            let Some(paths) = this.context.paths.clone() else {
                return;
            };
            let origin = w.bounds().origin;
            let pos = Position {
                x: origin.x.into(),
                y: origin.y.into(),
            };
            if pos.x <= -30000. || pos.y <= -30000. {
                return;
            }
            let delay = cx.background_executor().timer(Duration::from_millis(350));
            this.saving = Some(cx.background_executor().spawn(async move {
                delay.await;
                if let Err(e) = paths.save(pos) {
                    tracing::warn!(error=%e,"Failed to save position");
                }
            }));
        })
        .detach();
        input.update(cx, |i, cx| i.focus(w, cx));
        Self {
            motion: motion::Motion::new(HEADER),
            #[cfg(windows)]
            corners: Default::default(),
            context,
            input,
            session: Session::default(),
            dark,
            ctrl: false,
            notice: None,
            can_restore: false,
            timer: None,
            saving: None,
            #[cfg(windows)]
            registered: false,
            #[cfg(windows)]
            hidden: false,
        }
    }
    fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.focus(w, cx));
    }
    fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_value("", w, cx));
        self.session.search("", false);
        self.motion.height.settle(HEADER);
        if self.motion.requested != HEADER {
            self.motion.requested = HEADER;
            w.resize(size(px(WIDTH), px(HEADER)));
        }
        self.ctrl = false;
        self.notice = None;
        self.sync(w, cx);
        #[cfg(windows)]
        if self.registered {
            self.hidden = true;
            moe_platform::native::visible(w, false);
            return;
        }
        w.minimize_window();
    }
    /// 用同一个分页起点计算可见行及数字快捷键，防止错选。
    fn sync(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let visible = visible_rows(&self.session);
        let rows = visible.len().max(1);
        let height = if self.session.expanded() {
            HEADER + ROW * rows as f32 + BOTTOM
        } else {
            HEADER
        };
        let now = Instant::now();
        let page = (
            self.session.expanded(),
            self.session.panel().is_some(),
            visible.start,
        );
        let position = self
            .session
            .panel()
            .unwrap_or(self.session.cursor() - visible.start) as f32
            * ROW;
        if self.motion.page != page {
            self.motion.page = page;
            self.motion.reveal.settle(0.);
            self.motion.reveal.target(1., now);
            self.motion.cursor.settle(position);
        } else {
            self.motion.cursor.target(position, now);
        }
        self.motion.height.target(height, now);
        cx.notify();
    }
    fn message(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice = Some(text);
        let delay = cx.background_executor().timer(Duration::from_millis(2600));
        self.timer = Some(cx.spawn(async move |weak, cx| {
            delay.await;
            let _ = weak.update(cx, |this, cx| {
                this.notice = None;
                cx.notify();
            });
        }));
    }
    fn run(&mut self, a: Option<Action>, w: &mut Window, cx: &mut Context<Self>) {
        let count = self.session.len_results();
        if let Some(msg) = self.session.execute(a) {
            self.can_restore = self.session.len_results() < count;
            self.message(msg, cx);
        }
        self.focus(w, cx);
        self.sync(w, cx);
    }
    /// 输入法组词时，方向键、回车与 Esc 全部交还输入组件。
    fn key(&mut self, e: &KeystrokeEvent, w: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if self.input.read(cx).is_composing() || m.alt || m.platform || m.shift {
            return;
        }
        let panel = self.session.panel().is_some();
        let key = e.keystroke.key.as_str();

        match (m.control, key) {
            (false, "escape") if panel => self.session.toggle_panel(),
            (false, "escape") => self.dismiss(w, cx),
            (false, "down") => self.session.navigate(1),
            (false, "up") => self.session.navigate(-1),
            (false, "pageup") => self.session.navigate(-(PAGE as isize)),
            (false, "pagedown") => self.session.navigate(PAGE as isize),
            (true, "home") => self.session.select(0),
            (true, "end") => self.session.select(usize::MAX),
            (false, "enter") => self.run(None, w, cx),
            (true, "k") => self.session.toggle_panel(),
            (true, "f") => self.run(Some(Action::Favorite), w, cx),
            (true, "h") => self.run(Some(Action::Hide), w, cx),
            (true, "z")
                if self.can_restore && self.notice.is_some() && self.session.undo_hide() =>
            {
                self.can_restore = false;
                self.message("已恢复".into(), cx)
            }
            (true, "q") => cx.quit(),
            (true, "t") => {
                self.dark = !self.dark;
                apply_theme(self.dark, cx);
            }
            (true, digit) if digit.len() == 1 && ("1"..="9").contains(&digit) => {
                let slot = usize::from(digit.as_bytes()[0] - b'1');
                if let Some(index) = visible_rows(&self.session).nth(slot) {
                    self.session.select(index);
                    self.run(None, w, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
        self.sync(w, cx);
    }
}

/// 绘制、点击与数字键共用当前层的索引范围。面板不会沿用底层应用的分页偏移。
fn visible_rows(session: &Session) -> std::ops::Range<usize> {
    if session.panel().is_some() {
        return 0..ACTIONS.len();
    }
    let start = session.cursor() / PAGE * PAGE;
    start..(start + PAGE).min(session.len_results())
}

#[cfg(test)]
mod shortcut_tests {
    use super::{PAGE, Session, visible_rows};

    #[test]
    fn panel_numbers_target_the_selected_app_across_pages() {
        let mut s = Session::default();
        s.search("", true);
        s.select(PAGE + 1);
        let name = s.entry(s.cursor()).unwrap().0.name;
        assert_eq!(visible_rows(&s).next(), Some(PAGE));
        s.toggle_panel();
        assert_eq!(visible_rows(&s).nth(3), None);
        let index = visible_rows(&s).nth(1).unwrap();
        s.select(index);
        s.execute(None);
        let (app, favorite) = s.entry(s.cursor()).unwrap();
        assert_eq!(app.name, name);
        assert!(favorite);
        assert_eq!(s.panel(), None);
    }

    #[test]
    fn panel_open_and_hide_use_only_visible_slots() {
        let mut s = Session::default();
        s.search("wx", false);
        assert_eq!(visible_rows(&s).nth(1), None);
        s.toggle_panel();
        s.select(visible_rows(&s).next().unwrap());
        assert_eq!(s.execute(None).as_deref(), Some("模拟启动 · 微信"));
        s.toggle_panel();
        s.select(visible_rows(&s).nth(2).unwrap());
        s.execute(None);
        assert!(visible_rows(&s).is_empty());
        assert!(s.undo_hide());
    }
}
