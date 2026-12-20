//! The title's `Sleep`, passed to the host with the call's place in the
//! title noted for the frame's waits (`vice8_gpu::framewaits`): its
//! polls sleep where its render thread ends a frame and where one of its
//! pools has run out, and only the place tells those apart.
//!
//! The `VICE8_WAIT_SPIN_US` setting lets title-imported non-alertable
//! single-object waits poll briefly before blocking (`0` off by default,
//! up to `200` us). Ported from MrEikka/jaxe & VictoryX-dev/Revive#106
//! (GPL-3.0-or-later).
#![allow(non_snake_case)]

use std::hint::spin_loop;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    WaitForSingleObject as host_wait_for_single_object,
    WaitForSingleObjectEx as host_wait_for_single_object_ex,
};

use crate::{HleModule, hle_export, runtime};

/// `Sleep(ms)`: the return address is the place, and it is on the stack
/// only here, before any frame of ours.
#[unsafe(naked)]
extern "system" fn Sleep(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym sleep_from)
}

/// `Sleep(ms)` called from `caller`.
extern "system" fn sleep_from(ms: u32, caller: usize) {
    // An offset past the image's end is a caller above the title, and
    // reads as one.
    let place = runtime::main_image().and_then(|base| caller.checked_sub(base)).unwrap_or(0);
    // SAFETY: plain wait.
    vice8_gpu::framewaits::title_sleep(place, ms, || unsafe { windows_sys::Win32::System::Threading::Sleep(ms) });
}

/// Maximum spin window accepted from the environment.
const MAX_WAIT_SPIN_US: u32 = 200;

/// Adaptive exponential backoff cadence between zero-timeout kernel polls
/// (`4 -> 8 -> 16 -> 32 us`), capping contended waits at at most
/// [`WAIT_POLL_MAX_CALLS`] syscalls instead of hammering the kernel every 1 us.
const WAIT_POLL_INITIAL_US: u64 = 4;
const WAIT_POLL_MAX_US: u64 = 32;
const WAIT_POLL_MAX_CALLS: u32 = 5;

/// Opt-in by default (`0`); set `VICE8_WAIT_SPIN_US=<us>` (e.g. `50`) to enable.
fn default_wait_spin_us(_logical_threads: usize) -> u32 {
    0
}

/// Parse the spin window, falling back to `default_us` when unset and 0 on malformed values.
fn parse_wait_spin_us(raw: Option<&str>, default_us: u32) -> u32 {
    match raw {
        None => default_us.min(MAX_WAIT_SPIN_US),
        Some(value) if value.trim().is_empty() => default_us.min(MAX_WAIT_SPIN_US),
        Some(value) => value.trim().parse::<u32>().unwrap_or(0).min(MAX_WAIT_SPIN_US),
    }
}

/// The spin window is fixed at module initialization, before title imports are resolved.
fn wait_spin_us() -> u32 {
    static SPIN_US: OnceLock<u32> = OnceLock::new();
    *SPIN_US.get_or_init(|| {
        let raw = std::env::var("VICE8_WAIT_SPIN_US").ok();
        parse_wait_spin_us(raw.as_deref(), default_wait_spin_us(0))
    })
}

/// Poll a waitable object briefly with exponential backoff before making the
/// requested blocking wait.
#[inline]
fn wait_with_spin(timeout_ms: u32, spin_us: u32, mut wait: impl FnMut(u32) -> u32) -> u32 {
    if timeout_ms == 0 || spin_us == 0 {
        return wait(timeout_ms);
    }

    let deadline = Instant::now() + Duration::from_micros(u64::from(spin_us));
    let mut backoff_us = WAIT_POLL_INITIAL_US;
    for poll in 0..WAIT_POLL_MAX_CALLS {
        let result = wait(0);
        if result != WAIT_TIMEOUT {
            return result;
        }

        if poll + 1 >= WAIT_POLL_MAX_CALLS {
            break;
        }

        let now = Instant::now();
        if now >= deadline {
            break;
        }

        let next_poll = (now + Duration::from_micros(backoff_us)).min(deadline);
        backoff_us = (backoff_us * 2).min(WAIT_POLL_MAX_US);
        while Instant::now() < next_poll {
            spin_loop();
        }
        if Instant::now() >= deadline {
            break;
        }
    }

    wait(timeout_ms)
}

/// Alertable waits are passed straight through so APC delivery remains the host API's responsibility.
#[inline]
fn wait_ex_with_spin(
    timeout_ms: u32,
    spin_us: u32,
    alertable: i32,
    mut wait: impl FnMut(u32, i32) -> u32,
) -> u32 {
    if alertable != 0 {
        return wait(timeout_ms, alertable);
    }

    wait_with_spin(timeout_ms, spin_us, |timeout| wait(timeout, alertable))
}

extern "system" fn WaitForSingleObject(handle: HANDLE, timeout_ms: u32) -> u32 {
    wait_with_spin(timeout_ms, wait_spin_us(), |timeout| unsafe {
        host_wait_for_single_object(handle, timeout)
    })
}

extern "system" fn WaitForSingleObjectEx(handle: HANDLE, timeout_ms: u32, alertable: i32) -> u32 {
    wait_ex_with_spin(
        timeout_ms,
        wait_spin_us(),
        alertable,
        |timeout, alertable| unsafe { host_wait_for_single_object_ex(handle, timeout, alertable) },
    )
}

pub(crate) fn module() -> HleModule {
    let mut exports = vec![hle_export!(Sleep)];
    if wait_spin_us() != 0 {
        exports.push(hle_export!(WaitForSingleObject));
        exports.push(hle_export!(WaitForSingleObjectEx));
    }

    HleModule {
        name: "waits",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*"],
        exports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;

    #[test]
    fn spin_setting_is_opt_in_and_bounded() {
        assert_eq!(default_wait_spin_us(8), 0);
        assert_eq!(default_wait_spin_us(12), 0);
        assert_eq!(default_wait_spin_us(32), 0);

        assert_eq!(parse_wait_spin_us(None, 0), 0);
        assert_eq!(parse_wait_spin_us(None, 50), 50);
        assert_eq!(parse_wait_spin_us(Some(""), 50), 50);
        assert_eq!(parse_wait_spin_us(Some("0"), 50), 0);
        assert_eq!(parse_wait_spin_us(Some(" 50 "), 0), 50);
        assert_eq!(parse_wait_spin_us(Some("200"), 0), 200);
        assert_eq!(parse_wait_spin_us(Some("201"), 0), MAX_WAIT_SPIN_US);
        assert_eq!(parse_wait_spin_us(Some("not-a-number"), 50), 0);
    }

    #[test]
    fn signaled_poll_result_is_returned_without_a_second_wait() {
        let mut calls = Vec::new();
        let result = wait_with_spin(100, 50, |timeout| {
            calls.push(timeout);
            WAIT_OBJECT_0
        });
        assert_eq!(result, WAIT_OBJECT_0);
        assert_eq!(calls, [0]);
    }

    #[test]
    fn zero_timeout_is_not_extended_by_the_spin_window() {
        let mut calls = Vec::new();
        let result = wait_with_spin(0, 50, |timeout| {
            calls.push(timeout);
            WAIT_TIMEOUT
        });
        assert_eq!(result, WAIT_TIMEOUT);
        assert_eq!(calls, [0]);
    }

    #[test]
    fn alertable_waits_bypass_polling() {
        let mut calls = Vec::new();
        let result = wait_ex_with_spin(25, 50, 1, |timeout, alertable| {
            calls.push((timeout, alertable));
            WAIT_OBJECT_0
        });
        assert_eq!(result, WAIT_OBJECT_0);
        assert_eq!(calls, [(25, 1)]);
    }

    #[test]
    fn contended_wait_caps_kernel_polls_with_backoff() {
        let mut zero_polls = 0u32;
        let mut blocking_timeout = None;
        let result = wait_with_spin(100, 50, |timeout| {
            if timeout == 0 {
                zero_polls += 1;
                WAIT_TIMEOUT
            } else {
                blocking_timeout = Some(timeout);
                WAIT_OBJECT_0
            }
        });
        assert_eq!(result, WAIT_OBJECT_0);
        assert_eq!(blocking_timeout, Some(100));
        assert!(
            (1..=WAIT_POLL_MAX_CALLS).contains(&zero_polls),
            "expected 1..={WAIT_POLL_MAX_CALLS} polls, got {zero_polls}"
        );
    }
}
