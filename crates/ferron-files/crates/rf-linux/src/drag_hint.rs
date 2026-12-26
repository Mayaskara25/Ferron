//! Drop feedback for Linux drags inside rustyfiles (issue 3920).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const NONE: u32 = 0;
pub const COPY: u32 = 1;
pub const MOVE: u32 = 2;
pub const LINK: u32 = 4;
pub const OWN_FOLDER: u32 = 8;
const BY_KEYS: u32 = 16;

static HINT: AtomicU32 = AtomicU32::new(NONE);
static KEYS: AtomicU32 = AtomicU32::new(0);

pub fn set(hint: u32) {
    HINT.store(hint, Relaxed);
}

pub fn set_by_keys(hint: u32) {
    HINT.store(hint | BY_KEYS, Relaxed);
}

pub fn clear() {
    HINT.store(NONE, Relaxed);
}

pub fn current() -> u32 {
    HINT.load(Relaxed)
}

pub fn set_drop_keys(ctrl: bool, shift: bool) {
    KEYS.store(ctrl as u32 | (shift as u32) << 1, Relaxed);
}

pub fn take_drop_keys() -> (bool, bool) {
    let keys = KEYS.swap(0, Relaxed);
    (keys & 1 != 0, keys & 2 != 0)
}

pub fn shown(hint: u32, ctrl: bool, shift: bool) -> u32 {
    if hint == OWN_FOLDER {
        return if ctrl && !shift { COPY } else { NONE };
    }
    match hint & (COPY | MOVE) {
        NONE => NONE,
        _ if hint & BY_KEYS != 0 && ctrl && !shift => COPY,
        _ if hint & BY_KEYS != 0 && shift && !ctrl => MOVE,
        effect => effect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(hint: u32) -> [u32; 4] {
        [(false, false), (true, false), (false, true), (true, true)]
            .map(|(ctrl, shift)| shown(hint, ctrl, shift))
    }

    #[test]
    fn modifiers_change_only_transfers_that_follow_them() {
        assert_eq!(row(MOVE | BY_KEYS), [MOVE, COPY, MOVE, MOVE]);
        assert_eq!(row(COPY | BY_KEYS), [COPY, COPY, MOVE, COPY]);
        assert_eq!(row(MOVE), [MOVE; 4]);
        assert_eq!(row(COPY), [COPY; 4]);
        assert_eq!(row(LINK), [NONE; 4]);
        assert_eq!(row(NONE), [NONE; 4]);
        assert_eq!(row(OWN_FOLDER), [NONE, COPY, NONE, NONE]);
    }

    #[test]
    fn drop_keys_are_consumed_once() {
        set_drop_keys(true, false);
        assert_eq!(take_drop_keys(), (true, false));
        assert_eq!(take_drop_keys(), (false, false));
        set_drop_keys(false, true);
        assert_eq!(take_drop_keys(), (false, true));
    }
}
