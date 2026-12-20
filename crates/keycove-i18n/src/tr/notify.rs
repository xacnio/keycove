//! Turkish for the renewal notifications (`keycove_core::organize::renewal_alert_text`) and the
//! setting that turns them on. Keys are the English source text exactly as written in the code,
//! one entry a line (the catalog tests read them so). Turkish puts no plural after a number:
//! "3 kaydın", never "3 kayıtların".

pub(crate) const ENTRIES: &[(&str, &str)] = &[
    ("{due} {due|item is|items are} due for renewal", "{due} kaydın yenileme zamanı geldi"),
    ("{soon} {soon|item is|items are} due for renewal within a week", "{soon} kaydın yenileme zamanı bir hafta içinde geliyor"),
    ("{due} {due|item is|items are} due for renewal, {soon} more within a week", "{due} kaydın yenileme zamanı geldi, {soon} kaydın da bir hafta içinde geliyor"),
    // The setting (the same words on every platform).
    ("Renewal notifications", "Yenileme bildirimleri"),
    ("Notification time", "Bildirim saati"),
    ("A notification when renewal reminders fall due or come within a week. It says only how many items, never which.", "Yenileme hatırlatıcılarının zamanı geldiğinde ya da bir hafta kaldığında bildirim gösterir. Bildirim yalnızca kaç kayıt olduğunu söyler, hangileri olduğunu asla."),
    // The desktop's settings: the section, and where the notifications come from.
    ("Notifications", "Bildirimler"),
    ("Windows shows them at the chosen time, even when Keycove is closed.", "Windows, Keycove kapalıyken bile bildirimleri seçilen saatte gösterir."),
    ("Shown at the chosen time while Keycove is running.", "Keycove çalışırken seçilen saatte gösterilir."),
];
