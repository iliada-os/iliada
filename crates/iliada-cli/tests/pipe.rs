//! The command line in a pipe whose reader leaves early (`iliada do | head`).

use std::io::Read;
use std::process::{Command, Stdio};

#[test]
fn a_reader_that_leaves_is_no_crash() {
    let mut iliada = Command::new(env!("CARGO_BIN_EXE_iliada"))
        .arg("do")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Gone before the first line.
    drop(iliada.stdout.take());
    let mut said = String::new();
    iliada.stderr.take().unwrap().read_to_string(&mut said).unwrap();
    assert!(iliada.wait().unwrap().success(), "{said}");
    assert_eq!(said, "");
}
