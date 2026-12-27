import AppKit
import SwiftUI

/// One set of colour tokens. The dark one is docs/design/ui-blueprint/design-tokens.json; the others are our own.
struct Palette {
    let dark: Bool
    /// How much of the panel colour covers the desktop behind the widget.
    let glass: Double
    let backgroundStart, backgroundMiddle, backgroundEnd: UInt32
    let panel, elevated, border, separator: UInt32
    let text, muted, mint, mintText: UInt32
    let successBackground, idleBackground, idleText: UInt32
    let attentionBackground, attentionText, errorBackground, errorText: UInt32
    let statusPill, track: UInt32
}

enum ThemeName: String, CaseIterable, Identifiable {
    case dark, light, pastel, anime, comic

    var id: String { rawValue }
    var title: String {
        switch self {
        case .dark: L("Dark", "Gelap")
        case .light: L("Light", "Terang")
        case .pastel: "Pastel"
        case .anime: "Anime"
        case .comic: L("Comic", "Komik")
        }
    }

    var palette: Palette {
        switch self {
        case .dark:
            Palette(dark: true, glass: 0.35, backgroundStart: 0x244752, backgroundMiddle: 0x17363C, backgroundEnd: 0x1E4B4E,
                    panel: 0x13292D, elevated: 0x1D333C, border: 0x355056, separator: 0x3A5359,
                    text: 0xE3ECEB, muted: 0xA5B9BB, mint: 0xABE9C9, mintText: 0x143E32,
                    successBackground: 0x234B40, idleBackground: 0x314851, idleText: 0xCADBDE,
                    attentionBackground: 0x59482D, attentionText: 0xF4D29B, errorBackground: 0x552F35, errorText: 0xFFB7BA,
                    statusPill: 0x071215, track: 0x314D53)
        case .light:
            Palette(dark: false, glass: 0.92, backgroundStart: 0xE4F1F2, backgroundMiddle: 0xF2F6F6, backgroundEnd: 0xDDEDE6,
                    panel: 0xF5F8F8, elevated: 0xFFFFFF, border: 0xC5D3D5, separator: 0xD5E0E2,
                    text: 0x14282C, muted: 0x47595D, mint: 0x0F6B4A, mintText: 0xFFFFFF,
                    successBackground: 0xDCF2E7, idleBackground: 0xE3EAEC, idleText: 0x33484D,
                    attentionBackground: 0xFFF0D1, attentionText: 0x6B4A06, errorBackground: 0xFDE2E4, errorText: 0x8F1D27,
                    statusPill: 0xFFFFFF, track: 0xD5E0E2)
        case .pastel:
            Palette(dark: false, glass: 0.92, backgroundStart: 0xFFE3EC, backgroundMiddle: 0xEDE4FF, backgroundEnd: 0xDDF3FF,
                    panel: 0xFFF5F8, elevated: 0xFFFFFF, border: 0xE8C6D6, separator: 0xF0D9E4,
                    text: 0x3A2438, muted: 0x664A63, mint: 0x8A2F6B, mintText: 0xFFFFFF,
                    successBackground: 0xF0E0FA, idleBackground: 0xEFE6F5, idleText: 0x4A355E,
                    attentionBackground: 0xFFEBD6, attentionText: 0x6E3F0A, errorBackground: 0xFFDFE5, errorText: 0x8E1B33,
                    statusPill: 0xFFFFFF, track: 0xF0D9E4)
        case .anime:
            Palette(dark: true, glass: 0.65, backgroundStart: 0x2A1B5C, backgroundMiddle: 0x1B1535, backgroundEnd: 0x40164A,
                    panel: 0x1B1535, elevated: 0x28204A, border: 0x4B3F7A, separator: 0x443A6E,
                    text: 0xF4EFFF, muted: 0xC2B6E8, mint: 0xFF8AD8, mintText: 0x3A0A2C,
                    successBackground: 0x1F3550, idleBackground: 0x35305C, idleText: 0xDAD4F5,
                    attentionBackground: 0x574020, attentionText: 0xFFD98E, errorBackground: 0x5A2240, errorText: 0xFFB3C7,
                    statusPill: 0x100C22, track: 0x3D3566)
        case .comic:
            Palette(dark: false, glass: 0.95, backgroundStart: 0xFFE066, backgroundMiddle: 0xFFF9E0, backgroundEnd: 0x9ED8FF,
                    panel: 0xFFF9E0, elevated: 0xFFFFFF, border: 0x111111, separator: 0x111111,
                    text: 0x111111, muted: 0x3B3B3B, mint: 0xB3001B, mintText: 0xFFFFFF,
                    successBackground: 0xD8F3D0, idleBackground: 0xE4E4E4, idleText: 0x222222,
                    attentionBackground: 0xFFE066, attentionText: 0x3D2C00, errorBackground: 0xFFD6D6, errorText: 0x8B0000,
                    statusPill: 0xFFFFFF, track: 0xD9D2B0)
        }
    }
}

/// Named tokens of the chosen theme. Views never hardcode colors.
enum Theme {
    static func hex(_ value: UInt32) -> Color {
        Color(.sRGB, red: Double(value >> 16 & 0xFF) / 255, green: Double(value >> 8 & 0xFF) / 255, blue: Double(value & 0xFF) / 255)
    }

    static var palette: Palette { (ThemeName(rawValue: UserDefaults.standard.string(forKey: "theme") ?? "") ?? .dark).palette }

    static var backgroundStart: Color { hex(palette.backgroundStart) }
    static var backgroundMiddle: Color { hex(palette.backgroundMiddle) }
    static var backgroundEnd: Color { hex(palette.backgroundEnd) }
    static var panel: Color { hex(palette.panel) }
    static var elevated: Color { hex(palette.elevated) }
    static var border: Color { hex(palette.border) }
    static var separator: Color { hex(palette.separator) }
    static var text: Color { hex(palette.text) }
    static var muted: Color { hex(palette.muted) }
    static var mint: Color { hex(palette.mint) }
    static var mintText: Color { hex(palette.mintText) }
    static var successBackground: Color { hex(palette.successBackground) }
    static var idleBackground: Color { hex(palette.idleBackground) }
    static var idleText: Color { hex(palette.idleText) }
    static var attentionBackground: Color { hex(palette.attentionBackground) }
    static var attentionText: Color { hex(palette.attentionText) }
    static var errorBackground: Color { hex(palette.errorBackground) }
    static var errorText: Color { hex(palette.errorText) }
    static var statusPill: Color { hex(palette.statusPill) }
    static var track: Color { hex(palette.track) }

    static let widgetRadius: CGFloat = 20, insetRadius: CGFloat = 14, buttonRadius: CGFloat = 11
    static let gap: CGFloat = 20, outerMargin: CGFloat = 24
    /// Panel colour over a wallpaper: enough to keep text readable over any picture.
    static let wallpaperCover = 0.88
}

/// Applies the chosen theme to a window's content and rebuilds it when the choice changes.
struct Themed: ViewModifier {
    @AppStorage("theme") private var theme = "dark"

    func body(content: Content) -> some View {
        content.id(theme)
            .tint(Theme.mint)
            .environment(\.colorScheme, Theme.palette.dark ? .dark : .light)
            .preferredColorScheme(Theme.palette.dark ? .dark : .light)
    }
}

/// The owner's picture under the panel colour; nothing when none is chosen or it cannot be read.
struct Wallpaper: View {
    @AppStorage("wallpaper") private var path = ""

    var body: some View {
        if !path.isEmpty, let image = NSImage(contentsOfFile: path) {
            Color.clear
                .overlay(Image(nsImage: image).resizable().scaledToFill())
                .overlay(Theme.panel.opacity(Theme.wallpaperCover))
                .clipped()
                .accessibilityHidden(true)
        }
    }
}

struct PrimaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.semibold))
            .foregroundStyle(Theme.mintText)
            .frame(maxWidth: .infinity, minHeight: 44)
            .background(Theme.mint.opacity(configuration.isPressed ? 0.8 : 1), in: RoundedRectangle(cornerRadius: Theme.buttonRadius))
            .opacity(enabled ? 1 : 0.5)
    }
}

struct Pill: View {
    let text: String
    var background: Color = Theme.idleBackground
    var foreground: Color = Theme.idleText

    var body: some View {
        Text(verbatim: text).font(.caption.weight(.medium))
            .padding(.horizontal, 9).padding(.vertical, 4)
            .background(background, in: RoundedRectangle(cornerRadius: 7))
            .foregroundStyle(foreground)
    }
}

extension View {
    /// Inset card inside a panel.
    func inset() -> some View {
        padding(16).frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.elevated, in: RoundedRectangle(cornerRadius: Theme.insetRadius))
            .overlay(RoundedRectangle(cornerRadius: Theme.insetRadius).stroke(Theme.border, lineWidth: 1))
    }
}
