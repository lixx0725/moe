//! 与窗口和操作系统无关的原型状态机。索引仅在静态样例集内有效。
use std::collections::HashSet;

/// 模拟应用的展示信息，没有可执行路径。
pub struct Entry {
    /// 名称
    pub name: &'static str,
    /// 搜索别名，包含拼音
    aliases: &'static str,
    /// 图标语义名
    pub mark: &'static str,
    /// 图标底色
    pub color: u32,
}

/// 固定顺序保证每次试用可重复。
pub fn samples() -> Vec<Entry> {
    [
        (
            "Google Chrome",
            "chrome gc 谷歌浏览器 guge ggl lq",
            "browser",
            0x3277d6,
        ),
        ("Zed", "editor 编辑器 bianjiqi bjq", "editor", 0x354154),
        ("微信", "wechat weixin wx", "chat", 0x129e65),
        (
            "Visual Studio Code",
            "vs code vscode vsc 编辑器",
            "code",
            0x167ac1,
        ),
        (
            "Windows Terminal",
            "wt 终端 zhongduan zd",
            "terminal",
            0x252732,
        ),
        (
            "文件资源管理器",
            "explorer wenjian ziyuan guanliqi wjzyglq",
            "folder",
            0xd28b28,
        ),
        ("Figma", "设计 sheji sj", "design", 0x8853db),
        ("GitHub Desktop", "git ghd", "branch", 0x453866),
        (
            "Microsoft Edge",
            "msedge me 浏览器 liulanqi llq",
            "wave",
            0x04899e,
        ),
        ("计算器", "calculator calc jisuanqi jsq", "calc", 0x427c96),
        ("Obsidian", "笔记 biji bj", "gem", 0x7058cb),
        ("Spotify", "音乐 yinyue yy", "music", 0x158557),
        ("Notepad", "记事本 jishiben jsb", "note", 0x4581a4),
        ("JetBrains RustRover", "rust rr jb", "tool", 0xbe4972),
    ]
    .into_iter()
    .map(|(name, aliases, mark, color)| Entry {
        name,
        aliases,
        mark,
        color,
    })
    .collect()
}

/// 操作栏及快捷键共享同一组动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 仅显示模拟启动提示
    Open,
    /// 切换收藏
    Favorite,
    /// 隐藏当前条目
    Hide,
}
pub const ACTIONS: [Action; 3] = [Action::Open, Action::Favorite, Action::Hide];

/// 单次运行的交互数据。
pub struct Session {
    /// 固定候选集
    entries: Vec<Entry>,
    /// 当前查询
    query: String,
    /// 收藏的原始索引
    favorites: HashSet<usize>,
    /// 依次记录隐藏的条目，用于撤销
    hidden: Vec<usize>,
    /// 过滤后的原始索引
    matches: Vec<usize>,
    /// 选中结果在列表中的位置
    cursor: usize,
    /// 操作面板选中位置，空表示面板关闭
    panel: Option<usize>,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            entries: samples(),
            query: String::new(),
            favorites: HashSet::new(),
            hidden: vec![],
            matches: vec![],
            cursor: 0,
            panel: None,
        }
    }
}
impl Session {
    /// 空查询由方向键显式展开，普通输入变化重置选择。
    pub fn search(&mut self, q: &str, expand: bool) {
        self.query = q.trim().to_lowercase();
        self.panel = None;
        self.cursor = 0;
        self.matches.clear();
        if expand || !self.query.is_empty() {
            self.refresh();
        }
    }
    /// 收藏置顶，同组保持样例顺序。
    fn refresh(&mut self) {
        self.matches = self
            .entries
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                !self.hidden.contains(i)
                    && (e.name.to_lowercase().contains(&self.query)
                        || e.aliases.contains(&self.query))
            })
            .map(|(i, _)| i)
            .collect();
        self.matches.sort_by_key(|i| !self.favorites.contains(i));
        self.cursor = self.cursor.min(self.matches.len().saturating_sub(1));
    }
    pub fn expanded(&self) -> bool {
        !self.matches.is_empty()
            || !self.query.is_empty()
            || self.hidden.len() == self.entries.len()
    }
    pub fn len_results(&self) -> usize {
        self.matches.len()
    }
    pub fn entry(&self, index: usize) -> Option<(&Entry, bool)> {
        self.matches
            .get(index)
            .map(|i| (&self.entries[*i], self.favorites.contains(i)))
    }
    pub fn panel(&self) -> Option<usize> {
        self.panel
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn toggle_panel(&mut self) {
        self.panel = if self.panel.is_none() && !self.matches.is_empty() {
            Some(0)
        } else {
            None
        };
    }
    pub fn select(&mut self, index: usize) {
        if let Some(pos) = &mut self.panel {
            *pos = index.min(ACTIONS.len() - 1);
        } else {
            self.cursor = index.min(self.matches.len().saturating_sub(1));
        }
    }
    /// 单步循环，翻页停在边界。
    pub fn navigate(&mut self, delta: isize) {
        if !self.expanded() {
            self.search("", true);
            return;
        }
        let (index, n) = self
            .panel
            .map_or((self.cursor, self.matches.len()), |p| (p, ACTIONS.len()));
        if n == 0 {
            return;
        }
        self.select(if delta.abs() == 1 {
            (index as isize + delta).rem_euclid(n as isize) as usize
        } else {
            index.saturating_add_signed(delta)
        });
    }
    /// 统一处理默认动作、面板操作和直接快捷键。
    pub fn execute(&mut self, action: Option<Action>) -> Option<String> {
        let id = *self.matches.get(self.cursor)?;
        let name = self.entries[id].name;
        let action = action.unwrap_or(ACTIONS[self.panel.unwrap_or(0)]);
        self.panel = None;
        Some(match action {
            Action::Open => format!("模拟启动 · {name}"),
            Action::Favorite => {
                let added = self.favorites.insert(id);
                if !added {
                    self.favorites.remove(&id);
                }
                self.refresh();
                // 重排后继续选中同一应用。
                self.cursor = self
                    .matches
                    .iter()
                    .position(|i| *i == id)
                    .unwrap_or_default();
                format!(
                    "{} · {name}",
                    if added {
                        "已收藏"
                    } else {
                        "已取消收藏"
                    }
                )
            }
            Action::Hide => {
                self.hidden.push(id);
                self.refresh();
                "已隐藏 · Ctrl Z 撤销".into()
            }
        })
    }
    pub fn undo_hide(&mut self) -> bool {
        let Some(id) = self.hidden.pop() else {
            return false;
        };
        self.panel = None;
        self.refresh();
        if let Some(i) = self.matches.iter().position(|i| *i == id) {
            self.cursor = i;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_alias_and_resets() {
        let mut s = Session::default();
        for q in ["wx", "微信", "WEIXIN"] {
            s.search(q, false);
            assert_eq!(s.entry(0).unwrap().0.name, "微信");
        }
        s.search("", false);
        assert!(!s.expanded());
    }
    #[test]
    fn selection_follows_identity() {
        let mut s = Session::default();
        s.navigate(1);
        s.select(2);
        s.execute(Some(Action::Favorite));
        assert_eq!(s.cursor(), 0);
        assert!(s.entry(0).unwrap().1);
        s.toggle_panel();
        s.navigate(-1);
        s.execute(None);
        assert!(s.undo_hide());
        assert_eq!(s.entry(s.cursor()).unwrap().0.name, "微信");
    }
    #[test]
    fn empty_is_safe() {
        let mut s = Session::default();
        s.search("zzz", false);
        s.toggle_panel();
        s.navigate(-1);
        assert_eq!(s.execute(None), None);
        assert_eq!(s.panel(), None);
    }
    #[test]
    fn mock_only() {
        let mut s = Session::default();
        s.search("zed", false);
        assert_eq!(s.execute(None).as_deref(), Some("模拟启动 · Zed"));
    }
}
