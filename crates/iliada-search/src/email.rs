//! A click on an email address: the mail app opens with it. Without one,
//! agora shows the mail apps there are; before, nothing happened.

use crate::apps::App;

/// The app that writes emails. Not a browser: some say they open these links
/// and then only show an empty page.
fn mail_app(apps: &[App]) -> Option<&App> {
    let opens = |a: &App, kind: &str| a.mime.iter().any(|m| m == kind);
    apps.iter().find(|a| opens(a, "x-scheme-handler/mailto") && !opens(a, "x-scheme-handler/https"))
}

/// What to start for `link` (`mailto:...`).
pub fn command(apps: &[App], link: &str) -> Vec<String> {
    match mail_app(apps) {
        Some(app) => app.exec.iter().cloned().chain([link.to_owned()]).collect(),
        None => ["iliada-store-gui", "--search", "mail"].map(str::to_owned).to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::parse_entry;

    #[test]
    fn an_email_link_opens_the_mail_app_or_offers_one() {
        let app = |id: &str, kinds: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName={id}\nExec={id} %u\nMimeType={kinds}\n");
            parse_entry(id, &text).unwrap()
        };
        let browser = app("chrome", "x-scheme-handler/https;x-scheme-handler/mailto;");
        let photos = app("photos", "image/png;");
        let link = "mailto:someone@example.com";
        assert_eq!(command(&[browser.clone(), photos.clone()], link), ["iliada-store-gui", "--search", "mail"]);
        let mail = app("mail-app", "message/rfc822;x-scheme-handler/mailto;");
        assert_eq!(command(&[browser, photos, mail], link), ["mail-app", link]);
    }
}
