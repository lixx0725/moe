//! 原型使用内嵌的单色线图，保留各应用的识别色，无需访问本机图标。
use gpui::*;

/// 统一 24 单位画布与圆头笔触，SVG 遮罩由 GPUI 按内容缓存。
pub(super) fn symbol(name: &str, side: f32) -> Svg {
    let path = match name {
        "search" => "M16.5 16.5 21 21 M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0Z",
        "open" => "M10 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4M10 14 20 4M13 4h7v7",
        "star" => "M12 2.7 15 9l6.7.9-4.9 4.8 1.1 6.6-5.9-3.2-5.9 3.2 1.1-6.6-4.9-4.8L9 9Z",
        "hide" => {
            "M3 3l18 18M9 5.5C15 3 20 9 22 12l-2.5 3.4M6 7C4 8 3 10 2 12q6 10 15 5M9 10a3 3 0 0 0 4 5"
        }
        "enter" => "M20 5v7q0 3-3 3H4m5-5-5 5 5 5",
        "browser" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM3 12h18M12 3Q4 12 12 21Q20 12 12 3Z",
        "editor" => "M4 8V4h16L4 20h16v-4M10 4h10v10",
        "chat" => {
            "M12 16H9l-4 2 1-4a6 6 0 0 1-3-5C3 1 17 1 17 9M21 18l1 3-4-1c-9 1-10-10-1-10 5 0 7 5 4 8ZM8 9h.2M12 9h.2"
        }
        "code" => "M8 6 2 12l6 6M16 6l6 6-6 6M14 3l-4 18",
        "terminal" => "M4 6l6 6-6 6M12 18h8",
        "folder" => {
            "M3 19V6a2 2 0 0 1 2-2h5l3 3h6a2 2 0 0 1 2 2v10a1 1 0 0 1-1 1H4q-1 0-1-1ZM3 10h18"
        }
        "design" => {
            "M12 3H9a3 3 0 0 0 0 6h6a3 3 0 0 0 0-6h-3v15a3 3 0 1 1-3-3h3M9 9a3 3 0 1 0 0 6M12 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0Z"
        }
        "branch" => {
            "M7 8v8m0-8a2.5 2.5 0 1 1 0-5 2.5 2.5 0 1 1 0 5Zm0 8a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5ZM17 8a2.5 2.5 0 1 0 0-5 2.5 2.5 0 1 0 0 5ZM17 8q0 6-9 6"
        }
        "wave" => "M21 12c0-11-16-13-18-1q9-9 14 1H8c-1 6 7 8 12 4-6 10-19 4-17-5",
        "calc" => "M5 3h14v18H5ZM8 7h8M9 11h.1m3 0h.1m3 0h.1M9 14h.1m3 0h.1m3 0v3M9 17h.1m3 0h.1",
        "gem" => "M3 9l5-6h8l5 6-9 12ZM3 9h18M12 3 8 9l4 12 4-12Z",
        "music" => {
            "M9 17V6l11-3v11M9 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0ZM20 14a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z"
        }
        "note" => "M5 3h14v13l-5 5H5ZM14 21v-5h5M9 8h6M9 12h4",
        "tool" => "M8 16l-3 3M6 5a5 5 0 0 0 6 7l7 7 2-2-7-7a5 5 0 0 0-7-6l4 4-2 2-4-4",
        _ => "M4 4h16v16H4ZM4 10h16",
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg().data(data.as_bytes()).size(px(side))
}
