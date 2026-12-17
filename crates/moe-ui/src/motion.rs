//! 窗口动画统一使用单调时钟。输入和命中区域立即更新，动画只负责呈现。
use std::time::{Duration, Instant};

/// 可被下一次按键中断的缓出动画。
pub(super) struct Tween {
    /// 动画开始时的实际位置
    from: f32,
    /// 最新目标
    to: f32,
    /// 最近一次切换目标的时间
    start: Instant,
    /// 完成这一段位移所需的时间
    duration: Duration,
}
impl Tween {
    pub fn new(value: f32, ms: u64) -> Self {
        Self {
            from: value,
            to: value,
            start: Instant::now(),
            duration: Duration::from_millis(ms),
        }
    }
    pub fn settle(&mut self, value: f32) {
        self.from = value;
        self.to = value;
    }
    /// 让新动画从上一帧的插值继续，避免快速输入时跳回起点。
    pub fn target(&mut self, value: f32, now: Instant) {
        if self.to != value {
            self.from = self.sample(now);
            self.to = value;
            self.start = now;
        }
    }
    fn sample(&self, now: Instant) -> f32 {
        let t = (now.saturating_duration_since(self.start).as_secs_f32()
            / self.duration.as_secs_f32())
        .min(1.);
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
    /// 动画停止后不再请求帧。系统要求减少动态效果时直接就位。
    pub fn frame(&mut self, now: Instant, reduce: bool, active: &mut bool) -> f32 {
        if reduce || now.saturating_duration_since(self.start) >= self.duration {
            self.settle(self.to);
        }
        *active |= self.from != self.to;
        self.sample(now)
    }
}

/// 分页与操作面板切换时重置高亮位置，避免跨列表滑动。
pub(super) struct Motion {
    /// 窗口高度
    pub height: Tween,
    /// 高亮背景距列表起点的距离
    pub cursor: Tween,
    /// 内容入场进度
    pub reveal: Tween,
    /// 搜索栏唤出进度
    pub intro: Tween,
    /// 上一次展示的页，依次为是否展开、是否处于操作面板、页首索引
    pub page: (bool, bool, usize),
    /// 上次请求的原生高度，避免重复发送异步 resize
    pub requested: f32,
}
impl Motion {
    pub fn new(height: f32) -> Self {
        let mut intro = Tween::new(0., 145);
        intro.target(1., Instant::now());
        Self {
            height: Tween::new(height, 135),
            cursor: Tween::new(0., 95),
            reveal: Tween::new(1., 135),
            intro,
            page: (false, false, 0),
            requested: height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interruption_is_continuous_and_finishes() {
        let mut x = Tween::new(0., 100);
        let now = Instant::now();
        x.target(80., now);
        let mid = now + Duration::from_millis(50);
        assert_eq!(x.sample(mid), 70.);
        x.target(10., mid);
        assert_eq!(x.sample(mid), 70.);
        let mut active = false;
        assert_eq!(
            x.frame(mid + Duration::from_millis(100), false, &mut active),
            10.
        );
        assert!(!active);
    }
    #[test]
    fn reduced_motion_skips_interpolation() {
        let mut x = Tween::new(0., 100);
        let now = Instant::now();
        x.target(90., now);
        let mut active = false;
        assert_eq!(x.frame(now, true, &mut active), 90.);
        assert!(!active);
    }
}
