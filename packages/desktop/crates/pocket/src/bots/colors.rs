//! Bot palette, light then dark in RRGGBBAA. Keep surfaces opaque because GPUI paints the ring behind the entire card.
use theme::Token;

pub(crate) const CANVAS: Token = Token::new(0xf7f7f7ff, 0x121212ff);
pub(crate) const CARD: Token = Token::new(0xffffffff, 0x1b1b1bff);
pub(crate) const BOT_BUBBLE: Token = CARD;
pub(crate) const BOT_INK: Token = Token::new(0x111113ff, 0xf5f5f5ff);

/// An owner bubble's fill and ink in the colour of the bot's look, legible at 4.5:1, or 7:1 when macOS is set to
/// increase contrast.
pub(crate) fn owner_colors(avatar: &str) -> (Token, Token) {
    #[cfg(target_os = "macos")]
    let high = objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    #[cfg(not(target_os = "macos"))]
    let high = false;
    owner_colors_at(avatar, if high { 7. } else { 4.5 })
}

pub(crate) fn owner_colors_at(avatar: &str, min: f32) -> (Token, Token) {
    let fill = (ui::Look::decode(avatar).body.hex() << 8) | 0xff;
    let (black, white) = (0x000000ff, 0xffffffff);
    let ink = if theme::contrast::ratio(black, fill) >= theme::contrast::ratio(white, fill) { black } else { white };
    let mut dark = fill;
    while theme::contrast::ratio(white, dark) < min {
        dark = theme::contrast::over(0x00000008, dark);
    }
    if theme::contrast::ratio(ink, fill) < min {
        return (Token::fixed(dark), Token::fixed(white));
    }
    (Token::new(fill, dark), Token::new(ink, white))
}

pub(crate) const SEARCH_FIELD: Token = Token::new(0xffffffff, 0x333333ff);
pub(crate) const SEARCH_SURFACE: Token = Token::new(0xfffffff0, 0x232323f0);
pub(crate) const COMPOSER_SURFACE: Token = Token::new(0xffffffff, 0x1e1e1eff);
pub(crate) const SURFACE_SOLID: Token = Token::new(0xffffffff, 0x141414ff);
pub(crate) const WINDOW_SOLID: Token = Token::new(0xf4f4f5ff, 0x121212ff);
pub(crate) const WELL: Token = Token::new(0xf4f4f5ff, 0x262626ff);
pub(crate) const GLASS: Token = Token::new(0xfcfcfcff, 0x262626ff);
pub(crate) const CODE: Token = Token::new(0xf5f5f5ff, 0x2c2c2cff);
pub(crate) const ACCENT_RING: Token = Token::new(0x11111333, 0xebebeb66);
pub(crate) const SHADOW: Token = Token::new(0x00000024, 0x00000040);

pub(crate) const TEXT: Token = Token::new(0x111113ff, 0xebebebff);
pub(crate) const TEXT_BODY: Token = Token::new(0x3f3f46ff, 0xbcbcbcff);
pub(crate) const TEXT_2: Token = Token::new(0x6f6f78ff, 0xa1a1a1ff);
pub(crate) const TEXT_3: Token = Token::new(0x8b8b94ff, 0x818181ff);
pub(crate) const TEXT_4: Token = Token::new(0xa1a1aaff, 0x6c6c6cff);
pub(crate) const ON_TEXT: Token = Token::new(0xffffffff, 0x171717ff);
pub(crate) const PRIMARY: Token = TEXT;
pub(crate) const ON_PRIMARY: Token = ON_TEXT;

pub(crate) const FILL_1: Token = Token::new(0x11111308, 0xebebeb0d);
pub(crate) const FILL_2: Token = Token::new(0x1111130b, 0xebebeb14);
pub(crate) const FILL_3: Token = Token::new(0x1111130e, 0xebebeb1a);
pub(crate) const FILL_4: Token = Token::new(0x11111311, 0xebebeb1f);
pub(crate) const HAIRLINE: Token = Token::new(0x11111312, 0xebebeb12);
pub(crate) const SEPARATOR: Token = Token::new(0x11111317, 0xebebeb14);
pub(crate) const SEPARATOR_STRONG: Token = Token::new(0x1111131f, 0xebebeb24);
pub(crate) const ACCENT_TINT: Token = Token::new(0x11111317, 0xebebeb29);

pub(crate) const UNREAD: Token = Token::fixed(0x3b82f6ff);
pub(crate) const MENTION: Token = Token::new(0x0284c7ff, 0x5bb8f0ff);
pub(crate) const WORKING: Token = Token::new(0xcc4e00ff, 0xf76b15ff);
pub(crate) const WORKING_BG: Token = Token::new(0xf76b151f, 0xf76b1524);
pub(crate) const WAITING: Token = Token::new(0xad5700ff, 0xffb224ff);
pub(crate) const WAITING_TEXT: Token = Token::new(0xad5700ff, 0xffca16ff);
pub(crate) const WAITING_BG: Token = Token::fixed(0xffb2242e);
pub(crate) const SUCCESS: Token = Token::new(0x2b9a66ff, 0x30a46cff);
pub(crate) const SUCCESS_TEXT: Token = Token::new(0x18794eff, 0x3dd68cff);
pub(crate) const SUCCESS_BG: Token = Token::fixed(0x30a46c21);
pub(crate) const FAILED: Token = Token::new(0xcd2b31ff, 0xe5484dff);
pub(crate) const FAILED_TEXT: Token = Token::new(0xcd2b31ff, 0xff9592ff);
pub(crate) const FAILED_BG: Token = Token::fixed(0xe5484d1c);

pub(crate) const JUMP: Token = Token::fixed(0x0d9488ff);
pub(crate) const GRID_GREEN: Token = Token::fixed(0x50b57fff);
pub(crate) const GRID_CYAN: Token = Token::fixed(0x14a4d6ff);
pub(crate) const GRID_BLUE: Token = Token::fixed(0x427ee5ff);
pub(crate) const GRID_VIOLET: Token = Token::fixed(0xa14adbff);
pub(crate) const GRID_PINK: Token = Token::fixed(0xcf3681ff);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_surfaces_cover_the_ring_painted_under_them() {
        for dark in [false, true] {
            for surface in [CANVAS, BOT_BUBBLE, CARD, SEARCH_FIELD, COMPOSER_SURFACE, CODE, WELL, SURFACE_SOLID] {
                assert_eq!(surface.pick(dark) & 0xff, 0xff);
            }
        }
        assert_eq!(BOT_BUBBLE.pick(true), 0x1b1b1bff);
        assert_eq!(BOT_BUBBLE.pick(false), 0xffffffff);
    }
}
