//! 时间取自系统。天气仅演示晴天和晴夜的视觉状态，不读取位置。
use super::*;
use jiff::ZonedDateTime;

/// 对齐下一分钟，每次按墙上时间重新计算，避免计时误差累积。
fn next_minute(now: &ZonedDateTime) -> Duration {
    Duration::from_secs(60 - now.second() as u64)
        - Duration::from_nanos(now.subsec_nanosecond() as u64)
}

/// 不保留窗口的强引用。唤醒和重新显示时渲染函数也会直接读取本地时间。
pub(super) fn start(window: &Window, cx: &mut Context<Launcher>) {
    let executor = cx.background_executor().clone();
    cx.spawn_in(window, async move |weak, cx| {
        loop {
            executor.timer(next_minute(&ZonedDateTime::now())).await;
            let alive = cx.update(|window, cx| {
                weak.update(cx, |_, cx| {
                    if window.is_visible() {
                        cx.notify();
                    }
                })
            });
            if !matches!(alive, Ok(Ok(()))) {
                break;
            }
        }
    })
    .detach();
}

/// 用固定的日夜分界演示图标切换，不推算当地日出日落。
fn display(hour: i8, minute: i8) -> (&'static str, String) {
    let icon = if (6..18).contains(&hour) {
        "sun"
    } else {
        "moon"
    };
    (icon, format!("{hour:02}:{minute:02}"))
}

/// 动效复用搜索栏的入场进度，静止时无需连续绘制。
pub(super) fn status(dark: bool, intro: f32) -> impl IntoElement {
    let now = ZonedDateTime::now();
    let (name, time) = display(now.hour(), now.minute());
    let accent = match (name, dark) {
        ("sun", true) => 0xffce74,
        ("sun", false) => 0xd98718,
        (_, true) => 0xbacaff,
        (_, false) => 0x6277af,
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            icon::symbol(name, 17.)
                .text_color(rgb(accent))
                .with_transformation(Transformation::rotate(radians((intro - 1.) * 0.38))),
        )
        .child("23°")
        .child(div().mx(px(5.)).w(px(1.)).h(px(12.)).bg(if dark {
            rgba(0xffffff32)
        } else {
            rgba(0x25293826)
        }))
        .child(
            div()
                .text_color(rgb(if dark { 0xe3e5ec } else { 0x454954 }))
                .child(time),
        )
}

#[cfg(test)]
mod tests {
    use super::{Duration, ZonedDateTime, display, next_minute};
    #[test]
    fn clock_uses_local_hour_and_leading_zeros() {
        assert_eq!(display(0, 5), ("moon", "00:05".into()));
        assert_eq!(display(6, 0).0, "sun");
        assert_eq!(display(17, 59).0, "sun");
        assert_eq!(display(18, 0).0, "moon");
    }
    #[test]
    fn tick_aligns_with_minute_boundary() {
        let now: ZonedDateTime = "2026-12-17T23:59:59.750Z[UTC]".parse().unwrap();
        assert_eq!(next_minute(&now), Duration::from_millis(250));
    }
}
