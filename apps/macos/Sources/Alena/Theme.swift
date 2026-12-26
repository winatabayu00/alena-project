import SwiftUI

/// Named tokens from docs/design/ui-blueprint/design-tokens.json. Views never hardcode colors.
enum Theme {
    static func hex(_ value: UInt32) -> Color {
        Color(.sRGB, red: Double(value >> 16 & 0xFF) / 255, green: Double(value >> 8 & 0xFF) / 255, blue: Double(value & 0xFF) / 255)
    }

    static let backgroundStart = hex(0x244752), backgroundMiddle = hex(0x17363C), backgroundEnd = hex(0x1E4B4E)
    static let panel = hex(0x13292D), elevated = hex(0x1D333C), border = hex(0x355056), separator = hex(0x3A5359)
    static let text = hex(0xE3ECEB), muted = hex(0xA5B9BB), mint = hex(0xABE9C9), mintText = hex(0x143E32)
    static let successBackground = hex(0x234B40), idleBackground = hex(0x314851), idleText = hex(0xCADBDE)
    static let attentionBackground = hex(0x59482D), attentionText = hex(0xF4D29B)
    static let errorBackground = hex(0x552F35), errorText = hex(0xFFB7BA)
    static let statusPill = hex(0x071215), track = hex(0x314D53)

    static let widgetRadius: CGFloat = 20, insetRadius: CGFloat = 14, buttonRadius: CGFloat = 11
    static let gap: CGFloat = 20, outerMargin: CGFloat = 24, sideWidth: CGFloat = 300, assistantWidth: CGFloat = 450
    static let backdrop = LinearGradient(colors: [backgroundStart, backgroundMiddle, backgroundEnd], startPoint: .topLeading, endPoint: .bottomTrailing)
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
    var background = Theme.idleBackground
    var foreground = Theme.idleText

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
