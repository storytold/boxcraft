//! Closed vocabulary shared by the CLI and MCP. No raw QMP or text input.
use std::str::FromStr;

#[derive(Clone, Copy, Debug)]
pub struct GuestKey {
    name: &'static str,
    codes: &'static [&'static str],
}

const KEYS: &[(&str, &[&str])] = &[
    ("enter", &["ret"]),
    ("esc", &["esc"]),
    ("tab", &["tab"]),
    ("backspace", &["backspace"]),
    ("space", &["spc"]),
    ("up", &["up"]),
    ("down", &["down"]),
    ("left", &["left"]),
    ("right", &["right"]),
    ("home", &["home"]),
    ("end", &["end"]),
    ("page-up", &["pgup"]),
    ("page-down", &["pgdn"]),
    ("insert", &["insert"]),
    ("delete", &["delete"]),
    ("f1", &["f1"]),
    ("f2", &["f2"]),
    ("f3", &["f3"]),
    ("f4", &["f4"]),
    ("f5", &["f5"]),
    ("f6", &["f6"]),
    ("f7", &["f7"]),
    ("f8", &["f8"]),
    ("f9", &["f9"]),
    ("f10", &["f10"]),
    ("f11", &["f11"]),
    ("f12", &["f12"]),
    ("alt-tab", &["alt", "tab"]),
    ("ctrl-esc", &["ctrl", "esc"]),
    ("ctrl-alt-del", &["ctrl", "alt", "delete"]),
];

impl FromStr for GuestKey {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        KEYS.iter()
            .find(|(label, _)| name == *label)
            .map(|&(name, codes)| Self { name, codes })
            .ok_or_else(|| format!("Choose a guest key from {}", Self::names().collect::<Vec<_>>().join(", ")))
    }
}

impl GuestKey {
    pub fn names() -> impl Iterator<Item = &'static str> {
        KEYS.iter().map(|(name, _)| *name)
    }
    pub fn name(self) -> &'static str {
        self.name
    }
    pub fn codes(self) -> &'static [&'static str] {
        self.codes
    }
    pub fn needs_confirmation(self) -> bool {
        self.name == "ctrl-alt-del"
    }
}

#[test]
fn named_guest_keys_are_unique_and_raw_input_is_unsupported() {
    let mut names = std::collections::HashSet::new();
    for name in GuestKey::names() {
        let key: GuestKey = name.parse().unwrap();
        assert!(names.insert(key.name()));
        assert!(!key.codes().is_empty());
        assert_eq!(key.needs_confirmation(), name == "ctrl-alt-del");
    }
    for invalid in ["", "a", "enter\n", "f13", "123", "up,down"] {
        assert!(invalid.parse::<GuestKey>().is_err());
    }
}

/// Most characters [`typed_keys`] turns into key presses.
pub const TYPE_LIMIT: usize = 2000;

/// Console key presses and releases that type `text` on a US keyboard, with Shift held where
/// that layout needs it. A line break presses Enter. Refuses anything a US keyboard cannot type.
pub fn typed_keys(text: &str) -> Result<Vec<(u32, bool)>, String> {
    const SHIFT: u32 = 0xffe1;
    // Each shifted character is followed by the key that carries it.
    const SHIFTED: &str = "!1@2#3$4%5^6&7*8(9)0_-+={[}]|\\:;\"'<,>.?/~`";
    let text = text.replace("\r\n", "\n");
    if text.is_empty() {
        return Err("The host clipboard has no text".into());
    }
    if text.chars().count() > TYPE_LIMIT {
        return Err(format!("The host clipboard text is longer than {TYPE_LIMIT} characters and was not typed"));
    }
    let mut keys = Vec::new();
    for c in text.chars() {
        let (sym, shift) = match c {
            '\n' => (0xff0d, false),
            '\t' => (0xff09, false),
            'A'..='Z' => (c.to_ascii_lowercase() as u32, true),
            ' ' | 'a'..='z' | '0'..='9' => (c as u32, false),
            _ if c.is_ascii_punctuation() => match SHIFTED.find(c) {
                Some(at) if at % 2 == 0 => (SHIFTED.as_bytes()[at + 1] as u32, true),
                _ => (c as u32, false),
            },
            _ => {
                return Err(format!(
                    "The host clipboard text has a character a US keyboard cannot type ({}) and was not typed",
                    c.escape_default()
                ));
            }
        };
        if shift {
            keys.push((SHIFT, true));
        }
        keys.extend([(sym, true), (sym, false)]);
        if shift {
            keys.push((SHIFT, false));
        }
    }
    Ok(keys)
}

#[test]
fn text_becomes_us_keyboard_presses_or_is_refused_whole() {
    const SHIFT: u32 = 0xffe1;
    assert_eq!(typed_keys("a1").unwrap(), [(0x61, true), (0x61, false), (0x31, true), (0x31, false)]);
    assert_eq!(
        typed_keys("A!").unwrap(),
        [
            (SHIFT, true),
            (0x61, true),
            (0x61, false),
            (SHIFT, false),
            (SHIFT, true),
            (0x31, true),
            (0x31, false),
            (SHIFT, false)
        ]
    );
    // Windows line ends press Enter once.
    assert_eq!(typed_keys("\r\n\t").unwrap(), [(0xff0d, true), (0xff0d, false), (0xff09, true), (0xff09, false)]);
    // Every printable ASCII character is typed with a key both native consoles know.
    let all: String = (' '..='~').collect();
    let keys = typed_keys(&all).unwrap();
    assert_eq!(keys.iter().filter(|key| **key == (SHIFT, true)).count(), 26 + 21);
    assert!(keys.iter().all(|(sym, _)| virtual_key(*sym).is_some() && mac_key(*sym).is_some()));
    // This line was typed into an Alpine guest on Hyper-V and read back with a matching checksum.
    let lines: Vec<_> =
        typed_keys("B|~").unwrap().iter().map(|(sym, down)| (virtual_key(*sym).unwrap(), *down)).collect();
    let (hold, free) = ((0x10, true), (0x10, false));
    let expected = [
        hold,
        (0x42, true),
        (0x42, false),
        free,
        hold,
        (0xdc, true),
        (0xdc, false),
        free,
        hold,
        (0xc0, true),
        (0xc0, false),
        free,
    ];
    assert_eq!(lines, expected);
    for refused in ["", "caf\u{e9}", "\u{1b}[A", "a\rb"] {
        assert!(typed_keys(refused).is_err(), "{refused:?}");
    }
    assert!(typed_keys(&"a".repeat(TYPE_LIMIT)).is_ok());
    assert!(typed_keys(&"a".repeat(TYPE_LIMIT + 1)).unwrap_err().contains("longer than 2000"));
}

/// The Windows virtual key for an X keysym from the console, for Hyper-V's keyboard.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn virtual_key(sym: u32) -> Option<u8> {
    Some(match sym {
        0x30..=0x39 | 0x20 => sym as u8,
        0x61..=0x7a => (sym - 0x20) as u8,
        0x41..=0x5a => sym as u8,
        0xffbe..=0xffc9 => (0x70 + sym - 0xffbe) as u8,
        0xff08 => 0x08,
        0xff09 => 0x09,
        0xff0d => 0x0d,
        0xff1b => 0x1b,
        0xff50 => 0x24,
        0xff51 => 0x25,
        0xff52 => 0x26,
        0xff53 => 0x27,
        0xff54 => 0x28,
        0xff55 => 0x21,
        0xff56 => 0x22,
        0xff57 => 0x23,
        0xff63 => 0x2d,
        0xffff => 0x2e,
        0xffe1 | 0xffe2 => 0x10,
        0xffe3 | 0xffe4 => 0x11,
        0xffe9 | 0xffea => 0x12,
        0xffeb => 0x5b,
        0x2d => 0xbd,
        0x3d => 0xbb,
        0x5b => 0xdb,
        0x5d => 0xdd,
        0x5c => 0xdc,
        0x3b => 0xba,
        0x27 => 0xde,
        0x2c => 0xbc,
        0x2e => 0xbe,
        0x2f => 0xbf,
        0x60 => 0xc0,
        _ => return None,
    })
}

/// The macOS virtual key code for an X keysym from the console, for the Apple helper's events.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn mac_key(sym: u32) -> Option<u16> {
    const LETTERS: [u16; 26] =
        [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
    const DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    const FUNCTION: [u16; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];
    Some(match sym {
        0x61..=0x7a => LETTERS[(sym - 0x61) as usize],
        0x41..=0x5a => LETTERS[(sym - 0x41) as usize],
        0x30..=0x39 => DIGITS[(sym - 0x30) as usize],
        0xffbe..=0xffc9 => FUNCTION[(sym - 0xffbe) as usize],
        0x20 => 49,
        0xff08 => 51,
        0xff09 => 48,
        0xff0d => 36,
        0xff1b => 53,
        0xff50 => 115,
        0xff51 => 123,
        0xff52 => 126,
        0xff53 => 124,
        0xff54 => 125,
        0xff55 => 116,
        0xff56 => 121,
        0xff57 => 119,
        0xff61 => 105,
        0xff63 => 114,
        0xffff => 117,
        0xffe1 => 56,
        0xffe2 => 60,
        0xffe3 => 59,
        0xffe4 => 62,
        0xffe9 => 58,
        0xffea => 61,
        0xffeb => 55,
        0x2d => 27,
        0x3d => 24,
        0x5b => 33,
        0x5d => 30,
        0x5c => 42,
        0x3b => 41,
        0x27 => 39,
        0x2c => 43,
        0x2e => 47,
        0x2f => 44,
        0x60 => 50,
        _ => return None,
    })
}

/// The macOS virtual key code for one QEMU key name of a [`GuestKey`].
#[cfg(any(target_os = "macos", test))]
pub(crate) fn mac_code(qcode: &str) -> Option<u16> {
    mac_key(match qcode {
        "ret" => 0xff0d,
        "esc" => 0xff1b,
        "tab" => 0xff09,
        "backspace" => 0xff08,
        "spc" => 0x20,
        "home" => 0xff50,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pgup" => 0xff55,
        "pgdn" => 0xff56,
        "end" => 0xff57,
        "insert" => 0xff63,
        "delete" => 0xffff,
        "ctrl" => 0xffe3,
        "alt" => 0xffe9,
        _ => 0xffbd + qcode.strip_prefix('f')?.parse::<u32>().ok().filter(|n| (1..=12).contains(n))?,
    })
}

#[test]
fn every_named_guest_key_has_mac_key_codes() {
    for (name, codes) in KEYS {
        assert!(codes.iter().all(|code| mac_code(code).is_some()), "{name}");
    }
    assert_eq!(mac_code("f12"), Some(111));
    assert_eq!(mac_code("f13"), None);
}

#[test]
fn console_keysyms_map_to_mac_key_codes() {
    assert_eq!(mac_key(0x61), Some(0));
    assert_eq!(mac_key(0x5a), Some(6));
    assert_eq!(mac_key(0x30), Some(29));
    assert_eq!(mac_key(0xff0d), Some(36));
    assert_eq!(mac_key(0xffc9), Some(111));
    assert_eq!(mac_key(0xffe1), Some(56));
    assert_eq!(mac_key(0x1f600), None);
}

#[test]
fn console_keysyms_map_to_windows_virtual_keys() {
    assert_eq!(virtual_key(0x61), Some(0x41));
    assert_eq!(virtual_key(0xff0d), Some(0x0d));
    assert_eq!(virtual_key(0xffc9), Some(0x7b));
    assert_eq!(virtual_key(0xffe1), Some(0x10));
    assert_eq!(virtual_key(0x1f600), None);
}

/// Each character of `text` as the QEMU key that types it on a US keyboard, and whether Shift is held.
/// A line break is Enter. Refuses text that is empty, longer than [`TYPE_LIMIT`] or holds anything
/// a US keyboard cannot type, before any key goes out.
pub fn typed_qcodes(text: &str) -> Result<Vec<(&'static str, bool)>, String> {
    const LETTERS: [&str; 26] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v",
        "w", "x", "y", "z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    // The shifted character, then the character of the key that carries it.
    const SHIFTED: &str = "!1@2#3$4%5^6&7*8(9)0_-+={[}]|\\:;\"'<,>.?/~`";
    let plain = |c: char| {
        Some(match c {
            'a'..='z' => LETTERS[c as usize - 'a' as usize],
            '0'..='9' => DIGITS[c as usize - '0' as usize],
            ' ' => "spc",
            '\n' => "ret",
            '\t' => "tab",
            '-' => "minus",
            '=' => "equal",
            '[' => "bracket_left",
            ']' => "bracket_right",
            '\\' => "backslash",
            ';' => "semicolon",
            '\'' => "apostrophe",
            ',' => "comma",
            '.' => "dot",
            '/' => "slash",
            '`' => "grave_accent",
            _ => return None,
        })
    };
    let text = text.replace("\r\n", "\n");
    if text.is_empty() {
        return Err("There is no text to type".into());
    }
    if text.chars().count() > TYPE_LIMIT {
        return Err(format!("The text is longer than {TYPE_LIMIT} characters and was not typed"));
    }
    let shifted: Vec<char> = SHIFTED.chars().collect();
    text.chars()
        .map(|c| {
            let upper = c.is_ascii_uppercase().then(|| c.to_ascii_lowercase());
            let symbol = shifted.chunks(2).find(|pair| pair[0] == c).map(|pair| pair[1]);
            let (key, shift) = match upper.or(symbol) {
                Some(base) => (plain(base), true),
                None => (plain(c), false),
            };
            key.map(|key| (key, shift)).ok_or_else(|| {
                format!("The text has a character a US keyboard cannot type ({}) and was not typed", c.escape_default())
            })
        })
        .collect()
}

#[test]
fn text_becomes_us_keyboard_keys_or_is_refused_whole() {
    assert_eq!(
        typed_qcodes("aZ 9!\n").unwrap(),
        [("a", false), ("z", true), ("spc", false), ("9", false), ("1", true), ("ret", false)]
    );
    assert_eq!(
        typed_qcodes("\\|~`\"").unwrap(),
        [
            ("backslash", false),
            ("backslash", true),
            ("grave_accent", true),
            ("grave_accent", false),
            ("apostrophe", true)
        ]
    );
    assert!(typed_qcodes("").is_err());
    assert!(typed_qcodes("caf\u{e9}").unwrap_err().contains("cannot type"));
    assert!(typed_qcodes(&"a".repeat(TYPE_LIMIT + 1)).unwrap_err().contains("longer"));
    // Everything this accepts, the console's own typing accepts too, so the two paths agree.
    let printable: String = (' '..='~').collect();
    assert_eq!(typed_qcodes(&printable).unwrap().len(), printable.len());
    assert!(typed_keys(&printable).is_ok());
}
