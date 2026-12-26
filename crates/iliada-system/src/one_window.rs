//! One window per app, however fast or often it is started.
//!
//! COSMIC finds an app's open window by its name on the session bus. The app
//! takes that name only once its window is up, and an app that has stopped
//! answering keeps it until it is gone. So starting Settings twice in either
//! moment used to open two windows. Here the first start holds a lock file
//! for as long as it runs, and a later start hands over to it. When the
//! first goes away before it answers, the starts that were waiting take
//! turns again: one opens, and the others hand over to that one.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What this start of the app should do.
#[derive(Debug)]
pub enum Turn {
    /// Open the window, and keep this for as long as the app runs. (`None`:
    /// there is nowhere to put a lock, so there is nothing to hold.)
    Open(Option<File>),
    /// An open window has it. Leave.
    HandedOver,
}

/// Where `app`'s lock is, for this person's session.
pub fn lock_path(app: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    Some(PathBuf::from(dir).join(format!("{app}.lock")))
}

/// Wait for this start's turn. `hand_over` asks the open window to come
/// forward and says whether it did; it is asked again every `pause`, up to
/// `tries` times. After that this start gives up without a window: there is
/// one already, even if it is slow, and never two.
pub fn take_turn(lock: Option<&Path>, pause: Duration, tries: u32, mut hand_over: impl FnMut() -> bool) -> Turn {
    let Some(path) = lock else { return Turn::Open(None) };
    for _ in 0..tries {
        let Ok(file) = OpenOptions::new().create(true).write(true).truncate(false).open(path) else {
            return Turn::Open(None);
        };
        match file.try_lock() {
            Ok(()) => return Turn::Open(Some(file)),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(_)) => return Turn::Open(None),
        }
        drop(file);
        if hand_over() {
            return Turn::HandedOver;
        }
        std::thread::sleep(pause);
    }
    Turn::HandedOver
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, mpsc};

    const PAUSE: Duration = Duration::from_millis(2);

    fn held(turn: Turn) -> File {
        match turn {
            Turn::Open(Some(file)) => file,
            other => panic!("expected to open a window, got {other:?}"),
        }
    }

    #[test]
    fn the_first_start_opens_and_the_next_hands_over() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("app.lock");
        let first = held(take_turn(Some(&lock), PAUSE, 5, || panic!("nobody to ask")));
        assert!(matches!(take_turn(Some(&lock), PAUSE, 5, || true), Turn::HandedOver));
        // Closed and started again: a new window.
        drop(first);
        held(take_turn(Some(&lock), PAUSE, 5, || panic!("nobody to ask")));
    }

    #[test]
    fn a_start_waits_for_a_first_window_that_is_still_opening() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("app.lock");
        let _first = held(take_turn(Some(&lock), PAUSE, 5, || false));
        let mut asked = 0;
        let turn = take_turn(Some(&lock), PAUSE, 50, || {
            asked += 1;
            asked == 10
        });
        assert!(matches!(turn, Turn::HandedOver));
        assert_eq!(asked, 10);
    }

    #[test]
    fn a_window_that_never_answers_still_does_not_make_a_second() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("app.lock");
        let _first = held(take_turn(Some(&lock), PAUSE, 5, || false));
        assert!(matches!(take_turn(Some(&lock), PAUSE, 3, || false), Turn::HandedOver));
    }

    /// Settings had stopped answering, and was started twice more from the
    /// dock. When it went away, both of those opened a window.
    #[test]
    fn when_a_stuck_window_goes_away_only_one_of_those_waiting_opens() {
        const WAITING: usize = 8;
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("app.lock");
        let stuck = held(take_turn(Some(&lock), PAUSE, 5, || false));

        let answers = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(Barrier::new(WAITING + 1));
        let windows = Arc::new(AtomicUsize::new(0));
        let (done, finished) = mpsc::channel();
        for _ in 0..WAITING {
            let (lock, answers, asked) = (lock.clone(), answers.clone(), asked.clone());
            let (windows, done) = (windows.clone(), done.clone());
            std::thread::spawn(move || {
                let mut first_time = true;
                let turn = take_turn(Some(&lock), PAUSE, 5000, || {
                    if std::mem::take(&mut first_time) {
                        asked.wait(); // every start is waiting on the stuck window
                    }
                    answers.load(Ordering::SeqCst)
                });
                let window = match turn {
                    Turn::Open(file) => {
                        windows.fetch_add(1, Ordering::SeqCst);
                        answers.store(true, Ordering::SeqCst); // it answers from now on
                        file
                    }
                    Turn::HandedOver => None,
                };
                done.send(window).unwrap();
            });
        }
        asked.wait();
        drop(stuck);
        // Keep the windows open until every start has had its turn.
        let open: Vec<_> = (0..WAITING).map(|_| finished.recv_timeout(Duration::from_secs(30)).unwrap()).collect();
        assert_eq!(windows.load(Ordering::SeqCst), 1);
        assert_eq!(open.iter().flatten().count(), 1);
    }

    #[test]
    fn with_nowhere_for_a_lock_the_app_still_opens() {
        assert!(matches!(take_turn(None, PAUSE, 3, || false), Turn::Open(None)));
        let missing = Path::new("/nonexistent-iliada/app.lock");
        assert!(matches!(take_turn(Some(missing), PAUSE, 3, || false), Turn::Open(None)));
    }
}
