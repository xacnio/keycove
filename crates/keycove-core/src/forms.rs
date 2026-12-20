//! What a form field is for, from the words that describe it (its id, name, hint, label): the
//! username, the password, a one-time code, or something else. Android's autofill service and
//! its accessibility service each kept their own word lists, which had drifted; this is their
//! union, with the accessibility service's guards (a search box is no username, a promo code is
//! no one-time code). The browser extension keeps its own patterns in `content.js` (regular
//! expressions over the page's attributes), close to these.
//!
//! The words are matched as substrings of the lowercased description, in Turkish and English
//! (a few in other languages). A field's type (`password`, `email`) and the platform's own
//! hints decide first; the words are for fields that say nothing else.

/// What a field takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Username,
    Password,
    /// A one-time code (authenticator, SMS).
    Code,
    /// Text of some other kind.
    Other,
}

impl FieldKind {
    /// `username`, `password`, `code`, `other`.
    pub fn key(self) -> &'static str {
        match self {
            FieldKind::Username => "username",
            FieldKind::Password => "password",
            FieldKind::Code => "code",
            FieldKind::Other => "other",
        }
    }
}

/// Words that make a field a one-time code's whatever else it says ("otpPassword" too).
pub const CODE_WORDS: &[&str] = &[
    "otp", "totp", "2fa", "mfa", "one-time", "one time", "onetime", "one_time", "authcode", "auth_code", "auth-code",
    "authenticator", "verification_code", "verificationcode", "verification code", "security code", "security_code",
    "tek kullanımlık", "doğrulama kodu", "dogrulama kodu", "dogrulama_kodu", "güvenlik kodu", "guvenlik kodu", "onay kodu",
];

/// Words that make it a code only when nothing says it is a password, and not one of
/// [`NOT_CODE_WORDS`] ("verify password" is a password, "promo code" no one-time code).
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

/// Boxes that take text but no username or password.
pub const NOT_USERNAME_WORDS: &[&str] = &["search", "arama", "query", "newsletter", "bülten", "subscribe", "abone"];

fn any(described: &str, words: &[&str]) -> bool {
    words.iter().any(|word| described.contains(word))
}

/// What a field described by `described` (its id, name, hint and label, in any case) takes.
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

/// What a platform autofill hint (Android's `autofillHints`, HTML's `autocomplete`) says a field
/// takes: `None` when it says nothing Keycove fills, `Some(Other)` for one it must leave alone
/// (card numbers, addresses, a person's name).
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
