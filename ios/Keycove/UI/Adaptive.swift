import SwiftUI

// What lets one set of screens serve the iPhone and the iPad: a readable column width, the sidebar marker, the placeholder
// the detail column shows before anything is opened.

private struct ReadableWidth: ViewModifier {
    let maxWidth: CGFloat
    @Environment(\.horizontalSizeClass) private var sizeClass

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: sizeClass == .regular ? maxWidth : CGFloat.infinity)
            .frame(maxWidth: .infinity)
    }
}

extension View {
    /// On wide screens (iPad, large landscape) keeps the content in a centred column that reads well; on a phone it does
    /// nothing. Put it on the content *inside* a `ScrollView` or `List`, so scrolling still works across the whole width.
    func readableWidth(_ maxWidth: CGFloat = 680) -> some View {
        modifier(ReadableWidth(maxWidth: maxWidth))
    }
}

private struct InSidebarKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// True inside the iPad's sidebar (the home screen there): what is opened from it replaces the detail column.
    var inSidebar: Bool {
        get { self[InSidebarKey.self] }
        set { self[InSidebarKey.self] = newValue }
    }
}

/// The detail column before anything is opened.
struct DetailPlaceholder: View {
    var body: some View {
        VStack(spacing: 12) {
            AppLogo(size: 72)
            Text(L("ios_select_item")).font(.kcTitle).foregroundStyle(Palette.text)
            Text(L("ios_select_item_text"))
                .font(.kcCallout)
                .foregroundStyle(Palette.dim)
                .multilineTextAlignment(.center)
        }
        .padding(32)
        .frame(maxWidth: 420)
        .background(RoundedRectangle(cornerRadius: cardRadius, style: .continuous).fill(Palette.surface.opacity(0.6)))
        .overlay(RoundedRectangle(cornerRadius: cardRadius, style: .continuous).stroke(Palette.line, lineWidth: 1))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationBarTitleDisplayMode(.inline)
        .keycoveScreen()
    }
}
