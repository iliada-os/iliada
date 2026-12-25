//! A click on an email address or a web link: the mail app or the browser
//! opens with it. Without one, agora shows those there are; before, nothing
//! happened.

use crate::apps::App;

const MAIL: &str = "x-scheme-handler/mailto";
const WEB: &str = "x-scheme-handler/https";

/// The app for `link`. A browser does not count as a mail app: some say they
/// open these links and then only show an empty page.
fn app_for<'a>(apps: &'a [App], link: &str) -> Option<&'a App> {
    let opens = |a: &App, kind: &str| a.mime.iter().any(|m| m == kind);
    apps.iter().find(|a| if is_mail(link) { opens(a, MAIL) && !opens(a, WEB) } else { opens(a, WEB) })
}

fn is_mail(link: &str) -> bool {
    link.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
}

/// What to start for `link` (`mailto:...` or `https://...`).
pub fn command(apps: &[App], link: &str) -> Vec<String> {
    let offer = if is_mail(link) { "mail" } else { "browser" };
    match app_for(apps, link) {
        Some(app) => app.exec.iter().cloned().chain([link.to_owned()]).collect(),
        None => ["iliada-store-gui", "--search", offer].map(str::to_owned).to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::parse_entry;

    fn app(id: &str, kinds: &str) -> App {
        let text = format!("[Desktop Entry]\nType=Application\nName={id}\nExec={id} %u\nMimeType={kinds}\n");
        parse_entry(id, &text).unwrap()
    }

    #[test]
    fn an_email_link_opens_the_mail_app_or_offers_one() {
        let browser = app("chrome", "x-scheme-handler/https;x-scheme-handler/mailto;");
        let photos = app("photos", "image/png;");
        let link = "mailto:someone@example.com";
        assert_eq!(command(&[browser.clone(), photos.clone()], link), ["iliada-store-gui", "--search", "mail"]);
        let mail = app("mail-app", "message/rfc822;x-scheme-handler/mailto;");
        assert_eq!(command(&[browser, photos, mail], link), ["mail-app", link]);
    }

    #[test]
    fn a_web_link_opens_the_browser_or_offers_one() {
        let mail = app("mail-app", "x-scheme-handler/mailto;");
        let photos = app("photos", "image/png;");
        for link in ["https://example.com/a?b=c", "http://example.com"] {
            assert_eq!(command(&[mail.clone(), photos.clone()], link), ["iliada-store-gui", "--search", "browser"]);
            let browser = app("firefox", "text/html;x-scheme-handler/http;x-scheme-handler/https;");
            assert_eq!(command(&[mail.clone(), photos.clone(), browser], link), ["firefox", link]);
        }
    }
}
