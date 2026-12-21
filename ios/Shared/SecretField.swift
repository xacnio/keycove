// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit

/// Text field whose text can be hidden without losing it. Swapping SecureField/TextField makes a new
/// field, and a secure field clears on the first key after focus. Here one UITextField only toggles
/// isSecureTextEntry and edits are applied by hand (delegate returns false), so it never clears.
struct SecretTextField: UIViewRepresentable {
    @Binding var text: String
    var secure: Bool
    var placeholder: String?
    var font: UIFont = .preferredFont(forTextStyle: .body)
    var textColor: UIColor = .label
    var placeholderColor: UIColor = .placeholderText
    /// SwiftUI's tint doesn't reach UIKit views.
    var tint: UIColor?
    var keyboard: UIKeyboardType = .default
    var contentType: UITextContentType?
    var autocapitalization: UITextAutocapitalizationType = .none
    var returnKey: UIReturnKeyType = .default
    /// Whether the field has focus; set true to focus it.
    var focused: Binding<Bool>?
    var onSubmit: (() -> Void)?

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextField {
        let field = UITextField()
        field.delegate = context.coordinator
        field.borderStyle = .none
        field.backgroundColor = .clear
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.smartDashesType = .no
        field.smartQuotesType = .no
        field.smartInsertDeleteType = .no
        field.adjustsFontForContentSizeCategory = true
        field.setContentHuggingPriority(.defaultHigh, for: .vertical)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.addTarget(context.coordinator, action: #selector(Coordinator.changed(_:)), for: .editingChanged)
        field.text = text
        field.isSecureTextEntry = secure
        return field
    }

    func updateUIView(_ field: UITextField, context: Context) {
        context.coordinator.parent = self
        field.font = font
        field.textColor = textColor
        if let tint { field.tintColor = tint }
        field.keyboardType = keyboard
        field.textContentType = contentType
        field.autocapitalizationType = autocapitalization
        field.returnKeyType = returnKey
        if let placeholder {
            field.attributedPlaceholder = NSAttributedString(
                string: placeholder, attributes: [.foregroundColor: placeholderColor, .font: font]
            )
        } else {
            field.attributedPlaceholder = nil
        }
        if field.text != text { field.text = text }
        if field.isSecureTextEntry != secure {
            // Toggling the mode can leave the caret at the old font's position: reset text and selection.
            let selection = field.selectedTextRange
            field.isSecureTextEntry = secure
            let current = field.text
            field.text = nil
            field.text = current
            if let selection { field.selectedTextRange = selection }
        }
        if let focused {
            if focused.wrappedValue && !field.isFirstResponder {
                DispatchQueue.main.async { if field.window != nil { field.becomeFirstResponder() } }
            } else if !focused.wrappedValue && field.isFirstResponder {
                DispatchQueue.main.async { field.resignFirstResponder() }
            }
        }
    }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var parent: SecretTextField

        init(_ parent: SecretTextField) { self.parent = parent }

        func textField(_ field: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
            let current = field.text ?? ""
            guard let swiftRange = Range(range, in: current) else { return false }
            let next = current.replacingCharacters(in: swiftRange, with: string)
            field.text = next
            let offset = range.location + (string as NSString).length
            if let caret = field.position(from: field.beginningOfDocument, offset: offset) {
                field.selectedTextRange = field.textRange(from: caret, to: caret)
            }
            if parent.text != next { parent.text = next }
            return false
        }

        /// Text that bypasses the delegate (password AutoFill, dictation).
        @objc func changed(_ field: UITextField) {
            let now = field.text ?? ""
            if parent.text != now { parent.text = now }
        }

        func textFieldDidBeginEditing(_ field: UITextField) {
            if parent.focused?.wrappedValue == false { parent.focused?.wrappedValue = true }
        }

        func textFieldDidEndEditing(_ field: UITextField) {
            if parent.focused?.wrappedValue == true { parent.focused?.wrappedValue = false }
        }

        func textFieldShouldReturn(_ field: UITextField) -> Bool {
            if let onSubmit = parent.onSubmit {
                onSubmit()
            } else {
                field.resignFirstResponder()
            }
            return false
        }
    }
}

extension UIFont {
    /// Scales with Dynamic Type like `style`; system font when missing (extensions don't bundle fonts).
    static func scaled(_ name: String?, size: CGFloat, style: UIFont.TextStyle = .body, monospaced: Bool = false) -> UIFont {
        let base = name.flatMap { UIFont(name: $0, size: size) }
            ?? (monospaced ? .monospacedSystemFont(ofSize: size, weight: .regular) : .systemFont(ofSize: size))
        return UIFontMetrics(forTextStyle: style).scaledFont(for: base)
    }
}
