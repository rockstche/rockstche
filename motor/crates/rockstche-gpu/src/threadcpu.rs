//! Which threads take the processor's time (`ROCKSTCHE_THREAD_CPU=1`): with the
//! five-second frame line, the busiest threads of the process, each with its
//! share of one core and its milliseconds a frame. A thread without a name is
//! named by the module its start address lies in (the title's image, our
//! executable, a driver), with the offset.
//!
//! For finding what holds the frame rate when the card has time to spare.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetThreadTimes, OpenThread, THREAD_QUERY_INFORMATION, THREAD_QUERY_LIMITED_INFORMATION,
};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationThread(
        thread: *mut core::ffi::c_void,
        class: u32,
        info: *mut core::ffi::c_void,
        length: u32,
        returned: *mut u32,
    ) -> i32;
}

/// `ThreadQuerySetWin32StartAddress`.
const START_ADDRESS: u32 = 9;
/// Rows said each time.
const ROWS: usize = 12;

struct Last {
    at: Instant,
    cpu: HashMap<u32, u64>,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);

/// Whether the threads' line is asked for.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("ROCKSTCHE_THREAD_CPU").is_ok_and(|v| v.trim() == "1"))
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// Every thread of the process and its processor time so far (100 ns units).
fn sample() -> Vec<(u32, u64)> {
    let mut out = Vec::new();
    // SAFETY: a snapshot handle and thread handles opened and closed here;
    // the entry's size is set before the first call.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let me = GetCurrentProcessId();
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut ok = Thread32First(snap, &mut entry) != 0;
        while ok {
            if entry.th32OwnerProcessID == me {
                let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, entry.th32ThreadID);
                if !handle.is_null() {
                    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
                    let (mut c, mut e, mut k, mut u) = (zero, zero, zero, zero);
                    if GetThreadTimes(handle, &mut c, &mut e, &mut k, &mut u) != 0 {
                        out.push((entry.th32ThreadID, ticks(k) + ticks(u)));
                    }
                    CloseHandle(handle);
                }
            }
            ok = Thread32Next(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// The thread's name, else the module (and offset) its start address is in.
fn name_of(thread: u32) -> String {
    let name = crate::stall::name_of(thread);
    if !name.is_empty() {
        return name;
    }
    // SAFETY: a handle opened and closed here; buffers of the lengths given.
    unsafe {
        let handle = OpenThread(THREAD_QUERY_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return "?".to_owned();
        }
        let mut start: usize = 0;
        let got = NtQueryInformationThread(
            handle,
            START_ADDRESS,
            (&mut start as *mut usize).cast(),
            std::mem::size_of::<usize>() as u32,
            std::ptr::null_mut(),
        );
        CloseHandle(handle);
        if got < 0 || start == 0 {
            return "?".to_owned();
        }
        let mut module = std::ptr::null_mut();
        // FROM_ADDRESS (4) | UNCHANGED_REFCOUNT (2).
        if GetModuleHandleExW(6, start as *const u16, &mut module) == 0 || module.is_null() {
            return format!("{start:#x}");
        }
        let mut buf = [0u16; 260];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let path = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        let file = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_owned();
        format!("{file}+{:#x}", start - module as usize)
    }
}

/// Says the busiest threads since the last call; `frames` the frames begun
/// in that time.
pub(crate) fn report(fps: f64) {
    if !on() {
        return;
    }
    let now = Instant::now();
    let threads = sample();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = last.as_ref() {
        let secs = now.duration_since(l.at).as_secs_f64().max(1e-3);
        let mut rows: Vec<(u32, f64)> = threads
            .iter()
            .map(|(t, c)| (*t, c.saturating_sub(l.cpu.get(t).copied().unwrap_or(0)) as f64 / 1e4))
            .collect();
        let total: f64 = rows.iter().map(|r| r.1).sum();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        let fps = fps.max(0.1);
        let text = rows
            .iter()
            .take(ROWS)
            .filter(|r| r.1 > 0.0)
            .map(|(t, ms)| {
                format!("{} [{t}] {:.0}% {:.1} ms/frame", name_of(*t), ms / secs / 10.0, ms / secs / fps)
            })
            .collect::<Vec<_>>()
            .join("; ");
        tracing::info!(
            "threads' processor time: {} threads, {:.1} cores busy in all; busiest: {text}",
            threads.len(),
            total / secs / 1000.0
        );
    }
    *last = Some(Last { at: now, cpu: threads.into_iter().collect() });
}
