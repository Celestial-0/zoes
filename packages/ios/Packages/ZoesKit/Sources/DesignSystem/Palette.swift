/// Semantic hues come in tiers: `…Bar` for dots, bars and swatches; the plain name for text on a surface; `…Background` for a tinted line or band.
public enum Palette {
    public static let bg = Token(0xFFFCF5FF, 0x121212FF)
    /// Rows, cards, the composer.
    public static let surface = Token(0xFFFFFFFF, 0x1B1B1AFF)
    /// The 1pt hairline around groups and between rows.
    public static let line = Token(0xE7E7E4FF, 0xFFFFFF14)
    public static let line2 = Token(0xDADAD6FF, 0xFFFFFF21)
    /// Chips, bubbles, the composer's pills.
    public static let fill = Token(0xEFEFECFF, 0xFFFFFF13)
    public static let fill2 = Token(0xF4F4F1FF, 0xFFFFFF0B)
    /// A row or button while pressed.
    public static let press = Token(0xEAEAE6FF, 0xFFFFFF1A)

    public static let text = Token(0x1A1A18FF, 0xF3F3F0FF)
    /// Meta lines, values, group headers.
    public static let text2 = Token(0x686863FF, 0xA8A8A2FF)
    /// Placeholders, times, chevrons, the meta separator.
    public static let text3 = Token(0x767671FF, 0x8D8D87FF)
    /// Text on a `text` fill: the primary button, the selected chip.
    public static let textInverse = Token(0xFFFFFFFF, 0x111110FF)

    /// Running work and links.
    public static let accent = Token(0x5546D9FF, 0x9A91FAFF)
    public static let accentBackground = Token(0x5546D917, 0x9A91FA24)
    public static let accentLine = Token(0x5546D938, 0x9A91FA4D)

    public static let green = Token(0x1D7F45FF, 0x56C985FF)
    public static let greenBar = Token(0x2DA44EFF, 0x3FB461FF)
    public static let greenBackground = Token(0x2DA44E14, 0x3FB4611F)
    public static let red = Token(0xC33A32FF, 0xF2766EFF)
    public static let redBar = Token.fixed(0xE5534BFF)
    public static let redBackground = Token(0xE5534B14, 0xE5534B21)
    /// "Needs you".
    public static let amber = Token(0xA85A08FF, 0xF3AB55FF)
    public static let amberDot = Token(0xE8912DFF, 0xF0A04AFF)
    public static let amberBackground = Token(0xE8912D1F, 0xF0A04A24)

    public static let codeBackground = Token(0xFAFAF8FF, 0x151514FF)
    /// Inline code: its text, and the box and hairline around it.
    public static let codeChipText = Token(0x2F5FC0FF, 0x7EA4E0FF)
    public static let codeChip = Token(0xF1F1EEFF, 0x262626FF)
    public static let codeChipLine = Token(0xDFDFDAFF, 0xFFFFFF1F)
    /// Behind a sheet or menu.
    public static let scrim = Token(0x1818164D, 0x00000080)
    /// A sheet's body, a step up from `surface` in dark.
    public static let sheet = Token(0xFFFFFFFF, 0x1C1C1BFF)
    /// Menus and context menus.
    public static let menu = Token(0xFFFFFFFF, 0x232322FF)
    /// The model picker and other popovers anchored to a control.
    public static let popover = Token(0xFFFFFFFF, 0x222221FF)
    /// The selected segment, and the picker's selected level, in dark.
    public static let segmentOn = Token(0xFFFFFFFF, 0x2A2A28FF)
    public static let terminal = Token.fixed(0x0E0E0DFF)
    public static let terminalText = Token.fixed(0xE6E6E1FF)

    /// The status grid's and the seal's colours, the desktop's tones: Needs you, Done, Failed.
    public static let waiting = Token(0xAD5700FF, 0xFFB224FF)
    public static let success = Token(0x2B9A66FF, 0x30A46CFF)
    public static let failed = Token(0xCD2B31FF, 0xE5484DFF)
    /// The band of light crossing a working label.
    public static let shimmer = Token(0xFFFFFFFF, 0xFFFFFFFF)

    public static let agentClaude = Token.fixed(0xD97757FF)
    public static let agentOmp = Token.fixed(0x9362F4FF)
    public static let agentAntigravity = Token.fixed(0x3186FFFF)
    public static let agentKimi = Token.fixed(0x2389FFFF)

    public static let syntaxKeyword = Token(0x8A3FB8FF, 0xC792EAFF)
    public static let syntaxString = Token(0x1D7F45FF, 0x8BD49CFF)
    public static let syntaxFunction = Token(0x2E5FC4FF, 0x82AAFFFF)
    public static let syntaxNumber = Token(0xA35A00FF, 0xF5B26BFF)
    public static let syntaxComment = Token(0x8B8B85FF, 0x7A7A74FF)
    public static let syntaxType = Token(0xA13D63FF, 0xF2A2C0FF)
}
