//! What Homer says of this computer without a model: its memory, its address
//! in the network, whether it is online, and what he can be asked.

use std::net::{IpAddr, UdpSocket};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::quick::is;

const HELP: &[&str] = &[
    "help",
    "help me",
    "what can you do",
    "what can i ask",
    "what can i ask you",
    "what can i say",
    "how do you work",
    "who are you",
    "βοήθεια",
    "τι μπορείς να κάνεις",
    "τι μπορώ να σου πω",
    "ποιος είσαι",
];
/// With a model he answers these himself; without one, what he can do is
/// the best answer.
const GREETINGS: &[&str] =
    &["hello", "hi", "hey", "good morning", "good evening", "γεια", "γεια σου", "καλημέρα", "καλησπέρα"];
const MEMORY: &[&str] = &[
    "how much memory do i have",
    "how much memory is free",
    "how much memory is left",
    "how much memory does this computer have",
    "how much ram do i have",
    "how much ram is free",
    "how much ram does this computer have",
    "πόση μνήμη έχω",
    "πόση μνήμη έχει ο υπολογιστής",
    "πόση ram έχω",
];
const ADDRESS: &[&str] = &[
    "ip",
    "my ip",
    "ip address",
    "my ip address",
    "what's my ip",
    "what is my ip",
    "what's my ip address",
    "what is my ip address",
    "ποια είναι η ip μου",
    "ποια είναι η διεύθυνση ip μου",
];
const ONLINE: &[&str] = &[
    "am i online",
    "am i connected",
    "am i connected to the internet",
    "is the internet working",
    "does the internet work",
    "is there internet",
    "do i have internet",
    "έχω ίντερνετ",
    "έχω internet",
    "είμαι συνδεδεμένος",
    "δουλεύει το ίντερνετ",
];

const WINDOWS: &[&str] = &[
    "what is open",
    "what's open",
    "what apps are open",
    "which apps are open",
    "what apps are running",
    "which apps are running",
    "what windows are open",
    "which windows are open",
    "show open windows",
    "τι είναι ανοιχτό",
    "τι έχω ανοιχτό",
    "ποιες εφαρμογές είναι ανοιχτές",
    "ποια παράθυρα είναι ανοιχτά",
];

/// The answer to a greeting while he is off.
pub(crate) fn greeted(text: &str) -> Option<String> {
    let text = crate::quick::without_politeness(text);
    is(text.trim_end_matches(['!', '.', ',']), GREETINGS)
        .then(|| answer(crate::quick::greek(text), "help", &Value::Null))
}

pub(crate) fn parse(text: &str) -> Option<&'static str> {
    [("help", HELP), ("memory", MEMORY), ("address", ADDRESS), ("online", ONLINE), ("windows", WINDOWS)]
        .iter()
        .find(|(_, said)| is(text, said))
        .map(|(what, _)| *what)
}

/// Of `/proc/meminfo`: all there is and what apps can still have, in GB as
/// memory is sold (1024).
fn memory(info: &str) -> Option<(f64, f64)> {
    let of = |key: &str| {
        let line = info.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?;
        Some(line.split_whitespace().next()?.parse::<f64>().ok()? / 1024.0 / 1024.0)
    };
    Some((of("MemTotal")?, of("MemAvailable")?))
}

/// The address other computers in the network see. Nothing is sent: a
/// datagram socket that connects only picks its way out.
fn address() -> Option<IpAddr> {
    let way = |from: &str, to: &str| {
        let socket = UdpSocket::bind(from).ok()?;
        socket.connect(to).ok()?;
        Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
    };
    way("0.0.0.0:0", "192.0.2.1:9").or_else(|| way("[::]:0", "[2001:db8::1]:9"))
}

pub(crate) async fn look(what: &str) -> Result<Value> {
    Ok(match what {
        "memory" => {
            let info = std::fs::read_to_string("/proc/meminfo")?;
            let (total, free) = memory(&info).context("could not read how much memory there is")?;
            json!({ "total_gb": total, "free_gb": free })
        }
        "address" => json!(address().map(|a| a.to_string())),
        "online" => {
            let mut ask = tokio::process::Command::new("nmcli");
            ask.args(["networking", "connectivity", "check"]).stdin(std::process::Stdio::null()).kill_on_drop(true);
            let out = tokio::time::timeout(std::time::Duration::from_secs(10), ask.output()).await;
            let out = out.context("the network did not answer")?.context("could not ask the network")?;
            json!(String::from_utf8_lossy(&out.stdout).trim())
        }
        "windows" => {
            let named = |w: &Value| {
                let title =
                    [&w["title"], &w["app"]].into_iter().filter_map(Value::as_str).find(|t| !t.trim().is_empty());
                title.map(|t| t.trim().to_owned())
            };
            json!(crate::desktop::windows().await.iter().filter_map(named).collect::<Vec<_>>())
        }
        _ => Value::Null,
    })
}

pub(crate) fn answer(el: bool, what: &str, found: &Value) -> String {
    match (what, el) {
        ("memory", _) => {
            // A little is kept by the machine itself: 7.7 GB are sold as 8.
            let of = |k: &str| found[k].as_f64().unwrap_or_default();
            let (total, free) = (of("total_gb").ceil(), of("free_gb"));
            if el {
                format!(
                    "Ο υπολογιστής έχει {total:.0} GB μνήμης. Είναι ελεύθερα {}.",
                    format!("{free:.1}").replace('.', ",")
                )
            } else {
                format!("This computer has {total:.0} GB of memory. {free:.1} GB are free.")
            }
        }
        ("address", _) => match (found.as_str(), el) {
            (Some(ip), false) => format!("Your address in this network is {ip}."),
            (Some(ip), true) => format!("Η διεύθυνσή σας σε αυτό το δίκτυο είναι {ip}."),
            (None, false) => "This computer is not in a network.".into(),
            (None, true) => "Ο υπολογιστής δεν είναι σε δίκτυο.".into(),
        },
        ("windows", _) => {
            let open: Vec<&str> = found.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            match (open.is_empty(), el) {
                (true, false) => "No window is open.".into(),
                (true, true) => "Δεν υπάρχει ανοιχτό παράθυρο.".into(),
                (_, false) => format!("These windows are open:\n- {}", open.join("\n- ")),
                (_, true) => format!("Είναι ανοιχτά αυτά τα παράθυρα:\n- {}", open.join("\n- ")),
            }
        }
        ("online", false) => match found.as_str().unwrap_or_default() {
            "full" => "Yes, the internet works.",
            "portal" => "Almost: this network wants you to sign in first. Open a web page to do it.",
            "limited" => "You are in a network, but it has no internet.",
            "none" => "No, this computer is not in a network.",
            _ => "I cannot tell. Open a web page to see.",
        }
        .into(),
        ("online", true) => match found.as_str().unwrap_or_default() {
            "full" => "Ναι, το ίντερνετ δουλεύει.",
            "portal" => "Σχεδόν: αυτό το δίκτυο ζητά πρώτα να συνδεθείτε. Ανοίξτε μια ιστοσελίδα για να το κάνετε.",
            "limited" => "Είστε σε δίκτυο, αλλά δεν έχει ίντερνετ.",
            "none" => "Όχι, ο υπολογιστής δεν είναι σε δίκτυο.",
            _ => "Δεν μπορώ να ξέρω. Ανοίξτε μια ιστοσελίδα για να δείτε.",
        }
        .into(),
        (_, false) => "Hello! Tell me what you need, like:\n\
            • \"open Files\" or \"install Firefox\"\n\
            • \"search for olive trees\" or \"find my report\"\n\
            • \"volume 40\", \"dark mode\" or \"turn on Do Not Disturb\"\n\
            • \"wake me up at 7\", \"remind me to call mum at 5 pm\" or \"what's on tomorrow\"\n\
            • \"pause\", \"what's 15% of 80\" or \"how much space is left\""
            .into(),
        (_, true) => "Γεια σας! Πείτε μου τι χρειάζεστε, όπως:\n\
            • «άνοιξε τα Αρχεία» ή «εγκατάστησε το Firefox»\n\
            • «ψάξε για ελιές»\n\
            • «βάλε την ένταση στο 40» ή «βάλε σκούρο θέμα»\n\
            • «ξύπνησέ με στις 7» ή «τι έχω αύριο»\n\
            • «πόση μπαταρία έχω»"
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_asked_in_many_words() {
        for (said, what) in [
            ("help", "help"),
            ("What can you do?", "help"),
            ("βοήθεια", "help"),
            ("how much RAM do I have?", "memory"),
            ("what's my IP address?", "address"),
            ("am I online?", "online"),
            ("έχω ιντερνετ;", "online"),
            ("what apps are open?", "windows"),
            ("ποιες εφαρμογές είναι ανοιχτές;", "windows"),
        ] {
            let q = crate::quick::parse(said).unwrap_or_else(|| panic!("{said}"));
            assert_eq!((q.tool, &q.input["what"]), ("look_at_computer", &json!(what)), "{said}");
        }
        assert!(parse("help me write a letter").is_none(), "that is for the model");
        assert!(greeted("Hello!").is_some_and(|a| a.starts_with("Hello")));
        assert!(greeted("γεια σου").is_some_and(|a| a.starts_with("Γεια")));
        assert!(greeted("hello world program").is_none());
    }

    /// Whoever tries what the help says gets it.
    #[test]
    fn everything_the_help_names_works() {
        for (el, open, close) in [(false, '"', '"'), (true, '«', '»')] {
            let help = answer(el, "help", &Value::Null);
            let mut rest = help.as_str();
            let mut n = 0;
            while let Some((_, after)) = rest.split_once(open) {
                let (said, after) = after.split_once(close).unwrap();
                assert!(crate::quick::parse(said).is_some(), "{said}");
                (rest, n) = (after, n + 1);
            }
            assert!(n >= 7, "{n}");
        }
    }

    #[test]
    fn answers_are_plain() {
        let info = "MemTotal:        8052548 kB\nMemFree:  1 kB\nMemAvailable:    4194304 kB\n";
        let (total, free) = memory(info).unwrap();
        let found = json!({ "total_gb": total, "free_gb": free });
        assert_eq!(answer(false, "memory", &found), "This computer has 8 GB of memory. 4.0 GB are free.");
        assert!(answer(true, "memory", &found).ends_with("ελεύθερα 4,0."));
        assert_eq!(answer(false, "address", &Value::Null), "This computer is not in a network.");
        assert_eq!(answer(false, "address", &json!("10.0.0.2")), "Your address in this network is 10.0.0.2.");
        assert_eq!(answer(false, "windows", &json!([])), "No window is open.");
        assert_eq!(answer(false, "windows", &json!(["Settings"])), "These windows are open:\n- Settings");
        for state in ["full", "portal", "limited", "none", "unknown"] {
            assert_ne!(answer(false, "online", &json!(state)), answer(true, "online", &json!(state)));
        }
    }
}
