// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Turkish for the first-run steps.

pub(crate) const ENTRIES: &[(&str, &str)] = &[
    ("Vault", "Kasa"),
    ("Done", "Hazır"),
    ("Step {step} of {total}", "Adım {step} / {total}"),
    ("Continue", "Devam"),
    ("Skip for now", "Şimdilik atla"),
    ("Skip setup", "Kurulumu atla"),
    ("Set up", "Kur"),
    ("Sync your devices", "Cihazlarını eşitle"),
    ("Keep this vault up to date on your phone and other computers. Only a copy encrypted with your vault key leaves this device. You can skip this and turn it on later in Settings › Sync.", "Bu kasayı telefonunda ve diğer bilgisayarlarında güncel tut. Bu cihazdan yalnızca kasa anahtarınla şifrelenmiş bir kopya çıkar. Bu adımı atlayıp daha sonra Ayarlar › Eşitleme'den açabilirsin."),
    ("Fill passwords faster", "Parolaları daha hızlı doldur"),
    ("Choose how Keycove fills your logins. You can skip this and set it up later in Settings.", "Keycove'un girişlerini nasıl dolduracağını seç. Bu adımı atlayıp daha sonra Ayarlar'dan kurabilirsin."),
    ("You’re all set", "Hazırsın"),
    ("Your vault is ready. You can change any of these at any time in Settings.", "Kasan hazır. Bunları istediğin zaman Ayarlar'dan değiştirebilirsin."),
    ("System AutoFill", "Sistem Otomatik Doldurma"),
    ("Fill passwords, passkeys and 2FA codes in Safari and other apps, right from the field.", "Safari'de ve diğer uygulamalarda parolaları, geçiş anahtarlarını ve 2FA kodlarını doğrudan alandan doldur."),
    ("Open System Settings › General › AutoFill & Passwords and turn on Keycove.", "Sistem Ayarları › Genel › Otomatik Doldurma ve Parolalar'ı aç ve Keycove'u etkinleştir."),
    ("Open AutoFill settings", "Otomatik Doldurma ayarlarını aç"),
    ("Turn on Keycove in System Settings › General › AutoFill & Passwords.", "Keycove'u Sistem Ayarları › Genel › Otomatik Doldurma ve Parolalar'dan etkinleştir."),
    ("Vault ready", "Kasa hazır"),
    ("Only your master password opens it. No one can recover it for you.", "Onu yalnızca ana parolan açar. Kimse senin yerine geri getiremez."),
    ("Syncing with {provider}", "{provider} ile eşitleniyor"),
    ("Changes reach your other devices by themselves.", "Değişiklikler diğer cihazlarına kendiliğinden ulaşır."),
    ("Sync is off", "Eşitleme kapalı"),
    ("Turn it on anytime in Settings › Sync.", "İstediğin zaman Ayarlar › Eşitleme'den açabilirsin."),
    ("{count} {count|browser|browsers} connected", "{count} tarayıcı bağlı"),
    ("Keycove fills logins and offers to save new ones.", "Keycove girişleri doldurur, yenilerini kaydetmeyi önerir."),
    ("No browser connected", "Bağlı tarayıcı yok"),
    ("Add the extension anytime in Settings › Browser.", "Eklentiyi istediğin zaman Ayarlar › Tarayıcı'dan ekleyebilirsin."),
    ("Quick search: {keys}", "Hızlı arama: {keys}"),
    ("Press it in any app to find a login.", "Bir girişi bulmak için herhangi bir uygulamada bu kısayola bas."),
    ("Quick search is off", "Hızlı arama kapalı"),
    ("Turn it on anytime in Settings › General.", "İstediğin zaman Ayarlar › Genel'den açabilirsin."),
];
