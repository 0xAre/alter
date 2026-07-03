//! Platform-specific utilities.
//!
//! SEC-09: set nama proses visible di OS (mengurangi fingerprinting).
//! SEC-04: mlock secrets ke RAM agar tidak swap ke disk.
//!
//! Catatan per platform:
//! - Linux   : prctl(PR_SET_NAME) + mlock(2) + madvise(MADV_DONTDUMP=16).
//!             Kernel limit PR_SET_NAME = 15 karakter.
//! - macOS   : pthread_setname_np + mlock(2).
//! - Windows : SetConsoleTitleW + VirtualLock (butuh hak istimewa; gagal secara
//!             diam-diam bila tidak tersedia — graceful fallback).
//!
//! No-op di platform lain.

/// Set nama proses sesuai platform. Dipanggil sekali di awal `main()` sebelum
/// tokio runtime dibuat.
pub fn set_process_name(name: &str) {
    set_impl(name);
}

/// Kunci halaman memori ke RAM (mencegah swap ke disk).
///
/// SEC-04: dipanggil setelah secret berada di lokasi finalnya. MEM-2: kini
/// mengembalikan `true` bila berhasil, `false` bila gagal (mis. RLIMIT_MEMLOCK
/// terlampaui / tanpa privilege) — pemanggil dapat memberi tahu user bahwa
/// jaminan anti-swap berkurang, alih-alih rasa aman palsu.
///
/// Pada Linux juga memanggil `madvise(MADV_DONTDUMP)` agar halaman tak masuk core dump.
#[must_use]
pub fn try_mlock(ptr: *mut u8, len: usize) -> bool {
    mlock_impl(ptr, len)
}

/// MEM-2: nonaktifkan core dump proses agar secret di RAM tidak tertulis ke core
/// file saat crash. Unix: `setrlimit(RLIMIT_CORE, 0)`. No-op di Windows (crash
/// dump WER dikontrol kebijakan sistem, di luar jangkauan proses).
pub fn disable_core_dumps() {
    disable_core_dumps_impl();
}

// ─── Linux ────────────────────────────────────────────────────────────────────

#[cfg(target_os = "linux")]
fn set_impl(name: &str) {
    let n = name.len().min(15);
    let truncated = &name[..n];
    if let Ok(cname) = std::ffi::CString::new(truncated) {
        unsafe {
            libc::prctl(
                libc::PR_SET_NAME,
                cname.as_ptr() as libc::c_ulong,
                0usize,
                0usize,
                0usize,
            );
        }
    }
}

#[cfg(target_os = "linux")]
fn mlock_impl(ptr: *mut u8, len: usize) -> bool {
    unsafe {
        let ok = libc::mlock(ptr as *const _, len) == 0;
        let _ = libc::madvise(ptr as *mut _, len, libc::MADV_DONTDUMP);
        ok
    }
}

#[cfg(unix)]
fn disable_core_dumps_impl() {
    unsafe {
        let rl = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        let _ = libc::setrlimit(libc::RLIMIT_CORE, &rl);
    }
}

#[cfg(not(unix))]
fn disable_core_dumps_impl() {}

// ─── macOS ───────────────────────────────────────────────────────────────────

#[cfg(target_os = "macos")]
fn set_impl(name: &str) {
    let n = name.len().min(63);
    let truncated = &name[..n];
    if let Ok(cname) = std::ffi::CString::new(truncated) {
        unsafe {
            libc::pthread_setname_np(cname.as_ptr());
        }
    }
}

#[cfg(target_os = "macos")]
fn mlock_impl(ptr: *mut u8, len: usize) -> bool {
    unsafe { libc::mlock(ptr as *const _, len) == 0 }
}

// ─── Windows ─────────────────────────────────────────────────────────────────

#[cfg(windows)]
fn set_impl(name: &str) {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = std::ffi::OsStr::new(name)
        .encode_wide()
        .chain(std::iter::once(0u16))
        .collect();
    unsafe { SetConsoleTitleW(wide.as_ptr()); }
}

#[cfg(windows)]
fn mlock_impl(ptr: *mut u8, len: usize) -> bool {
    // VirtualLock mengunci ke working set; bisa gagal bila kuota working set
    // tak cukup. Kembalikan status agar user tahu bila anti-swap tidak aktif.
    unsafe { VirtualLock(ptr as *mut _, len) != 0 }
}

#[cfg(windows)]
extern "system" {
    fn SetConsoleTitleW(lpConsoleTitle: *const u16) -> i32;
    fn VirtualLock(lpAddress: *mut core::ffi::c_void, dwSize: usize) -> i32;
}

// ─── Fallback ────────────────────────────────────────────────────────────────

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn set_impl(_name: &str) {}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn mlock_impl(_ptr: *mut u8, _len: usize) -> bool { false }
