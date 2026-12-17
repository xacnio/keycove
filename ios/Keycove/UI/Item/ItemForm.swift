import Foundation
import KeycoveCore

// The editor's form is an `ItemInput`; an `EditorField.key` names the place a value goes in it
// (Android's `Form.kt`).

extension ItemInput {
    /// The value an `EditorField.key` names in the form.
    func read(_ key: String) -> String {
        switch key {
        case "title": return title
        case "username": return username
        case "password": return password
        case "url": return urls.joined(separator: "\n")
        case "totp": return totp
        case "backup_codes": return backupCodes
        case "notes": return notes
        case "account": return account
        default: break
        }
        if key.hasPrefix("card.") {
            switch String(key.dropFirst("card.".count)) {
            case "holder": return card.holder
            case "number": return card.number
            case "expiry": return card.expiry
            case "cvv": return card.cvv
            case "pin": return card.pin
            default: return ""
            }
        }
        if key.hasPrefix("identity.") {
            switch String(key.dropFirst("identity.".count)) {
            case "full_name": return identity.fullName
            case "email": return identity.email
            case "phone": return identity.phone
            case "address": return identity.address
            case "city": return identity.city
            case "postal_code": return identity.postalCode
            case "country": return identity.country
            case "birth_date": return identity.birthDate
            case "national_id": return identity.nationalId
            default: return ""
            }
        }
        if key.hasPrefix("value.") {
            let name = String(key.dropFirst("value.".count))
            return values.first { $0.key == name }?.value ?? ""
        }
        return ""
    }

    /// The form with `value` in the place `key` names.
    func write(_ key: String, _ value: String) -> ItemInput {
        var next = self
        switch key {
        case "title": next.title = value
        case "username": next.username = value
        case "password": next.password = value
        case "url": next.urls = value.components(separatedBy: "\n")
        case "totp": next.totp = value
        case "backup_codes": next.backupCodes = value
        case "notes": next.notes = value
        case "account": next.account = value
        default:
            if key.hasPrefix("card.") {
                switch String(key.dropFirst("card.".count)) {
                case "holder": next.card.holder = value
                case "number": next.card.number = value
                case "expiry": next.card.expiry = value
                case "cvv": next.card.cvv = value
                case "pin": next.card.pin = value
                default: break
                }
            } else if key.hasPrefix("identity.") {
                switch String(key.dropFirst("identity.".count)) {
                case "full_name": next.identity.fullName = value
                case "email": next.identity.email = value
                case "phone": next.identity.phone = value
                case "address": next.identity.address = value
                case "city": next.identity.city = value
                case "postal_code": next.identity.postalCode = value
                case "country": next.identity.country = value
                case "birth_date": next.identity.birthDate = value
                case "national_id": next.identity.nationalId = value
                default: break
                }
            } else if key.hasPrefix("value.") {
                let name = String(key.dropFirst("value.".count))
                let present = values.contains { $0.key == name }
                if value.isEmpty {
                    next.values = values.filter { $0.key != name }
                } else if present {
                    next.values = values.map { $0.key == name ? NamedValue(key: name, value: value) : $0 }
                } else {
                    next.values = values + [NamedValue(key: name, value: value)]
                }
            }
        }
        return next
    }

    /// The form as it is saved, and compared for unsaved changes: no blank addresses, bare card digits.
    func tidy() -> ItemInput {
        var next = self
        next.urls = urls.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        next.card.number = card.number.filter { $0.isNumber && $0.isASCII }
        var seen = Set<String>()
        next.tags = tags.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty && seen.insert($0).inserted }
        return next
    }
}
