package dev.xacnio.keycove.ui.item

import uniffi.keycove_mobile.ItemInput
import uniffi.keycove_mobile.NamedValue

/** The value an `EditorField.key` names in the form. */
internal fun ItemInput.read(key: String): String = when {
    key == "title" -> title
    key == "username" -> username
    key == "password" -> password
    key == "url" -> urls.joinToString("\n")
    key == "totp" -> totp
    key == "backup_codes" -> backupCodes
    key == "notes" -> notes
    key == "account" -> account
    key.startsWith("card.") -> when (key.removePrefix("card.")) {
        "holder" -> card.holder
        "number" -> card.number
        "expiry" -> card.expiry
        "cvv" -> card.cvv
        "pin" -> card.pin
        else -> ""
    }
    key.startsWith("identity.") -> when (key.removePrefix("identity.")) {
        "full_name" -> identity.fullName
        "email" -> identity.email
        "phone" -> identity.phone
        "address" -> identity.address
        "city" -> identity.city
        "postal_code" -> identity.postalCode
        "country" -> identity.country
        "birth_date" -> identity.birthDate
        "national_id" -> identity.nationalId
        else -> ""
    }
    key.startsWith("value.") -> values.firstOrNull { it.key == key.removePrefix("value.") }?.value.orEmpty()
    else -> ""
}

/** The form with [value] in the place [key] names. */
internal fun ItemInput.write(key: String, value: String): ItemInput = when {
    key == "title" -> copy(title = value)
    key == "username" -> copy(username = value)
    key == "password" -> copy(password = value)
    key == "url" -> copy(urls = value.split('\n'))
    key == "totp" -> copy(totp = value)
    key == "backup_codes" -> copy(backupCodes = value)
    key == "notes" -> copy(notes = value)
    key == "account" -> copy(account = value)
    key.startsWith("card.") -> copy(
        card = when (key.removePrefix("card.")) {
            "holder" -> card.copy(holder = value)
            "number" -> card.copy(number = value)
            "expiry" -> card.copy(expiry = value)
            "cvv" -> card.copy(cvv = value)
            "pin" -> card.copy(pin = value)
            else -> card
        },
    )
    key.startsWith("identity.") -> copy(
        identity = when (key.removePrefix("identity.")) {
            "full_name" -> identity.copy(fullName = value)
            "email" -> identity.copy(email = value)
            "phone" -> identity.copy(phone = value)
            "address" -> identity.copy(address = value)
            "city" -> identity.copy(city = value)
            "postal_code" -> identity.copy(postalCode = value)
            "country" -> identity.copy(country = value)
            "birth_date" -> identity.copy(birthDate = value)
            "national_id" -> identity.copy(nationalId = value)
            else -> identity
        },
    )
    key.startsWith("value.") -> {
        val name = key.removePrefix("value.")
        val present = values.any { it.key == name }
        val next = when {
            value.isEmpty() -> values.filterNot { it.key == name }
            present -> values.map { if (it.key == name) NamedValue(name, value) else it }
            else -> values + NamedValue(name, value)
        }
        copy(values = next)
    }
    else -> this
}

/** The form as it is saved, and compared for unsaved changes: no blank addresses, bare card digits. */
internal fun ItemInput.tidy(): ItemInput = copy(
    urls = urls.map { it.trim() }.filter { it.isNotEmpty() },
    card = card.copy(number = card.number.filter { it.isDigit() }),
    tags = tags.map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
)
