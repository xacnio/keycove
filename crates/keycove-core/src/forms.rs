// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Classifies form fields (username, password, one-time code) from their id, name, hint, label.
//! Lowercase substring match, Turkish and English. Field type and platform hints decide first.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Username,
    Password,
    /// Authenticator or SMS code.
    Code,
    Other,
}

impl FieldKind {
    pub fn key(self) -> &'static str {
        match self {
            FieldKind::Username => "username",
            FieldKind::Password => "password",
            FieldKind::Code => "code",
            FieldKind::Other => "other",
        }
    }
}

/// Words that make a field a one-time code regardless of the rest ("otpPassword" too).
pub const CODE_WORDS: &[&str] = &[
    "otp", "totp", "2fa", "mfa", "one-time", "one time", "onetime", "one_time", "authcode", "auth_code", "auth-code",
    "authenticator", "verification_code", "verificationcode", "verification code", "security code", "security_code",
    "tek kullanımlık", "doğrulama kodu", "dogrulama kodu", "dogrulama_kodu", "güvenlik kodu", "guvenlik kodu", "onay kodu",
];

/// Code words only when nothing says password and no [`NOT_CODE_WORDS`] match ("promo code").
pub const WEAK_CODE_WORDS: &[&str] = &["verification", "verify", "doğrulama", "dogrulama", "code", "kod"];

/// Codes that are not one-time codes.
pub const NOT_CODE_WORDS: &[&str] = &[
    "promo", "coupon", "kupon", "zip", "postal", "posta", "country", "ülke", "referral", "invite", "davet", "discount",
    "indirim", "captcha", "gift", "hediye", "voucher",
];

pub const PASSWORD_WORDS: &[&str] =
    &["password", "passwd", "pass_", "pwd", "şifre", "sifre", "parola", "passwort", "contraseña", "mot de passe"];

pub const USERNAME_WORDS: &[&str] = &[
    "user", "email", "e-mail", "e_mail", "mail", "login", "log in", "log_in", "signin", "sign in", "sign_in", "identifier",
    "account", "phone", "telefon", "kullanıcı", "kullanici", "e-posta", "eposta", "oturum", "giriş", "giris",
];

/// Text boxes that are never a username or password.
pub const NOT_USERNAME_WORDS: &[&str] = &["search", "arama", "query", "newsletter", "bülten", "subscribe", "abone"];

fn any(described: &str, words: &[&str]) -> bool {
    words.iter().any(|word| described.contains(word))
}

/// `described`: id, name, hint and label, any case.
pub fn classify(described: &str) -> FieldKind {
    let described = described.to_lowercase();
    let not_search = !any(&described, NOT_USERNAME_WORDS);
    if any(&described, CODE_WORDS) {
        FieldKind::Code
    } else if any(&described, PASSWORD_WORDS) && not_search {
        FieldKind::Password
    } else if any(&described, WEAK_CODE_WORDS) && !any(&described, NOT_CODE_WORDS) {
        FieldKind::Code
    } else if any(&described, USERNAME_WORDS) && not_search {
        FieldKind::Username
    } else {
        FieldKind::Other
    }
}

/// Android `autofillHints` / HTML `autocomplete`. `None`: nothing Keycove fills;
/// `Some(Other)`: a field to leave alone (card number, address, name).
pub fn hint_kind(hint: &str) -> Option<FieldKind> {
    const USERNAME_HINTS: &[&str] = &["username", "emailaddress", "email", "phone", "phonenumber", "login", "tel"];
    const IGNORED_HINTS: &[&str] =
        &["creditcardnumber", "creditcardsecuritycode", "postaladdress", "postalcode", "name", "cc-number", "cc-csc"];
    let hint = hint.trim().to_lowercase();
    if hint.contains("otp") || hint.contains("one-time-code") || hint.contains("onetimecode") {
        Some(FieldKind::Code)
    } else if hint.contains("password") {
        Some(FieldKind::Password)
    } else if USERNAME_HINTS.contains(&hint.as_str()) || hint.contains("username") || hint.contains("email") {
        Some(FieldKind::Username)
    } else if IGNORED_HINTS.contains(&hint.as_str()) {
        Some(FieldKind::Other)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_fields_by_their_words() {
        assert_eq!(classify("login_username Email or phone"), FieldKind::Username);
        assert_eq!(classify("E-posta adresi"), FieldKind::Username);
        assert_eq!(classify("KULLANICI ADI"), FieldKind::Username);
        assert_eq!(classify("txtPassword"), FieldKind::Password);
        assert_eq!(classify("Şifre"), FieldKind::Password);
        assert_eq!(classify("otpPassword"), FieldKind::Code);
        assert_eq!(classify("verification code"), FieldKind::Code);
        assert_eq!(classify("Doğrulama kodu"), FieldKind::Code);
        assert_eq!(classify("sms_code"), FieldKind::Code);
        // The guards.
        assert_eq!(classify("verify_password"), FieldKind::Password);
        assert_eq!(classify("promo code"), FieldKind::Other);
        assert_eq!(classify("posta kodu"), FieldKind::Other);
        assert_eq!(classify("search users"), FieldKind::Other);
        assert_eq!(classify("search password manager"), FieldKind::Other);
        assert_eq!(classify("newsletter email"), FieldKind::Other);
        assert_eq!(classify("first name"), FieldKind::Other);
    }

    #[test]
    fn reads_platform_hints() {
        assert_eq!(hint_kind("smsOTPCode"), Some(FieldKind::Code));
        assert_eq!(hint_kind("one-time-code"), Some(FieldKind::Code));
        assert_eq!(hint_kind("password"), Some(FieldKind::Password));
        assert_eq!(hint_kind("newPassword"), Some(FieldKind::Password));
        assert_eq!(hint_kind("emailAddress"), Some(FieldKind::Username));
        assert_eq!(hint_kind("username"), Some(FieldKind::Username));
        assert_eq!(hint_kind("creditCardNumber"), Some(FieldKind::Other));
        assert_eq!(hint_kind("name"), Some(FieldKind::Other));
        assert_eq!(hint_kind("something"), None);
    }
}
