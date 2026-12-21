// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI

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
    /// Centred readable column on wide screens; no-op on a phone.
    /// Apply inside the `ScrollView` or `List` so scrolling spans the full width.
    func readableWidth(_ maxWidth: CGFloat = 680) -> some View {
        modifier(ReadableWidth(maxWidth: maxWidth))
    }
}

private struct InSidebarKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// True in the iPad sidebar: opened screens replace the detail column.
    var inSidebar: Bool {
        get { self[InSidebarKey.self] }
        set { self[InSidebarKey.self] = newValue }
    }
}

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
        .glass(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationBarTitleDisplayMode(.inline)
        .keycoveScreen()
    }
}
