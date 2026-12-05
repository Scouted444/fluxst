//! Desktop notifications for DMs and mentions.

/// Show a system notification without blocking the UI.
pub fn show(title: String, body: String, sound: bool) {
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname("Fluxst").summary(&title).body(&body);
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            n.icon("fluxst");
            if sound {
                n.sound_name("message-new-instant");
            }
        }
        #[cfg(target_os = "macos")]
        if sound {
            n.sound_name("Glass");
        }
        let _ = sound;
        let _ = n.show();
    });
}
