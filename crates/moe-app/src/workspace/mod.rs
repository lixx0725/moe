//! 决定工作区的页签顺序、激活和关闭规则。
pub(crate) mod state;

use crate::{
    logging::{Field, Kind, Logger, Subject},
    session::SessionId,
};

/// 工作区中稳定的页签身份。选择和关闭操作不依赖列表位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TabId(u64);

impl TabId {
    /// 返回绘制和诊断使用的数字。
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// 将页签关联到诊断事件。
    fn subject(self) -> Subject {
        Subject::Tab(self.0)
    }
}

/// 一个页签只引用一个会话。进程和终端状态由会话管理。
pub(crate) struct Tab {
    /// 页签身份。
    pub(crate) id: TabId,
    /// 对应终端会话的身份。
    pub(crate) session: SessionId,
    /// 没有 OSC 标题时显示的 Shell 名称。
    default_title: String,
    /// Shell 最近一次设置的标题。
    title: Option<String>,
    /// 已请求关闭，等待 PTY 回收。
    pub(crate) closing: bool,
    /// 异常停止后显示在终端上方的诊断。
    pub(crate) failure: Option<&'static str>,
}

impl Tab {
    /// 读取当前页签可见的标题。
    pub(crate) fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.default_title)
    }
}

/// 沿当前页签显示顺序切换的方向。
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum TabDirection {
    /// 向右查找，越过末尾后从头继续。
    Next,
    /// 向左查找，越过开头后从末尾继续。
    Previous,
}

/// 将源页签插入目标页签哪一侧。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DropSide {
    /// 源页签将位于目标左侧。
    Before,
    /// 源页签将位于目标右侧。
    After,
}

/// 窗口内的布局和选择状态，可独立于界面框架测试。
pub(crate) struct Workspace {
    /// 按显示顺序排列的页签。
    tabs: Vec<Tab>,
    /// 当前可交互的页签。
    active: Option<TabId>,
    /// 下一个页签编号。
    next_tab: u64,
    /// 窗口已请求关闭，等待所有会话回收。
    closing: bool,
    /// 此工作区的诊断入口。
    logger: Logger,
}

impl Workspace {
    pub(crate) const DEFAULT_TITLE: &str = "moe";

    /// 创建没有会话的工作区。
    pub(crate) fn new(logger: Logger) -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
            next_tab: 1,
            closing: false,
            logger,
        }
    }

    /// 读取当前窗口的页签顺序。
    pub(crate) fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// 读取当前活动页签的身份。
    pub(crate) fn active(&self) -> Option<TabId> {
        self.active
    }

    /// 读取当前窗口标题。
    pub(crate) fn title(&self) -> &str {
        self.active
            .and_then(|active| self.tabs.iter().find(|tab| tab.id == active))
            .map_or(Self::DEFAULT_TITLE, Tab::title)
    }

    /// 返回是否正在等待关窗。关窗期间拒绝新页签或切换。
    pub(crate) fn is_closing(&self) -> bool {
        self.closing
    }

    /// 加入一个独立会话，并激活刚创建的页签。
    pub(crate) fn open(&mut self, session: SessionId, title: String) -> Option<TabId> {
        if self.closing {
            return None;
        }
        let id = TabId(self.next_tab);
        self.next_tab += 1;
        self.tabs.push(Tab {
            id,
            session,
            default_title: title,
            title: None,
            closing: false,
            failure: None,
        });
        crate::logging::debug!(
            self.logger,
            Kind::TabOpened,
            id.subject(),
            "Opened a terminal tab",
            [Field::number("session", session.get())],
        );
        self.set_active(Some(id));
        Some(id)
    }

    /// 切换到仍可展示的页签，返回选择是否实际改变。
    pub(crate) fn activate(&mut self, id: TabId) -> bool {
        if self.closing
            || self.active == Some(id)
            || !self.tabs.iter().any(|tab| tab.id == id && !tab.closing)
        {
            return false;
        }
        self.set_active(Some(id));
        true
    }

    /// 查找可以激活的相邻页签，跳过正在关闭的会话。
    pub(crate) fn relative_tab(&self, direction: TabDirection) -> Option<TabId> {
        let active = self.active?;
        let index = self.tabs.iter().position(|tab| tab.id == active)?;
        let left = &self.tabs[..index];
        let right = &self.tabs[index + 1..];
        let tab = match direction {
            TabDirection::Next => right.iter().chain(left).find(|tab| !tab.closing),
            TabDirection::Previous => left
                .iter()
                .rev()
                .chain(right.iter().rev())
                .find(|tab| !tab.closing),
        };
        tab.map(|tab| tab.id)
    }

    /// 按当前顺序给出落点预览。源、目标失效或相同均无落点。
    pub(crate) fn drop_side(&self, source: TabId, target: TabId) -> Option<DropSide> {
        let (from, to) = self.move_indices(source, target)?;
        Some(if from < to {
            DropSide::After
        } else {
            DropSide::Before
        })
    }

    /// 在松手时重新验证双方身份，只更新顺序，保留活动页签及会话。
    pub(crate) fn move_tab(&mut self, source: TabId, target: TabId) -> bool {
        let Some((from, to)) = self.move_indices(source, target) else {
            return false;
        };
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        true
    }

    /// 预览和提交使用相同的规则，位置仅在当前操作内有效。
    fn move_indices(&self, source: TabId, target: TabId) -> Option<(usize, usize)> {
        if self.closing || source == target {
            return None;
        }
        let locate = |id| {
            self.tabs
                .iter()
                .position(|tab| tab.id == id && !tab.closing)
        };
        Some((locate(source)?, locate(target)?))
    }

    /// 请求关闭一个页签，立即将焦点目标移到最近的可用页签。
    pub(crate) fn close(&mut self, id: TabId) -> bool {
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.id == id && !tab.closing)
        else {
            return false;
        };
        self.tabs[index].closing = true;
        if self.active == Some(id) {
            self.set_active(self.neighbor(index));
        }
        true
    }

    /// 资源回收完成后移除页签，后台页签的退出不改变当前选择。
    pub(crate) fn remove(&mut self, id: TabId) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        if self.active == Some(id) {
            self.set_active(self.neighbor(index));
        }
        let removed = self.tabs.remove(index);
        crate::logging::debug!(
            self.logger,
            Kind::TabClosed,
            id.subject(),
            "Closed the terminal tab",
            [Field::number("session", removed.session.get())],
        );
    }

    /// 将已收到的终端标题存到对应页签。
    pub(crate) fn set_title(&mut self, id: TabId, title: Option<String>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
            tab.title = title.filter(|title| !title.trim().is_empty());
        }
    }

    /// 保留异常退出的画面，直到用户关闭页签。
    pub(crate) fn retain_failure(&mut self, id: TabId, message: &'static str) -> bool {
        if self.closing {
            return false;
        }
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id && !tab.closing)
        {
            tab.failure = Some(message);
            return true;
        }
        false
    }

    /// 统一停止窗口内的输入与页签操作，随后等待所有回收通知。
    pub(crate) fn close_window(&mut self) {
        if !self.closing {
            self.closing = true;
            self.active = None;
            crate::logging::debug!(
                self.logger,
                Kind::WindowClosing,
                Subject::Window,
                "Closing the workspace window",
                [],
            );
        }
    }

    /// 活动项消失时，优先选右侧仍可显示的页签，其次选左侧。
    fn neighbor(&self, index: usize) -> Option<TabId> {
        if self.closing {
            return None;
        }
        self.tabs[index + 1..]
            .iter()
            .chain(self.tabs[..index].iter().rev())
            .find(|tab| !tab.closing)
            .map(|tab| tab.id)
    }

    /// 更新活动页签，并记录前后页签及目标会话。
    fn set_active(&mut self, next: Option<TabId>) {
        let previous = std::mem::replace(&mut self.active, next);
        if let Some(tab) = next.and_then(|id| self.tabs.iter().find(|tab| tab.id == id)) {
            let mut fields = vec![Field::number("session", tab.session.get())];
            if let Some(previous) = previous {
                fields.push(Field::number("previous_tab", previous.get()));
            }
            crate::logging::debug!(
                self.logger,
                Kind::TabActivated,
                tab.id.subject(),
                "Activated the terminal tab",
                fields,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 模拟三个真实会话加入工作区。
    fn workspace() -> (Workspace, [TabId; 3]) {
        let mut workspace = Workspace::new(Logger::default());
        let tabs = ["A", "B", "C"].map(|title| {
            workspace
                .open(SessionId::allocate(), title.to_owned())
                .unwrap()
        });
        (workspace, tabs)
    }

    #[test]
    fn closing_the_current_tab_prefers_the_right_then_the_left() {
        let (mut workspace, [a, b, c]) = workspace();
        assert!(workspace.activate(b));
        assert!(workspace.close(b));
        assert_eq!(workspace.active(), Some(c));
        assert!(!workspace.activate(b));
        workspace.remove(b);
        assert_eq!(workspace.active(), Some(c));
        workspace.remove(c);
        assert_eq!(workspace.active(), Some(a));
        workspace.remove(a);
        assert_eq!(workspace.active(), None);
    }

    #[test]
    fn background_events_and_window_shutdown_keep_selection_consistent() {
        let (mut workspace, [a, b, c]) = workspace();
        workspace.set_title(a, Some("Background".into()));
        assert_eq!(workspace.title(), "C");
        workspace.remove(b);
        assert_eq!(workspace.active(), Some(c));
        assert!(workspace.activate(a));
        assert_eq!(workspace.title(), "Background");

        workspace.close_window();
        assert!(!workspace.activate(c));
        assert!(
            workspace
                .open(SessionId::allocate(), "Late".into())
                .is_none()
        );
        assert!(!workspace.retain_failure(a, "PTY stopped"));
        workspace.remove(a);
        workspace.remove(c);
        assert!(workspace.tabs().is_empty());
    }

    #[test]
    fn relative_selection_wraps_and_skips_closing_tabs() {
        let (mut workspace, [a, b, c]) = workspace();
        assert!(workspace.close(b));
        assert_eq!(workspace.relative_tab(TabDirection::Next), Some(a));
        assert_eq!(workspace.relative_tab(TabDirection::Previous), Some(a));
        assert!(workspace.activate(a));
        assert_eq!(workspace.relative_tab(TabDirection::Previous), Some(c));
        assert!(workspace.close(c));
        assert_eq!(workspace.relative_tab(TabDirection::Next), None);
    }

    #[test]
    fn moving_a_tab_preserves_its_session_and_rechecks_the_drop_target() {
        let (mut workspace, [a, b, c]) = workspace();
        let session = workspace.tabs()[0].session;
        assert!(workspace.activate(a));
        assert_eq!(workspace.drop_side(a, c), Some(DropSide::After));
        assert!(workspace.move_tab(a, c));
        assert_eq!(
            workspace
                .tabs()
                .iter()
                .map(|tab| tab.id)
                .collect::<Vec<_>>(),
            [b, c, a]
        );
        assert_eq!(workspace.active(), Some(a));
        assert_eq!(workspace.tabs()[2].session, session);

        assert_eq!(workspace.drop_side(a, b), Some(DropSide::Before));
        assert!(workspace.close(b));
        assert!(!workspace.move_tab(a, b));
        workspace.remove(b);
        assert!(!workspace.move_tab(a, b));
        assert!(workspace.move_tab(a, c));
        assert_eq!(
            workspace
                .tabs()
                .iter()
                .map(|tab| tab.id)
                .collect::<Vec<_>>(),
            [a, c]
        );
        assert_eq!(workspace.active(), Some(a));
        assert_eq!(workspace.tabs()[0].session, session);
    }
}
