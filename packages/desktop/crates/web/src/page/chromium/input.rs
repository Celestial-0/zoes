//! How GPUI's input reads to Chromium, and how a `<select>`'s popup goes over the page's picture.

use crate::{Button, Mods};

/// Chromium's virtual key code for a GPUI key name: letters and digits are their uppercase ASCII, as on Windows.
pub(super) fn vkey(key: &str) -> i32 {
    match unshifted(key) {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "shift" => 0x10,
        "control" => 0x11,
        "alt" => 0x12,
        "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        ";" => 0xBA,
        "=" => 0xBB,
        "," => 0xBC,
        "-" => 0xBD,
        "." => 0xBE,
        "/" => 0xBF,
        "`" => 0xC0,
        "[" => 0xDB,
        "\\" => 0xDC,
        "]" => 0xDD,
        "'" => 0xDE,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => k.as_bytes()[0].to_ascii_uppercase() as i32,
        k => match k.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()) {
            Some(n @ 1..=24) => 0x6F + n,
            _ => 0,
        },
    }
}

/// The key a US layout types a shifted symbol on, since GPUI on macOS names the key by the symbol (`"!"` for Shift+1).
fn unshifted(key: &str) -> &str {
    const PAIRS: [(&str, &str); 21] = [
        ("!", "1"),
        ("@", "2"),
        ("#", "3"),
        ("$", "4"),
        ("%", "5"),
        ("^", "6"),
        ("&", "7"),
        ("*", "8"),
        ("(", "9"),
        (")", "0"),
        ("_", "-"),
        ("+", "="),
        ("{", "["),
        ("}", "]"),
        ("|", "\\"),
        (":", ";"),
        ("\"", "'"),
        ("<", ","),
        (">", "."),
        ("?", "/"),
        ("~", "`"),
    ];
    PAIRS.iter().find(|(s, _)| *s == key).map_or(key, |(_, k)| k)
}

/// The modifiers a key was typed with: GPUI drops Shift from a shifted symbol, which the page still needs to see.
pub(super) fn held(key: &str, mods: Mods) -> Mods {
    Mods { shift: mods.shift || unshifted(key) != key, ..mods }
}

/// The OS's own code (`kVK_*`) and character for a GPUI key name, which Chromium on macOS builds its key events from: a
/// key with no character reads as a modifier change there. Elsewhere it reads the virtual key code alone.
pub(super) fn native(key: &str, shift: bool) -> (i32, u16) {
    if cfg!(target_os = "macos") { (mac_key(key).unwrap_or_default(), mac_char(key, shift).unwrap_or_default()) } else { (0, 0) }
}

/// The character AppKit gives a key, Shift applied, with function keys in its private-use range (`NSUpArrowFunctionKey`, …).
fn mac_char(key: &str, shift: bool) -> Option<u16> {
    if let [c] = key.as_bytes()
        && c.is_ascii_graphic()
    {
        return Some(if shift { c.to_ascii_uppercase() } else { *c }.into());
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=20).contains(n)) {
        return Some(0xF703 + n);
    }
    Some(match key {
        "backspace" => 0x7F,
        "enter" => 0x0D,
        "tab" => 0x09,
        "escape" => 0x1B,
        "space" => 0x20,
        "up" => 0xF700,
        "down" => 0xF701,
        "left" => 0xF702,
        "right" => 0xF703,
        "insert" => 0xF727,
        "delete" => 0xF728,
        "home" => 0xF729,
        "end" => 0xF72B,
        "pageup" => 0xF72C,
        "pagedown" => 0xF72D,
        _ => return None,
    })
}

fn mac_key(key: &str) -> Option<i32> {
    let key = unshifted(key);
    const LETTERS: [i32; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F, 0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10,
        0x06,
    ];
    const DIGITS: [i32; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const F: [i32; 20] = [0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F, 0x50, 0x5A];
    Some(match key {
        "backspace" => 0x33,
        "tab" => 0x30,
        "enter" => 0x24,
        "shift" => 0x38,
        "control" => 0x3B,
        "alt" => 0x3A,
        "escape" => 0x35,
        "space" => 0x31,
        "pageup" => 0x74,
        "pagedown" => 0x79,
        "end" => 0x77,
        "home" => 0x73,
        "left" => 0x7B,
        "up" => 0x7E,
        "right" => 0x7C,
        "down" => 0x7D,
        "insert" => 0x72,
        "delete" => 0x75,
        ";" => 0x29,
        "=" => 0x18,
        "," => 0x2B,
        "-" => 0x1B,
        "." => 0x2F,
        "/" => 0x2C,
        "`" => 0x32,
        "[" => 0x21,
        "\\" => 0x2A,
        "]" => 0x1E,
        "'" => 0x27,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic() => LETTERS[(k.as_bytes()[0].to_ascii_lowercase() - b'a') as usize],
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => DIGITS[(k.as_bytes()[0] - b'0') as usize],
        k => *F.get(k.strip_prefix('f')?.parse::<usize>().ok()?.checked_sub(1)?)?,
    })
}

/// The character a key types on its own, which Chromium wants as a char event besides the key: GPUI hands these to no
/// input handler.
pub(super) fn char_of(key: &str) -> Option<u16> {
    match key {
        "enter" => Some(0x0D),
        "tab" => Some(0x09),
        _ => None,
    }
}

/// CEF's event flags (`cef_event_flags_t`) for the modifiers and the mouse button held.
pub(super) fn flags(mods: Mods, held: Option<Button>) -> u32 {
    let mut f = 0;
    for (on, bit) in [(mods.shift, 1), (mods.control, 2), (mods.alt, 3), (mods.platform, 7)] {
        if on {
            f |= 1 << bit;
        }
    }
    f | match held {
        Some(Button::Left) => 1 << 4,
        Some(Button::Middle) => 1 << 5,
        Some(Button::Right) => 1 << 6,
        None => 0,
    }
}

/// Copies `popup`, `pw` pixels wide, onto `view` with its top left at device pixel (`x`, `y`), clipped to the view.
pub(super) fn composite(view: &mut [u8], vw: usize, popup: &[u8], pw: usize, x: i64, y: i64) {
    if vw == 0 || pw == 0 {
        return;
    }
    let (vh, ph) = (view.len() / 4 / vw, popup.len() / 4 / pw);
    let left = x.max(0);
    let skip = (left - x) as usize;
    let right = (x + pw as i64).min(vw as i64);
    if right <= left {
        return;
    }
    let n = (right - left) as usize;
    for row in 0..ph {
        let vy = y + row as i64;
        if vy < 0 || vy >= vh as i64 {
            continue;
        }
        let src = (row * pw + skip) * 4;
        let dst = (vy as usize * vw + left as usize) * 4;
        view[dst..dst + n * 4].copy_from_slice(&popup[src..src + n * 4]);
    }
}

#[cfg(test)]
mod tests {
    use super::{composite, flags, held, mac_char, mac_key, vkey};
    use crate::{Button, Mods};

    #[test]
    fn keys_read_as_the_codes_chromium_knows() {
        assert_eq!(vkey("a"), 0x41);
        assert_eq!(vkey("Z"), 0x5A);
        assert_eq!(vkey("7"), 0x37);
        assert_eq!(vkey("enter"), 0x0D);
        assert_eq!(vkey("f5"), 0x74);
        assert_eq!(vkey("/"), 0xBF);
        assert_eq!(vkey("f99"), 0);
        assert_eq!(vkey("é"), 0);
        assert_eq!(vkey("fn"), 0);
    }

    #[test]
    fn keys_read_as_the_codes_macos_gives_them() {
        assert_eq!(mac_key("a"), Some(0x00));
        assert_eq!(mac_key("Q"), Some(0x0C));
        assert_eq!(mac_key("z"), Some(0x06));
        assert_eq!(mac_key("0"), Some(0x1D));
        assert_eq!(mac_key("5"), Some(0x17));
        assert_eq!(mac_key("enter"), Some(0x24));
        assert_eq!(mac_key("backspace"), Some(0x33));
        assert_eq!(mac_key("\\"), Some(0x2A));
        assert_eq!(mac_key("f1"), Some(0x7A));
        assert_eq!(mac_key("f20"), Some(0x5A));
        assert_eq!(mac_key("f21"), None);
        assert_eq!(mac_key("f0"), None);
        assert_eq!(mac_key("é"), None);
        assert_eq!(mac_key("fn"), None);
    }

    #[test]
    fn keys_carry_the_characters_appkit_gives_them() {
        assert_eq!(mac_char("q", true), Some(u16::from(b'Q')));
        assert_eq!(mac_char("/", false), Some(u16::from(b'/')));
        assert_eq!(mac_char("backspace", false), Some(0x7F));
        assert_eq!(mac_char("up", false), Some(0xF700));
        assert_eq!(mac_char("f1", false), Some(0xF704));
        assert_eq!(mac_char("f20", false), Some(0xF717));
        assert_eq!(mac_char("f21", false), None);
        assert_eq!(mac_char("shift", false), None);
        assert_eq!(mac_char("é", false), None);
        assert_eq!(mac_char("?", true), Some(u16::from(b'?')));
    }

    #[test]
    fn shifted_symbols_read_as_the_key_they_are_typed_on() {
        assert_eq!(vkey("!"), vkey("1"));
        assert_eq!(vkey("?"), vkey("/"));
        assert_eq!(mac_key("{"), mac_key("["));
        assert_eq!(mac_key("\""), Some(0x27));
        assert!(held("?", Mods::default()).shift);
        assert!(!held("/", Mods::default()).shift);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_key_event_carries_its_macos_code_and_character() {
        use super::native;
        assert_eq!(native("a", true), (0x00, u16::from(b'A')));
        assert_eq!(native("!", true), (0x12, u16::from(b'!')));
        assert_eq!(native("up", false), (0x7E, 0xF700));
    }

    #[test]
    fn modifiers_and_the_held_button_become_event_flags() {
        assert_eq!(flags(Mods::default(), None), 0);
        assert_eq!(flags(Mods { shift: true, control: true, ..Mods::default() }, None), 0b110);
        assert_eq!(flags(Mods { platform: true, ..Mods::default() }, Some(Button::Left)), 0b1001_0000);
    }

    #[test]
    fn a_popup_draws_over_the_page_clipped_to_its_edges() {
        let px = |v: u8| [v; 4];
        let mut view: Vec<u8> = [0u8; 4 * 3 * 2].to_vec(); // 3×2
        let popup: Vec<u8> = [px(1), px(2), px(3), px(4)].concat(); // 2×2
        composite(&mut view, 3, &popup, 2, 2, 1);
        let at = |x: usize, y: usize| view[(y * 3 + x) * 4];
        assert_eq!((at(2, 1), at(1, 1), at(2, 0)), (1, 0, 0));
        let mut view = vec![0u8; 4 * 3 * 2];
        composite(&mut view, 3, &popup, 2, -1, -1);
        assert_eq!(view[0], 4);
    }
}
