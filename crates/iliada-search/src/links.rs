//! A click on an email address or a web link: the mail app or the browser
//! opens with it. Without one, agora shows those there are; before, nothing
//! happened.

use crate::apps::App;

const MAIL: &str = "x-scheme-handler/mailto";
const WEB: &str = "x-scheme-handler/https";

/// The person's own choice for a kind, from a `mimeapps.list`:
/// `iliada-org.debian.google-chrome.desktop`.
pub fn chosen<'a>(mimeapps: &'a str, kind: &str) -> Option<&'a str> {
    mimeapps
        .lines()
        .skip_while(|l| l.trim() != "[Default Applications]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == kind))
        .and_then(|(_, v)| v.split(';').next())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// What the person chose for links like this one.
pub fn default_for(link: &str) -> Option<String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| crate::home().map(|h| h.join(".config")))?;
    let kind = if is_mail(link) { MAIL } else { WEB };
    ["cosmic-mimeapps.list", "mimeapps.list"]
        .iter()
        .find_map(|f| chosen(&std::fs::read_to_string(config.join(f)).ok()?, kind).map(str::to_owned))
}

/// The app for `link`: the person's `default` if it is here, else the first
/// that opens it. A browser does not count as a mail app: some say they
/// open these links and then only show an empty page.
fn app_for<'a>(apps: &'a [App], link: &str, default: Option<&str>) -> Option<&'a App> {
    let opens = |a: &App, kind: &str| a.mime.iter().any(|m| m == kind);
    let wanted = default.map(|d| d.trim_end_matches(".desktop"));
    let kind = if is_mail(link) { MAIL } else { WEB };
    // Chosen by the person, a browser is their mail app too.
    apps.iter()
        .find(|a| wanted == Some(a.id.as_str()) && opens(a, kind))
        .or_else(|| apps.iter().find(|a| opens(a, kind) && !(is_mail(link) && opens(a, WEB))))
}

fn is_mail(link: &str) -> bool {
    link.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
}

/// What to start for `link` (`mailto:...` or `https://...`).
pub fn command(apps: &[App], link: &str, default: Option<&str>) -> Vec<String> {
    let offer = if is_mail(link) { "mail" } else { "browser" };
    match app_for(apps, link, default) {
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
        assert_eq!(command(&[browser.clone(), photos.clone()], link, None), ["iliada-store-gui", "--search", "mail"]);
        let mail = app("mail-app", "message/rfc822;x-scheme-handler/mailto;");
        assert_eq!(command(&[browser, photos, mail], link, None), ["mail-app", link]);
    }

    #[test]
    fn a_web_link_opens_the_browser_or_offers_one() {
        let mail = app("mail-app", "x-scheme-handler/mailto;");
        let photos = app("photos", "image/png;");
        for link in ["https://example.com/a?b=c", "http://example.com"] {
            assert_eq!(
                command(&[mail.clone(), photos.clone()], link, None),
                ["iliada-store-gui", "--search", "browser"]
            );
            let browser = app("firefox", "text/html;x-scheme-handler/http;x-scheme-handler/https;");
            assert_eq!(command(&[mail.clone(), photos.clone(), browser], link, None), ["firefox", link]);
        }
    }

    #[test]
    fn a_link_opens_in_the_browser_the_person_chose() {
        let web = "text/html;x-scheme-handler/https;x-scheme-handler/mailto;";
        let apps = [app("iliada-firefox", web), app("iliada-chrome", web), app("mail-app", "x-scheme-handler/mailto;")];
        let (site, mail) = ("https://example.com", "mailto:a@example.com");
        assert_eq!(command(&apps, site, Some("iliada-chrome.desktop")), ["iliada-chrome", site]);
        assert_eq!(command(&apps, mail, Some("iliada-chrome.desktop")), ["iliada-chrome", mail]);
        // Not installed any more, or not for links at all.
        assert_eq!(command(&apps, site, Some("iliada-opera.desktop")), ["iliada-firefox", site]);
        assert_eq!(command(&apps, site, Some("mail-app.desktop")), ["iliada-firefox", site]);
        assert_eq!(command(&apps, mail, None), ["mail-app", mail]);
    }

    #[test]
    fn the_choice_is_read_from_the_persons_settings() {
        let list = "[Added Associations]\nx-scheme-handler/https=a.desktop;\n\n[Default Applications]\n\
                    text/html=c.desktop\nx-scheme-handler/https=b.desktop;a.desktop;\nx-scheme-handler/mailto = m.desktop\n";
        assert_eq!(chosen(list, WEB), Some("b.desktop"));
        assert_eq!(chosen(list, MAIL), Some("m.desktop"));
        assert_eq!(chosen("[Default Applications]\ntext/html=c.desktop\n[X]\nx-scheme-handler/https=a", WEB), None);
        assert_eq!(chosen("", WEB), None);
    }
}
