//! The browser's end of the line to Homer. The browser starts it for the
//! "Homer for Iliada" extension, inside the browser's own sandbox, and it
//! passes messages on: the extension speaks the browsers' native messaging
//! (a length, then JSON), the service one JSON object a line. It decides
//! nothing and reaches nothing but that one socket (everyday.rs).

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// A page's text is a few KB; a browser that sends more is broken.
const LARGEST: usize = 8 * 1024 * 1024;

fn read_message(from: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut n = [0u8; 4];
    from.read_exact(&mut n)?;
    let n = u32::from_ne_bytes(n) as usize;
    if n > LARGEST {
        return Err(std::io::Error::other("the message is too large"));
    }
    let mut m = vec![0; n];
    from.read_exact(&mut m)?;
    Ok(m)
}

fn write_message(to: &mut impl Write, message: &[u8]) -> std::io::Result<()> {
    to.write_all(&(message.len() as u32).to_ne_bytes())?;
    to.write_all(message)?;
    to.flush()
}

fn main() -> std::io::Result<()> {
    let path = std::env::var("ILIADA_HOMER_LINE").unwrap_or_else(|_| "/run/user/app/homer/line.sock".into());
    // Homer's service may start after the browser, or start again.
    let service = loop {
        match UnixStream::connect(&path) {
            Ok(s) => break s,
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    };
    let mut to_service = service.try_clone()?;
    // The browser closed its end: this process ends, whatever is waiting.
    std::thread::spawn(move || {
        let mut browser = std::io::stdin().lock();
        while let Ok(mut m) = read_message(&mut browser) {
            // JSON has no raw line breaks inside its texts.
            m.retain(|b| *b != b'\n' && *b != b'\r');
            m.push(b'\n');
            if to_service.write_all(&m).is_err() {
                break;
            }
        }
        std::process::exit(0);
    });
    let mut out = std::io::stdout().lock();
    for line in BufReader::new(service).lines() {
        write_message(&mut out, line?.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_go_there_and_back() {
        let mut wire = Vec::new();
        write_message(&mut wire, "{\"id\":1,\"do\":\"τί\"}".as_bytes()).unwrap();
        write_message(&mut wire, b"{}").unwrap();
        let mut from = wire.as_slice();
        assert_eq!(read_message(&mut from).unwrap(), "{\"id\":1,\"do\":\"τί\"}".as_bytes());
        assert_eq!(read_message(&mut from).unwrap(), b"{}");
        assert!(read_message(&mut from).is_err(), "the end");
        assert!(read_message(&mut u32::MAX.to_ne_bytes().as_slice()).is_err(), "too large");
    }
}
