//! 连接工作区的布局模型、页签栏和独立的终端组件。

mod profile_picker;
mod tabs;

use std::collections::HashMap;

use gpui::{
    Context, Entity, FocusHandle, IntoElement, ScrollHandle, Subscription, Window, div, prelude::*,
    px, rgb,
};

use crate::{
    app::{AppServices, StartedSession},
    interaction::{CancelDrag, OpenProfilePicker, Scope, TabShortcut},
    logging::{Field, Kind, Subject},
    profile::Selection,
    session::SessionUpdate,
    workspace::{TabDirection, TabId, Workspace},
};

use self::profile_picker::ProfilePicker;
use super::terminal::TerminalView;

/// 一个页签在当前窗口中的呈现和事件订阅。
struct TabView {
    /// 独立的终端呈现，持有该会话的输入法状态。
    terminal: Entity<TerminalView>,
    /// 页签移除时取消对标题和退出通知的订阅。
    _updates: Subscription,
}

/// 工作区窗口内容，消费模型状态并处理原生控件操作。
pub(super) struct WorkspaceView {
    /// 页签、活动项、标题及关闭规则。
    workspace: Workspace,
    /// 没有可交互终端时保留窗口层的快捷键焦点。
    focus: FocusHandle,
    /// 按页签身份查找终端，后台终端继续处理会话事件。
    views: HashMap<TabId, TabView>,
    /// 创建下一会话所用的启动服务。
    services: AppServices,
    /// 页签栏横向滚动位置。
    tabs_scroll: ScrollHandle,
    /// 最近一次新建失败，显示在窗口内，便于从图形入口发现。
    notice: Option<String>,
    /// 页签栏打开的单选浮层，其焦点独立于活动终端。
    profile_picker: Option<ProfilePicker>,
}

impl WorkspaceView {
    /// 注册首个会话并聚焦其终端。
    pub(super) fn new(
        services: AppServices,
        first: StartedSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            workspace: Workspace::new(services.logger),
            focus: cx.focus_handle(),
            views: HashMap::new(),
            services,
            tabs_scroll: ScrollHandle::new(),
            notice: None,
            profile_picker: None,
        };
        view.attach(first, window, cx);
        view
    }

    /// 用默认或显式选择创建新页签，复用 CLI 的启动规则。
    fn open(&mut self, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.is_closing() {
            return;
        }
        match self.services.start_session(selection, Vec::new()) {
            Ok(started) => {
                self.notice = None;
                self.attach(started, window, cx);
            }
            Err(error) => {
                self.notice = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// 将独立终端挂到布局记录，并按页签身份订阅状态。
    fn attach(&mut self, started: StartedSession, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.workspace.active();
        let Some(id) = self.workspace.open(started.session.id(), started.title) else {
            return;
        };
        let terminal = cx.new(|cx| TerminalView::new(started.session, started.events, window, cx));
        let updates = cx.subscribe_in(&terminal, window, move |view, _, event, window, cx| {
            view.on_session_event(id, event, window, cx);
        });
        self.views.insert(
            id,
            TabView {
                terminal,
                _updates: updates,
            },
        );
        self.selection_changed(previous, window, cx);
    }

    /// 终端焦点、可见页签和窗口标题一起跟随新的活动项。
    fn selection_changed(
        &mut self,
        previous: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.workspace.active();
        window.set_window_title(self.workspace.title());
        if active == previous {
            return;
        }
        let scope = if active.is_some() {
            Scope::Terminal
        } else {
            Scope::Window
        };
        crate::logging::trace!(
            self.services.logger,
            Kind::InputFocusChanged,
            Subject::Window,
            "Changed the input focus",
            [Field::text("scope", scope.name())],
        );
        if let Some(old) = previous.and_then(|id| self.views.get(&id)) {
            old.terminal.update(cx, |view, _| view.deactivate());
        }
        if self.profile_picker.is_none() {
            self.focus_active(window, cx);
        }
        if let Some(index) = self
            .workspace
            .tabs()
            .iter()
            .position(|tab| Some(tab.id) == active)
        {
            self.tabs_scroll.scroll_to_item(index);
        }
    }

    /// 将焦点交还当前活动终端，活动页签结束时回退至窗口。
    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self
            .workspace
            .active()
            .and_then(|id| self.views.get(&id))
            .map_or_else(
                || self.focus.clone(),
                |view| view.terminal.read(cx).focus_handle(),
            );
        window.focus(&focus, cx);
    }

    /// 页签动作根据当前布局解析目标，随后复用与鼠标入口相同的操作。
    fn tab_action(&mut self, action: &TabShortcut, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            TabShortcut::New => self.open(Selection::Default, window, cx),
            TabShortcut::CloseActive => {
                if let Some(id) = self.workspace.active() {
                    self.close(id, window, cx);
                }
            }
            TabShortcut::Select(direction) => self.select_relative(*direction, window, cx),
        }
    }

    /// 将相对切换解析成稳定的页签身份。
    fn select_relative(
        &mut self,
        direction: TabDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.workspace.relative_tab(direction) {
            self.activate(id, window, cx);
        }
    }

    /// 更新活动页签和终端焦点。
    fn activate(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.workspace.active();
        if self.workspace.activate(id) {
            self.selection_changed(previous, window, cx);
            cx.notify();
        }
    }

    /// 指针直接携带被点中的页签，旧的焦点路径不参与目标解析。
    fn activate_from_tab_bar(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        crate::logging::trace!(
            self.services.logger,
            Kind::InputScopeHit,
            Subject::Tab(id.get()),
            "Selected a tab from the tab bar",
            [Field::text("scope", Scope::TabBar.name())],
        );
        self.activate(id, window, cx);
    }

    /// 开始回收一个页签的 PTY，其他会话继续运行。
    fn close(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.workspace.active();
        if self.workspace.close(id) {
            self.selection_changed(previous, window, cx);
            if self.request_terminal_close(id, cx) {
                self.remove(id, window, cx);
            }
            cx.notify();
        }
    }

    /// 统一关窗请求，仍有 PTY 待回收时保留窗口及事件循环。
    pub(super) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.stop_active_drag(window);
        self.profile_picker = None;
        let previous = self.workspace.active();
        self.workspace.close_window();
        self.selection_changed(previous, window, cx);
        let ids = self
            .workspace
            .tabs()
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>();
        for id in ids {
            if self.workspace.close(id) && self.request_terminal_close(id, cx) {
                self.workspace.remove(id);
                self.views.remove(&id);
            }
        }
        cx.notify();
        self.views.is_empty()
    }

    /// 返回 PTY 是否已释放，终端此时可以立即移除。
    fn request_terminal_close(&self, id: TabId, cx: &mut Context<Self>) -> bool {
        self.views
            .get(&id)
            .is_none_or(|view| view.terminal.update(cx, |view, _| view.request_close()))
    }

    /// 按会话所属的页签消费事件。隐藏页签的标题和退出也能到达这里。
    fn on_session_event(
        &mut self,
        id: TabId,
        event: &SessionUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SessionUpdate::Title(title) => {
                self.workspace.set_title(id, title.clone());
                if self.workspace.active() == Some(id) {
                    window.set_window_title(self.workspace.title());
                }
                cx.notify();
            }
            SessionUpdate::Finished(reason) => {
                if let Some(message) = reason.error_message()
                    && self.workspace.retain_failure(id, message)
                {
                    cx.notify();
                } else {
                    self.remove(id, window, cx);
                }
            }
            SessionUpdate::Redraw => {}
            SessionUpdate::DraftChanged => {
                if self.workspace.active() == Some(id) {
                    cx.notify();
                }
            }
        }
    }

    /// 移除已结束的页签，最后一个会话回收后关闭窗口。
    fn remove(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.workspace.active();
        self.workspace.remove(id);
        self.selection_changed(previous, window, cx);
        self.views.remove(&id);
        if self.views.is_empty() {
            window.remove_window();
        } else {
            cx.notify();
        }
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.workspace.active();
        let draft_notice = active
            .and_then(|id| self.views.get(&id))
            .and_then(|view| view.terminal.read(cx).draft_notice())
            .map(str::to_owned);
        let failure = self
            .workspace
            .tabs()
            .iter()
            .find(|tab| Some(tab.id) == active)
            .and_then(|tab| tab.failure);
        let mut keys = Scope::Window.key_context();
        if cx.has_active_drag() {
            keys.add("dragging");
        }
        if self.profile_picker.is_some() {
            keys.add("picker_open");
        }
        div()
            .id("workspace")
            .track_focus(&self.focus)
            .key_context(keys)
            .on_action(cx.listener(Self::tab_action))
            .on_action(cx.listener(|view, _: &OpenProfilePicker, window, cx| {
                view.open_profile_picker(window, cx);
            }))
            .on_action(|_: &CancelDrag, window, cx| {
                cx.stop_active_drag(window);
            })
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(0x17191e))
            .text_color(rgb(0xe2e5eb))
            .child(self.tab_bar(cx))
            .when_some(
                self.notice
                    .as_deref()
                    .or(failure)
                    .or(draft_notice.as_deref()),
                |view, notice| {
                    view.child(
                        div()
                            .flex_shrink_0()
                            .px(px(12.))
                            .py(px(6.))
                            .bg(rgb(0x452b2d))
                            .text_color(rgb(0xffd3d0))
                            .child(notice.to_owned()),
                    )
                },
            )
            .child(div().flex_1().min_h_0().overflow_hidden().when_some(
                active.and_then(|id| self.views.get(&id)),
                |container, view| container.child(view.terminal.clone()),
            ))
            .when_some(self.profile_picker.as_ref(), |view, picker| {
                view.child(self.profile_picker_overlay(picker, window.viewport_size(), cx))
            })
    }
}
