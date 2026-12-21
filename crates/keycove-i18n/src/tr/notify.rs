// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Turkish for renewal notifications (`keycove_core::organize::renewal_alert_text`). One entry per
//! line: the catalog tests parse it. Turkish takes no plural after a number.

pub(crate) const ENTRIES: &[(&str, &str)] = &[
    ("{due} {due|item is|items are} due for renewal", "{due} kaydın yenileme zamanı geldi"),
    ("{soon} {soon|item is|items are} due for renewal within a week", "{soon} kaydın yenileme zamanı bir hafta içinde geliyor"),
    ("{due} {due|item is|items are} due for renewal, {soon} more within a week", "{due} kaydın yenileme zamanı geldi, {soon} kaydın da bir hafta içinde geliyor"),
    // Setting, same wording on every platform.
    ("Renewal notifications", "Yenileme bildirimleri"),
    ("Notification time", "Bildirim saati"),
    ("A notification when renewal reminders fall due or come within a week. It says only how many items, never which.", "Yenileme hatırlatıcılarının zamanı geldiğinde ya da bir hafta kaldığında bildirim gösterir. Bildirim yalnızca kaç kayıt olduğunu söyler, hangileri olduğunu asla."),
    // Desktop settings section and notification source.
    ("Notifications", "Bildirimler"),
    ("Windows shows them at the chosen time, even when Keycove is closed.", "Windows, Keycove kapalıyken bile bildirimleri seçilen saatte gösterir."),
    ("Shown at the chosen time while Keycove is running.", "Keycove çalışırken seçilen saatte gösterilir."),
];
