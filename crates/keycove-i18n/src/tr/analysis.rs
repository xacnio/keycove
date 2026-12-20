//! Turkish for the password analysis: why a password is weak, how long it takes to crack, and
//! the risk check. Keys are the English source text exactly as written in the code. Where the
//! phones have the same English (`strings_tools.xml`), the Turkish is the same too
//! (`scripts/check_strings.py`).

pub(crate) const ENTRIES: &[(&str, &str)] = &[
    // The checker's title on the desktop (the phones' tools_gen_check_title).
    ("Check a password", "Parola dene"),
    // Findings (keycove_core::strength::Finding::message)
    ("One of the most common passwords: it’s guessed almost at once.", "En yaygın parolalardan biri: neredeyse anında tahmin edilir."),
    ("Shorter than {min} characters.", "{min} karakterden kısa."),
    ("Contains a common word: guessing tools try these first.", "Yaygın bir kelime içeriyor: tahmin araçları önce bunları dener."),
    ("Contains a year: years are among the first things tried.", "Bir yıl içeriyor: yıllar ilk denenenler arasında."),
    ("Contains a keyboard pattern like qwerty: easy to guess.", "qwerty gibi bir klavye dizilimi içeriyor: tahmini kolay."),
    ("Contains a sequence like abc or 123: easy to guess.", "abc ya da 123 gibi bir dizi içeriyor: tahmini kolay."),
    ("Repeated characters add almost nothing: avoid runs like aaa.", "Tekrarlanan karakterler neredeyse hiçbir şey katmaz: aaa gibi tekrarlardan kaçın."),
    ("Uses only one kind of character: mix in others or make it longer.", "Yalnızca tek tür karakter kullanıyor: başka türler ekle ya da uzat."),
    ("A capital letter only at the start is predictable: add capitals elsewhere too.", "Yalnızca baştaki büyük harf tahmin edilebilir: başka yerlere de büyük harf ekle."),
    ("Digits or symbols only at the end are predictable: spread them through it.", "Yalnızca sondaki rakamlar ya da simgeler tahmin edilebilir: onları araya dağıt."),
    // Crack times (keycove_core::strength::crack_time_text); "{years} {years|year|years}" is in vault.rs.
    ("instantly", "anında"),
    ("{count} {count|second|seconds}", "{count} saniye"),
    ("{count} {count|minute|minutes}", "{count} dakika"),
    ("{count} {count|hour|hours}", "{count} saat"),
    ("{count} {count|day|days}", "{count} gün"),
    ("{count} {count|month|months}", "{count} ay"),
    ("centuries", "yüzyıllar"),
    // Scenarios (keycove_core::strength::Scenario::label) and the checker's headings
    ("Time to crack", "Kırılma süresi"),
    ("Online attack (10 guesses/s)", "Çevrim içi saldırı (saniyede 10 deneme)"),
    ("Leaked database, slow hash", "Sızan veritabanı, yavaş özet"),
    ("Leaked database, fast hash", "Sızan veritabanı, hızlı özet"),
    ("Cracked in: {time}", "Kırılması: {time}"),
    ("What to improve", "İyileştirilecekler"),
    ("No common patterns found.", "Bilinen bir kalıp bulunmadı."),
    // The risk check
    ("Risk check", "Risk kontrolü"),
    ("Check breaches", "Sızıntılarda ara"),
    ("Only the first 5 characters of the password’s SHA-1 hash leave this device.", "Parolanın SHA-1 özetinin yalnızca ilk 5 karakteri bu cihazdan çıkar."),
    ("Seen {count} {count|time|times} in known data breaches", "Bilinen veri sızıntılarında {count} kez görüldü"),
    ("Not found in known data breaches", "Bilinen veri sızıntılarında bulunmadı"),
    ("Couldn’t check: {reason}", "Kontrol edilemedi: {reason}"),
    ("Used by {count} {count|item|items} in your vault", "Kasanda {count} öğede kullanılıyor"),
    ("Not used in your vault", "Kasanda kullanılmıyor"),
];
