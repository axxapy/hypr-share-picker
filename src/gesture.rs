use crate::model::{Choice, Rect};

pub type Point = (i32, i32);

pub fn display_button(screen: Rect) -> Rect {
    let w = 212.min(screen.w);
    Rect {
        x: (screen.w - w) / 2,
        y: 24,
        w,
        h: 44,
    }
}

#[derive(Clone, Copy)]
pub struct Press {
    pub output: usize,
    start: Point,
    target: Option<Choice>,
    threshold: i32,
    pub dragging: bool,
}
impl Press {
    pub fn new(output: usize, start: Point, target: Option<Choice>, threshold: i32) -> Self {
        Self {
            threshold,
            output,
            start,
            target,
            dragging: false,
        }
    }

    pub fn update(&mut self, (x, y): Point) {
        let dx = x - self.start.0;
        let dy = y - self.start.1;
        // Latch the gesture: dragging back to the origin must not share a window.
        self.dragging |= dx * dx + dy * dy >= self.threshold * self.threshold;
    }

    pub fn region(self, screen: Rect, end: Point) -> Rect {
        screen.drag(self.start, end)
    }

    pub fn release(mut self, screen: Rect, end: Point, current: Option<Choice>) -> Option<Choice> {
        self.update(end);
        if self.dragging {
            let r = self.region(screen, end);
            return (r.w > 0 && r.h > 0).then_some(Choice::Region(self.output, r));
        }
        self.target.filter(|t| Some(*t) == current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Rect = Rect {
        x: -1440,
        y: 0,
        w: 1440,
        h: 2560,
    };
    const WIN: Option<Choice> = Some(Choice::Window(42));
    #[test]
    fn click_requires_same_target() {
        let press = Press::new(0, (20, 20), WIN, 6);
        assert_eq!(press.release(SCREEN, (23, 24), WIN), WIN);
        assert_eq!(
            press.release(SCREEN, (20, 20), Some(Choice::Window(9))),
            None
        );
        assert_eq!(press.release(SCREEN, (20, 20), None), None);
    }
    #[test]
    fn drag_latches_and_clips() {
        let mut press = Press::new(0, (20, 20), WIN, 6);
        press.update((26, 20));
        assert!(press.dragging);
        assert_eq!(press.release(SCREEN, (20, 20), WIN), None);
        assert_eq!(
            press.release(SCREEN, (-30, 40), WIN),
            Some(Choice::Region(
                0,
                Rect {
                    x: 0,
                    y: 20,
                    w: 20,
                    h: 20
                }
            ))
        );
    }
    #[test]
    fn display_click_or_background_drag() {
        let b = display_button(SCREEN);
        let point = (b.x + 10, b.y + 10);
        assert!(b.contains(point.0, point.1));
        let target = Some(Choice::Output(1));
        assert_eq!(
            Press::new(1, point, target, 6).release(SCREEN, point, target),
            target
        );
        assert!(matches!(
            Press::new(0, (10, 10), None, 6).release(SCREEN, (50, 50), WIN),
            Some(Choice::Region(0, _))
        ));
    }
}
