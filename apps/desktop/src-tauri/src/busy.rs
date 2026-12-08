//! t-4394: the window's web view while another instance of the app is still closing. Started again right after the previous instance
//! was killed, WebView2 can still hold the app's data folder through that instance's helper processes, and making the web view fails
//! with "the requested resource is in use" (HRESULT 0x800700AA) until they are gone, which takes a few seconds. The window is tried
//! again for a while ([`TRIES`] × [`STEP`]); if it is still refused, the app says so in a native message instead of panicking.

use std::time::Duration;

/// How long to wait between two tries.
pub const STEP: Duration = Duration::from_millis(500);
/// How many tries in all: about eight seconds of waiting, longer than the old instance's helpers took to go in the measured cases.
pub const TRIES: u32 = 17;

/// Whether an error is WebView2's "resource in use" (HRESULT 0x800700AA, ERROR_BUSY): the data folder is still held by a closing
/// instance. Read from the error's text, the only form Tauri gives it in (its runtime's error type is not public).
pub fn in_use(error: &str) -> bool {
    error.to_ascii_uppercase().contains("800700AA")
}

/// `make` until it succeeds, fails with an error that is not [`in_use`], or has been tried `tries` times; `sleep` waits `step`
/// between two tries. The last error is returned.
pub fn retry<T, E: std::fmt::Display>(
    tries: u32,
    step: Duration,
    mut sleep: impl FnMut(Duration),
    mut make: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let mut tried = 1;
    loop {
        match make() {
            Err(e) if tried < tries && in_use(&e.to_string()) => {
                tried += 1;
                sleep(step);
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUSY: &str = "failed to create webview: WebView2 error: WindowsError(Error { code: HRESULT(0x800700AA), message: \"The requested resource is in use.\" })";

    #[test]
    fn the_busy_error_is_known_by_its_code() {
        assert!(in_use(BUSY));
        assert!(in_use("hresult 0x800700aa"));
        assert!(!in_use(
            "failed to create webview: WebView2 error: HRESULT(0x80070005)"
        ));
    }

    #[test]
    fn a_busy_data_folder_is_tried_again_until_it_is_free() {
        let mut left = 3;
        let mut waits = Vec::new();
        let got = retry(
            TRIES,
            STEP,
            |d| waits.push(d),
            || {
                if left > 0 {
                    left -= 1;
                    Err(BUSY)
                } else {
                    Ok("window")
                }
            },
        );
        assert_eq!(got, Ok("window"));
        assert_eq!(waits, vec![STEP; 3]);
    }

    #[test]
    fn it_gives_up_after_its_tries_with_the_last_error() {
        let mut calls = 0;
        let mut waits = 0;
        let got: Result<(), &str> = retry(
            5,
            STEP,
            |_| waits += 1,
            || {
                calls += 1;
                Err(BUSY)
            },
        );
        assert_eq!(got, Err(BUSY));
        assert_eq!((calls, waits), (5, 4));
    }

    #[test]
    fn another_error_is_not_tried_again() {
        let mut calls = 0;
        let got: Result<(), &str> = retry(
            TRIES,
            STEP,
            |_| panic!("no wait"),
            || {
                calls += 1;
                Err("failed to create window")
            },
        );
        assert_eq!(got, Err("failed to create window"));
        assert_eq!(calls, 1);
    }

    #[test]
    fn the_wait_is_a_few_seconds() {
        let total = STEP * (TRIES - 1);
        assert!(
            total >= Duration::from_secs(5) && total <= Duration::from_secs(10),
            "{total:?}"
        );
    }
}
