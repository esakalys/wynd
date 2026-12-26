use crate::{keys::Action, *};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::ffi::c_void;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Frame {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    fn overlap(self, b: Self) -> f64 {
        ((self.x + self.w).min(b.x + b.w) - self.x.max(b.x)).max(0.)
            * ((self.y + self.h).min(b.y + b.h) - self.y.max(b.y)).max(0.)
    }
    fn same(self, b: Self) -> bool {
        [
            (self.x - b.x),
            (self.y - b.y),
            (self.w - b.w),
            (self.h - b.h),
        ]
        .iter()
        .all(|n| n.abs() < 2.)
    }
    fn half(self, right: bool) -> Self {
        let mid = (self.w / 2.).floor();
        if right {
            Self::new(self.x + mid, self.y, self.w - mid, self.h)
        } else {
            Self { w: mid, ..self }
        }
    }
    fn transfer(self, from: Self, to: Self) -> Self {
        let scale = |v: f64, old: f64, new: f64| (v * new / old).round();
        let w = scale(self.w, from.w, to.w).clamp(1., to.w);
        let h = scale(self.h, from.h, to.h).clamp(1., to.h);
        Self::new(
            to.x + scale(self.x - from.x, from.w, to.w).clamp(0., to.w - w),
            to.y + scale(self.y - from.y, from.h, to.h).clamp(0., to.h - h),
            w,
            h,
        )
    }
}
fn target(window: Frame, screens: &[Frame], action: Action) -> Option<Frame> {
    use Action::*;
    let i = screens
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.overlap(window).total_cmp(&b.overlap(window)))?
        .0;
    let current = screens[i];
    let adjacent =
        |forward: bool| screens[(i + if forward { 1 } else { screens.len() - 1 }) % screens.len()];
    let goal = match action {
        Left | Right => {
            let right = action == Right;
            let half = current.half(right);
            if window.same(half) && screens.len() > 1 {
                adjacent(right).half(!right)
            } else {
                half
            }
        }
        Previous | Next => {
            if screens.len() < 2 {
                return None;
            }
            window.transfer(current, adjacent(action == Next))
        }
        Max => current,
        Almost => {
            let w = (current.w * 0.9).round();
            let h = (current.h * 0.9).round();
            Frame::new(
                current.x + ((current.w - w) / 2.).round(),
                current.y + ((current.h - h) / 2.).round(),
                w,
                h,
            )
        }
    };
    (!goal.same(window)).then_some(goal)
}

pub fn screens() -> Vec<Frame> {
    unsafe {
        let screens = obj![class!(NSScreen), screens];
        let n: usize = msg_send![screens, count];
        let mut frames = vec![];
        let mut top = 0.;
        for i in 0..n {
            let screen = obj![screens,objectAtIndex:i];
            if i == 0 {
                let f: NSRect = msg_send![screen, frame];
                top = f.size.height;
            }
            let f: NSRect = msg_send![screen, visibleFrame];
            // AppKit measures up from the primary display's bottom, AX down from its top.
            if f.size.width < 1. || f.size.height < 1. {
                continue;
            }
            frames.push(Frame::new(
                f.origin.x,
                top - f.origin.y - f.size.height,
                f.size.width,
                f.size.height,
            ));
        }
        frames.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        frames
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateSystemWide() -> Id;
    fn AXUIElementCreateApplication(pid: libc::pid_t) -> Id;
    fn AXUIElementCopyAttributeValue(element: Id, name: Id, value: *mut Id) -> i32;
    fn AXUIElementSetAttributeValue(element: Id, name: Id, value: Id) -> i32;
    fn AXUIElementSetMessagingTimeout(element: Id, seconds: f32) -> i32;
    fn AXValueGetValue(value: Id, kind: u32, data: *mut c_void) -> bool;
    fn AXValueCreate(kind: u32, data: *const c_void) -> Id;
    fn CFBooleanGetValue(value: Id) -> bool;
}
impl Owned {
    fn attr(&self, name: &str) -> Option<Owned> {
        let mut out = nil();
        let status = unsafe { AXUIElementCopyAttributeValue(self.0, ns(name), &mut out) };
        // Even an error can return a retained value. Release it on failure.
        (status == 0 && !out.is_null()).then_some(Owned(out))
    }
    fn read<T: Default>(&self, name: &str, kind: u32) -> Option<T> {
        let value = self.attr(name)?;
        let mut out = T::default();
        unsafe { AXValueGetValue(value.0, kind, (&raw mut out).cast()).then_some(out) }
    }
    fn write<T>(&self, name: &str, kind: u32, data: T) -> bool {
        unsafe {
            let value = Owned(AXValueCreate(kind, (&raw const data).cast()));
            !value.0.is_null() && AXUIElementSetAttributeValue(self.0, ns(name), value.0) == 0
        }
    }
}
fn frontmost_application() -> Option<Owned> {
    unsafe {
        let workspace = obj![class!(NSWorkspace), sharedWorkspace];
        let app = obj![workspace, frontmostApplication];
        if app.is_null() {
            return None;
        }
        let pid: libc::pid_t = msg_send![app, processIdentifier];
        if pid <= 0 {
            return None;
        }
        let element = AXUIElementCreateApplication(pid);
        (!element.is_null()).then_some(Owned(element))
    }
}
pub fn focused(action: Option<Action>, screens: &[Frame]) -> Option<()> {
    let system = Owned(unsafe { AXUIElementCreateSystemWide() });
    unsafe {
        AXUIElementSetMessagingTimeout(system.0, 0.35);
    }
    // Electron can report no focused UI element while its window is focused.
    let app = system
        .attr("AXFocusedApplication")
        .or_else(frontmost_application)?;
    let win = app.attr("AXFocusedWindow")?;
    if win
        .attr("AXFullScreen")
        .is_some_and(|v| unsafe { CFBooleanGetValue(v.0) })
    {
        return None;
    }
    let origin: NSPoint = win.read("AXPosition", 1)?;
    let size: NSSize = win.read("AXSize", 2)?;
    let frame = Frame::new(origin.x, origin.y, size.width, size.height);
    let Some(action) = action else {
        return Some(());
    };
    let Some(goal) = target(frame, screens, action) else {
        return Some(());
    };
    let size = NSSize::new(goal.w, goal.h);
    // Shrink before crossing displays, then retry size on the destination.
    win.write("AXSize", 2, size);
    let moved = win.write("AXPosition", 1, NSPoint::new(goal.x, goal.y));
    let resized = win.write("AXSize", 2, size);
    (moved || resized).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    #[test]
    fn geometry() {
        let s = Frame::new(0., 30., 1500., 900.);
        let win = Frame::new(100., 50., 500., 500.);
        for (a, goal) in [
            (Left, Frame::new(0., 30., 750., 900.)),
            (Right, Frame::new(750., 30., 750., 900.)),
            (Max, s),
            (Almost, Frame::new(75., 75., 1350., 810.)),
        ] {
            assert_eq!(target(win, &[s], a), Some(goal));
            assert_eq!(target(goal, &[s], a), None);
        }
        assert_eq!(target(win, &[s], Next), None);
        assert_eq!(target(win, &[], Left), None);
    }
    #[test]
    fn displays() {
        let a = Frame::new(-2000., -50., 2000., 1200.);
        let b = Frame::new(0., 25., 1000., 800.);
        let screens = [a, b];
        assert_eq!(target(a.half(true), &screens, Next), Some(b.half(true)));
        assert_eq!(target(b, &screens, Previous), Some(a));
        assert_eq!(target(b.half(false), &screens, Left), Some(a.half(true)));
        assert_eq!(target(a.half(true), &screens, Right), Some(b.half(false)));
    }
}
