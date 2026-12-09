//! US QWERTY layout with the standard touch-typing finger assignment.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Finger {
    LeftPinky,
    LeftRing,
    LeftMiddle,
    LeftIndex,
    RightIndex,
    RightMiddle,
    RightRing,
    RightPinky,
    Thumb,
}

impl Finger {
    pub const ALL: [Finger; 9] = [
        Finger::LeftPinky,
        Finger::LeftRing,
        Finger::LeftMiddle,
        Finger::LeftIndex,
        Finger::RightIndex,
        Finger::RightMiddle,
        Finger::RightRing,
        Finger::RightPinky,
        Finger::Thumb,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Finger::LeftPinky => "Left pinky",
            Finger::LeftRing => "Left ring",
            Finger::LeftMiddle => "Left middle",
            Finger::LeftIndex => "Left index",
            Finger::RightIndex => "Right index",
            Finger::RightMiddle => "Right middle",
            Finger::RightRing => "Right ring",
            Finger::RightPinky => "Right pinky",
            Finger::Thumb => "Thumbs",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyDef {
    pub base: char,
    pub shifted: char,
    pub finger: Finger,
}

const fn k(base: char, shifted: char, finger: Finger) -> KeyDef {
    KeyDef {
        base,
        shifted,
        finger,
    }
}

use Finger::*;

pub static ROW_NUMBERS: [KeyDef; 13] = [
    k('`', '~', LeftPinky),
    k('1', '!', LeftPinky),
    k('2', '@', LeftRing),
    k('3', '#', LeftMiddle),
    k('4', '$', LeftIndex),
    k('5', '%', LeftIndex),
    k('6', '^', RightIndex),
    k('7', '&', RightIndex),
    k('8', '*', RightMiddle),
    k('9', '(', RightRing),
    k('0', ')', RightPinky),
    k('-', '_', RightPinky),
    k('=', '+', RightPinky),
];
pub static ROW_TOP: [KeyDef; 13] = [
    k('q', 'Q', LeftPinky),
    k('w', 'W', LeftRing),
    k('e', 'E', LeftMiddle),
    k('r', 'R', LeftIndex),
    k('t', 'T', LeftIndex),
    k('y', 'Y', RightIndex),
    k('u', 'U', RightIndex),
    k('i', 'I', RightMiddle),
    k('o', 'O', RightRing),
    k('p', 'P', RightPinky),
    k('[', '{', RightPinky),
    k(']', '}', RightPinky),
    k('\\', '|', RightPinky),
];
pub static ROW_HOME: [KeyDef; 11] = [
    k('a', 'A', LeftPinky),
    k('s', 'S', LeftRing),
    k('d', 'D', LeftMiddle),
    k('f', 'F', LeftIndex),
    k('g', 'G', LeftIndex),
    k('h', 'H', RightIndex),
    k('j', 'J', RightIndex),
    k('k', 'K', RightMiddle),
    k('l', 'L', RightRing),
    k(';', ':', RightPinky),
    k('\'', '"', RightPinky),
];
pub static ROW_BOTTOM: [KeyDef; 10] = [
    k('z', 'Z', LeftPinky),
    k('x', 'X', LeftRing),
    k('c', 'C', LeftMiddle),
    k('v', 'V', LeftIndex),
    k('b', 'B', LeftIndex),
    k('n', 'N', RightIndex),
    k('m', 'M', RightIndex),
    k(',', '<', RightMiddle),
    k('.', '>', RightRing),
    k('/', '?', RightPinky),
];
pub static SPACE: KeyDef = k(' ', ' ', Thumb);
/// Enter, typed as `'\n'` in texts with line breaks.
pub static ENTER: KeyDef = k('\n', '\n', RightPinky);

/// The four character rows, top to bottom (space bar is [`SPACE`]).
pub static ROWS: [&[KeyDef]; 4] = [&ROW_NUMBERS, &ROW_TOP, &ROW_HOME, &ROW_BOTTOM];

/// Find the physical key for a character and whether Shift is needed.
pub fn lookup(c: char) -> Option<(&'static KeyDef, bool)> {
    match c {
        ' ' => return Some((&SPACE, false)),
        '\n' => return Some((&ENTER, false)),
        _ => {}
    }
    for row in ROWS.iter() {
        for kd in row.iter() {
            if kd.base == c {
                return Some((kd, false));
            }
            if kd.shifted == c {
                return Some((kd, true));
            }
        }
    }
    None
}

/// The unshifted character of the physical key, e.g. `'A' -> 'a'`, `'!' -> '1'`.
pub fn base_key(c: char) -> Option<char> {
    lookup(c).map(|(kd, _)| kd.base)
}

pub fn needs_shift(c: char) -> bool {
    lookup(c).is_some_and(|(_, shifted)| shifted)
}

pub fn finger(c: char) -> Option<Finger> {
    lookup(c).map(|(kd, _)| kd.finger)
}

/// Human label for a key: `' ' -> "space"`, `'\n' -> "Enter"`.
pub fn key_label(c: char) -> String {
    match c {
        ' ' => "space".to_string(),
        '\n' => "Enter".to_string(),
        '\t' => "Tab".to_string(),
        c => c.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_shifted_characters_to_base_keys() {
        assert_eq!(base_key('A'), Some('a'));
        assert_eq!(base_key('?'), Some('/'));
        assert_eq!(base_key('"'), Some('\''));
        assert!(needs_shift('Q'));
        assert!(!needs_shift('q'));
        assert_eq!(finger('t'), Some(Finger::LeftIndex));
        assert_eq!(finger(' '), Some(Finger::Thumb));
        assert_eq!(base_key('\u{e9}'), None);
    }

    #[test]
    fn enter_is_a_key_of_its_own() {
        assert_eq!(base_key('\n'), Some('\n'));
        assert_eq!(finger('\n'), Some(Finger::RightPinky));
        assert!(!needs_shift('\n'));
        assert_eq!(key_label('\n'), "Enter");
    }
}
