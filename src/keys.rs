#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    Previous,
    Next,
    Max,
    Almost,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Pass,
    Modified,
    HyperDown,
    HyperUp,
    Escape,
    Block,
    Window(Action),
    ToggleLock,
}
pub const HYPER: u64 = 15 << 17;
pub const F18: u16 = 79;
pub const DOWN: u32 = 10;
pub const UP: u32 = 11;
pub const FLAGS: u32 = 12;
#[derive(Default)]
pub struct Keys {
    pressed: Option<u64>,
    used: bool,
    both: bool,
    swallowed: u128,
}
impl Keys {
    pub fn handle(&mut self, kind: u32, key: u16, flags: u64, time: u64, repeat: bool) -> Effect {
        use Effect::*;
        if kind == DOWN && key == F18 {
            if repeat || self.pressed.is_some() {
                return Block;
            }
            self.pressed = Some(time);
            self.used = false;
            return HyperDown;
        }
        if kind == UP && key == F18 {
            return match self.pressed.take() {
                Some(start) if !self.used && time.saturating_sub(start) <= 1_000_000_000 => Escape,
                _ => HyperUp,
            };
        }
        if kind == DOWN || kind == FLAGS || matches!(kind, 1 | 3 | 25 | 22) {
            self.used = true;
        }
        if kind == FLAGS && matches!(key, 56 | 60) {
            let both = flags & 6 == 6;
            let toggle =
                both && !self.both && flags & (HYPER & !(1 << 17)) == 0 && self.pressed.is_none();
            self.both = both;
            if toggle {
                return ToggleLock;
            }
        }
        // Consume releases even if Caps was released before the letter.
        let bit = 1u128.checked_shl(key.into()).unwrap_or(0);
        if matches!(kind, DOWN | UP) && self.swallowed & bit != 0 {
            if kind == UP {
                self.swallowed &= !bit
            }
            if kind == UP || repeat {
                return Block;
            }
        }
        if kind == DOWN && (self.pressed.is_some() || flags & HYPER == HYPER) {
            let action = match key {
                38 => Window(Action::Left),
                40 => Window(Action::Right),
                4 => Window(Action::Previous),
                37 => Window(Action::Next),
                34 => Window(Action::Max),
                32 => Window(Action::Almost),
                43 | 47 | 44 => Block,
                _ => {
                    return if self.pressed.is_some() {
                        Modified
                    } else {
                        Pass
                    };
                }
            };
            self.swallowed |= bit;
            return if repeat { Block } else { action };
        }
        if self.pressed.is_some() {
            Modified
        } else {
            Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Effect::*;
    #[test]
    fn tap_hold_and_typing() {
        let mut k = Keys::default();
        let mut event = |t, key, time| k.handle(t, key, 0, time, false);
        assert_eq!(event(DOWN, F18, 0), HyperDown);
        assert_eq!(event(UP, F18, 500_000_000), Escape);
        event(DOWN, F18, 0);
        assert_eq!(event(UP, F18, 1_100_000_000), HyperUp);
        event(DOWN, F18, 0);
        assert_eq!(event(DOWN, 0, 1), Modified);
        assert_eq!(event(UP, F18, 2), HyperUp);
        assert_eq!(event(DOWN, 0, 3), Pass);
        event(DOWN, F18, 0);
        event(1, 0, 1);
        assert_eq!(event(UP, F18, 2), HyperUp);
    }
    #[test]
    fn chords_and_release_order() {
        for (key, want) in [
            (38, Window(Action::Left)),
            (40, Window(Action::Right)),
            (4, Window(Action::Previous)),
            (37, Window(Action::Next)),
            (34, Window(Action::Max)),
            (32, Window(Action::Almost)),
            (43, Block),
            (44, Block),
            (47, Block),
        ] {
            let mut k = Keys::default();
            k.handle(DOWN, F18, 0, 0, false);
            assert_eq!(k.handle(DOWN, key, 0, 1, false), want);
            assert_eq!(k.handle(DOWN, key, 0, 2, true), Block);
            assert_eq!(k.handle(UP, F18, 0, 3, false), HyperUp);
            assert_eq!(k.handle(UP, key, 0, 4, false), Block);
            assert_eq!(k.handle(DOWN, key, 0, 5, false), Pass);
            assert_eq!(k.handle(DOWN, key, HYPER, 6, false), want);
        }
    }
    #[test]
    fn shifts_toggle_once() {
        let mut k = Keys::default();
        for (key, mask, e) in [
            (56, 2, Pass),
            (60, 6, ToggleLock),
            (60, 6, Pass),
            (56, 4, Pass),
            (56, 6, ToggleLock),
            (60, 2, Pass),
            (56, 0, Pass),
        ] {
            assert_eq!(k.handle(FLAGS, key, mask, 0, false), e);
        }
    }
}
