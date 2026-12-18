import SwiftUI
import UIKit

/// A one-line text field whose text can be hidden and shown (`secure`) without losing it.
///
/// SwiftUI's way, a `SecureField` swapped for a `TextField`, makes a new field each time, and a secure field clears all its
/// text on the first key typed after it gets the cursor: tapping the eye and typing wiped the password. Here one
/// `UITextField` stays, only its `isSecureTextEntry` changes, and every edit is applied by hand (the delegate returns
/// false), so the field never gets to clear itself; the cursor is put back where the edit ended.
struct SecretTextField: UIViewRepresentable {
    @Binding var text: String
    var secure: Bool
    var placeholder: String?
    var font: UIFont = .preferredFont(forTextStyle: .body)
    var textColor: UIColor = .label
    var placeholderColor: UIColor = .placeholderText
    /// The cursor's colour (SwiftUI's `tint` does not reach a UIKit view).
    var tint: UIColor?
    var keyboard: UIKeyboardType = .default
    var contentType: UITextContentType?
    var autocapitalization: UITextAutocapitalizationType = .none
    var returnKey: UIReturnKeyType = .default
    /// Whether the field has the cursor; set it to true to give it the cursor.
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
            // Keeps the cursor and the text: switching the mode alone can leave the caret where it was in the other
            // font, so the text is set again and the selection put back.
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

        /// Text that arrives without the delegate (the system's AutoFill of a password, dictation).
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
    /// A bundled font by name at `size`, following the reader's text size like the text style `style`; the system font
    /// when the name isn't there (the extensions don't carry the app's fonts).
    static func scaled(_ name: String?, size: CGFloat, style: UIFont.TextStyle = .body, monospaced: Bool = false) -> UIFont {
        let base = name.flatMap { UIFont(name: $0, size: size) }
            ?? (monospaced ? .monospacedSystemFont(ofSize: size, weight: .regular) : .systemFont(ofSize: size))
        return UIFontMetrics(forTextStyle: style).scaledFont(for: base)
    }
}
