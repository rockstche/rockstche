//! Keeps the title going when one of its scripts uses a reference to nothing.
//!
//! The title's script interpreter does not check references: a script that
//! reads a field of an object it was given none of faults, and the whole
//! process ends. Seen when a car is asked for on the phone in the game: the
//! instruction at `+0x3de8e27` (a byte field, `movzx ecx, [rcx+rdx+8]` with
//! `rcx` 0), twice at the same place of the same script.
//!
//! Such an access, in the interpreter's own code and to the first 64 KB
//! (never mapped), does here what it would on an empty object: a read gives
//! 0, a write is dropped. Anything else crashes as before. The first ones are
//! written to the crash log with the script's code and operands around them,
//! to name what gave the script nothing. `ROCKSTCHE_SCRIPT_GUARD=0` turns it off,
//! as it does [`crate::script_guard`]'s, which answer their own places first.
//! No mod has a part in it: the fault is the same with none loaded.

use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD, ReadProcessMemory};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// The interpreter's function in the title's image.
const INTERPRETER: std::ops::Range<u64> = 0x3de_2540..0x3de_9bbe;
/// The field read it was seen at, and its code there: another build of the
/// title has other code, and is left alone.
const SEEN_AT: u64 = 0x3de_8e1a;
const SEEN: [u8; 18] = [
    0x49, 0x8b, 0x45, 0x00, 0x0f, 0xb7, 0x54, 0x24, 0x30, 0x48, 0x8b, 0x48, 0xf8, 0x0f, 0xb6, 0x4c, 0x11, 0x08,
];
/// Windows maps nothing below this.
const NOTHING_BELOW: usize = 0x1_0000;
/// Reported to the crash log, at most.
const REPORTS: u32 = 12;

static PASSED: AtomicU32 = AtomicU32::new(0);

/// Copies what of `to` can be read at `at`; whether all of it was.
fn read(at: u64, to: &mut [u8]) -> bool {
    let mut n = 0;
    // SAFETY: this process's own memory, copied by Windows, which refuses an address that is not mapped.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, to.as_mut_ptr().cast(), to.len(), &mut n) };
    ok != 0 && n == to.len()
}

/// The image `rip` is in, when `rip` is in the interpreter of the title's known build.
fn title_base(rip: u64) -> Option<u64> {
    let mut module: HMODULE = std::ptr::null_mut();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: only asks which module the address belongs to.
    if unsafe { GetModuleHandleExW(flags, rip as *const u16, &mut module) } == 0 {
        return None;
    }
    let base = module as u64;
    if !INTERPRETER.contains(&rip.wrapping_sub(base)) {
        return None;
    }
    let mut code = [0; SEEN.len()];
    (read(base + SEEN_AT, &mut code) && code == SEEN).then_some(base)
}

/// Does the load or store at `ctx.Rip` (its bytes `code`) as on an empty
/// object, and steps over it. False, `ctx` unchanged, for any other instruction.
fn step_over(ctx: &mut CONTEXT, code: &[u8], writing: bool) -> bool {
    let i = Decoder::with_ip(64, code, ctx.Rip, DecoderOptions::NONE).decode();
    if i.is_invalid() || i.op_count() != 2 {
        return false;
    }
    let plain = matches!(
        i.mnemonic(),
        Mnemonic::Mov | Mnemonic::Movzx | Mnemonic::Movsx | Mnemonic::Movsxd | Mnemonic::Vmovss | Mnemonic::Vmovsd
            | Mnemonic::Vmovq | Mnemonic::Vmovd | Mnemonic::Vmovups | Mnemonic::Vmovaps
    );
    if !plain {
        return false;
    }
    if writing {
        if i.op0_kind() != OpKind::Memory {
            return false;
        }
    } else {
        if i.op1_kind() != OpKind::Memory || i.op0_kind() != OpKind::Register {
            return false;
        }
        let to = i.op0_register();
        if to.is_gpr32() || to.is_gpr64() {
            *crate::crash::gpr(ctx, to.number() as u8) = 0;
        } else if to.is_xmm() {
            // SAFETY: the context has the thread's floating-point state, as the system saves it for an exception.
            let xmm = unsafe { &mut ctx.Anonymous.FltSave.XmmRegisters[to.number()] };
            (xmm.Low, xmm.High) = (0, 0);
        } else {
            // a part of a register, or a `ymm`: not what the interpreter loads fields with
            debug_assert_ne!(to, Register::None);
            return false;
        }
    }
    ctx.Rip = i.next_ip();
    true
}

/// `len` bytes at `at` as 64-bit words, `?` for what is not mapped.
fn words(at: u64, count: u64) -> String {
    let word = |n| {
        let mut w = [0; 8];
        if read(at.wrapping_add(n * 8), &mut w) { format!("{:x}", u64::from_le_bytes(w)) } else { "?".to_owned() }
    };
    (0..count).map(word).collect::<Vec<_>>().join(" ")
}

/// What the interpreter was at: its registers, the script's code around its
/// instruction (`rsi`), and the operands on top of the script's stack (`[r13]`).
fn describe(ctx: &CONTEXT, at: u64, writing: bool, address: usize) -> String {
    let code: String = (0..256u64)
        .map(|n| {
            let mut b = [0];
            if read(ctx.Rsi.wrapping_sub(192).wrapping_add(n), &mut b) { format!("{:02x}", b[0]) } else { "??".to_owned() }
        })
        .collect();
    let mut top = [0; 8];
    let stack = if read(ctx.R13, &mut top) { u64::from_le_bytes(top) } else { 0 };
    format!(
        "rockstche: a script used a reference to nothing, the title goes on (title+{at:#x}, {} {address:#x})\n  \
         rsi {:#x} r13 {:#x} rbp {:#x} rbx {:#x} rdx {:#x}\n  \
         script code from rsi-192: {code}\n  operands below {stack:#x}: {}\n  the interpreter's frame: {}\n",
        if writing { "write" } else { "read" },
        ctx.Rsi, ctx.R13, ctx.Rbp, ctx.Rbx, ctx.Rdx,
        words(stack.wrapping_sub(16 * 8), 18),
        words(ctx.Rbp, 24),
    )
}

/// Steps over the faulting access if it is a script's use of a reference to
/// nothing (see the module); `ctx` is then where the title goes on.
pub(crate) fn pass(record: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    let [kind, address, ..] = record.ExceptionInformation;
    if record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION
        || record.NumberParameters < 2
        || kind > 1
        || address >= NOTHING_BELOW
        || !*ON.get_or_init(|| std::env::var_os("ROCKSTCHE_SCRIPT_GUARD").is_none_or(|v| v != "0"))
    {
        return false;
    }
    let Some(base) = title_base(ctx.Rip) else { return false };
    let mut code = [0; 15];
    if !read(ctx.Rip, &mut code) {
        return false;
    }
    let (at, writing) = (ctx.Rip - base, kind == 1);
    let before = *ctx;
    if !step_over(ctx, &code, writing) {
        return false;
    }
    if PASSED.fetch_add(1, Relaxed) < REPORTS {
        crate::crash::log_event(&describe(&before, at, writing, address));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> CONTEXT {
        // SAFETY: plain data, all zeroes a valid value of it.
        let mut c: CONTEXT = unsafe { std::mem::zeroed() };
        c.Rip = 0x1000;
        c
    }

    #[test]
    fn the_field_read_of_the_phone_gives_nothing() {
        let mut c = context();
        (c.Rcx, c.Rdx) = (0, 0x115);
        // movzx ecx, byte [rcx+rdx+8]
        c.Rcx = 0xffff_ffff_0000_0000;
        assert!(step_over(&mut c, &SEEN[13..], false));
        assert_eq!((c.Rcx, c.Rdx, c.Rip), (0, 0x115, 0x1005));
    }

    #[test]
    fn a_vector_read_clears_its_register() {
        let mut c = context();
        // SAFETY: the context's own floating-point state.
        unsafe { c.Anonymous.FltSave.XmmRegisters[0].Low = 7 };
        // vmovups xmm0, [rcx-10h]
        assert!(step_over(&mut c, &[0xc5, 0xf8, 0x10, 0x41, 0xf0], false));
        // SAFETY: as above.
        assert_eq!(unsafe { c.Anonymous.FltSave.XmmRegisters[0].Low }, 0);
        assert_eq!(c.Rip, 0x1005);
    }

    #[test]
    fn a_write_is_dropped_and_changes_no_register() {
        let mut c = context();
        (c.Rax, c.Rdx) = (0, 0x55);
        // mov [rax+rcx+8], rdx
        let store = [0x48, 0x89, 0x54, 0x08, 0x08];
        assert!(step_over(&mut c, &store, true));
        assert_eq!((c.Rax, c.Rdx, c.Rip), (0, 0x55, 0x1005));
        // the same instruction said to read: not taken
        assert!(!step_over(&mut c, &store, false));
    }

    #[test]
    fn other_instructions_still_crash() {
        let mut c = context();
        // cmp dword [rcx], 0; add [rax], ecx; call [rax]
        for code in [&[0x83, 0x39, 0x00][..], &[0x01, 0x08], &[0xff, 0x10]] {
            assert!(!step_over(&mut c, code, false));
            assert!(!step_over(&mut c, code, true));
            assert_eq!(c.Rip, 0x1000);
        }
    }

    #[test]
    fn a_fault_outside_the_title_is_not_taken() {
        // SAFETY: plain data, all zeroes a valid value of it.
        let mut r: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        (r.ExceptionCode, r.NumberParameters) = (EXCEPTION_ACCESS_VIOLATION, 2);
        let mut c = context();
        c.Rip = a_fault_outside_the_title_is_not_taken as *const () as u64;
        assert!(!pass(&r, &mut c));
        r.ExceptionInformation[1] = 0x20_0000;
        assert!(!pass(&r, &mut c));
    }

    /// With the title's prepared image (`ROCKSTCHE_TITLE_IMAGE`, its path): the
    /// fault as it happened, at its own address, is passed; one past the
    /// interpreter, or at an address that could be an object, is not.
    #[test]
    #[ignore = "needs the title's image"]
    fn the_phone_fault_in_the_title_itself_is_passed() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};
        let path = std::env::var_os("ROCKSTCHE_TITLE_IMAGE").expect("ROCKSTCHE_TITLE_IMAGE");
        let path: Vec<u16> = path.encode_wide().chain([0]).collect();
        // SAFETY: maps the image; none of its code runs.
        let base = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) } as u64;
        assert_ne!(base, 0);
        // SAFETY: plain data, all zeroes a valid value of it.
        let mut r: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        (r.ExceptionCode, r.NumberParameters) = (EXCEPTION_ACCESS_VIOLATION, 2);
        r.ExceptionInformation[1] = 0x11d;
        let mut c = context();
        (c.Rip, c.Rcx, c.Rdx) = (base + 0x3de_8e27, 0, 0x115);
        assert!(pass(&r, &mut c));
        assert_eq!((c.Rip, c.Rcx), (base + 0x3de_8e2c, 0));
        // the load of two bytes further on, the same way
        (c.Rip, c.Rcx) = (base + 0x3de_9724, 0);
        assert!(pass(&r, &mut c));
        assert_eq!(c.Rip, base + 0x3de_9729);
        c.Rip = base + 0x3de_8e27;
        r.ExceptionInformation[1] = 0x1_0000_0000;
        assert!(!pass(&r, &mut c));
        r.ExceptionInformation[1] = 0x11d;
        c.Rip = base + 0x23c_f683;
        assert!(!pass(&r, &mut c));
    }
}
