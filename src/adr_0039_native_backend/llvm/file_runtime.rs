use core::ffi::{c_char, c_int};
use core::mem::MaybeUninit;

#[repr(C)]
pub struct Bytes {
    data: *mut u8,
    len: usize,
}

#[repr(C)]
struct DarwinStat {
    dev: i32,
    mode: u16,
    links: u16,
    // Darwin arm64 struct stat occupies 144 bytes. Only st_mode is read.
    remaining_fields: [u64; 17],
}

#[repr(C)]
struct PlatformVersion {
    platform: u32,
    version: u32,
}

unsafe extern "C" {
    fn _availability_version_check(count: u32, versions: *const PlatformVersion) -> bool;
    fn getenv(key: *const c_char) -> *const c_char;
    fn strncmp(a: *const c_char, b: *const c_char, count: usize) -> c_int;
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn openat(dir: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
    fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
    fn fstat(fd: c_int, stat: *mut DarwinStat) -> c_int;
    fn read(fd: c_int, data: *mut u8, len: usize) -> isize;
    fn pread(fd: c_int, data: *mut u8, len: usize, offset: i64) -> isize;
    fn write(fd: c_int, data: *const u8, len: usize) -> isize;
    fn fsync(fd: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn __error() -> *mut c_int;
}

const O_RDONLY: i32 = 0;
const O_WRONLY: i32 = 1;
const O_ACCMODE: i32 = 3;
const O_NONBLOCK: i32 = 4;
const O_APPEND: i32 = 8;
const O_NOFOLLOW: i32 = 0x100;
const O_RESOLVE_BENEATH: i32 = 0x1000;
const O_DIRECTORY: i32 = 0x0010_0000;
const O_CLOEXEC: i32 = 0x0100_0000;
const O_NOFOLLOW_ANY: i32 = 0x2000_0000;
const F_GETFL: i32 = 3;
const PATH_MAX: usize = 1024;
const S_IFMT: u16 = 0o170000;
const S_IFREG: u16 = 0o100000;

const EPERM: i32 = 1;
const ENOENT: i32 = 2;
const EINTR: i32 = 4;
const EBADF: i32 = 9;
const EACCES: i32 = 13;
const EXDEV: i32 = 18;
const ENOTDIR: i32 = 20;
const EISDIR: i32 = 21;
const EINVAL: i32 = 22;
const ENFILE: i32 = 23;
const EMFILE: i32 = 24;
const ENOSPC: i32 = 28;
const EAGAIN: i32 = 35;
const ENOTSUP: i32 = 45;
const ELOOP: i32 = 62;
const ENAMETOOLONG: i32 = 63;
const EDQUOT: i32 = 69;
const ENOSYS: i32 = 78;
const EOPNOTSUPP: i32 = 102;

fn errno() -> i32 {
    unsafe { *__error() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_directory(out: *mut i64, key: *const c_char) {
    let macos_27 = PlatformVersion {
        platform: 1,
        version: 27 << 16,
    };
    unsafe {
        let grant = getenv(key);
        *out = if grant.is_null()
            || strncmp(grant, c"managed:".as_ptr(), 8) != 0
            || *grant.add(8) == 0
            || !_availability_version_check(1, &macos_27)
        {
            -1
        } else {
            open(
                grant.add(8),
                O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW,
            ) as i64
        };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_close_directory(out: *mut i64, dir: &i64) {
    unsafe { *out = close(*dir as i32) as i64 }
}

// Variant order follows the native declarations in adr_0071_host_environments/files.alu.
enum OpenError {
    Denied,
    Missing,
    NotDirectory,
    NameTooLong,
    InvalidGrant,
    Retry,
    Unsupported,
    HandleLimit,
    Io,
    BindingError,
    InvalidGrantCloseFailed,
    InvalidGrantCloseUncertain,
}

fn lookup_error(code: i32) -> OpenError {
    match code {
        EACCES | EPERM | ELOOP | EXDEV => OpenError::Denied,
        ENOENT => OpenError::Missing,
        ENOTDIR => OpenError::NotDirectory,
        ENAMETOOLONG => OpenError::NameTooLong,
        EISDIR => OpenError::InvalidGrant,
        EAGAIN => OpenError::Retry,
        EMFILE | ENFILE => OpenError::HandleLimit,
        ENOSYS | ENOTSUP => OpenError::Unsupported,
        EINVAL => OpenError::BindingError,
        _ => OpenError::Io,
    }
}

fn open_regular(dir: i32, name: &Bytes, access: i32) -> Result<i32, OpenError> {
    if name.len >= PATH_MAX {
        return Err(OpenError::NameTooLong);
    }
    if name.len == 0 {
        return Err(OpenError::Denied);
    }
    let bytes = unsafe { core::slice::from_raw_parts(name.data, name.len) };
    for (i, part) in bytes.split(|&b| b == b'/').enumerate() {
        if part.is_empty()
            || part.iter().any(|&byte| byte == 0)
            || part == b"."
            || part == b".."
            || (access != O_RDONLY && (i > 1 || part.starts_with(b".")))
        {
            return Err(OpenError::Denied);
        }
    }
    let mut path = [0u8; PATH_MAX];
    path[..bytes.len()].copy_from_slice(bytes);
    let flags = access | O_NONBLOCK | O_CLOEXEC | O_RESOLVE_BENEATH | O_NOFOLLOW_ANY;
    let fd = unsafe { openat(dir, path.as_ptr().cast(), flags) };
    if fd < 0 {
        return Err(lookup_error(errno()));
    }
    let mode = unsafe { fcntl(fd, F_GETFL) };
    let mut stat = MaybeUninit::<DarwinStat>::uninit();
    if mode >= 0
        && mode & (O_ACCMODE | O_APPEND) == access
        && unsafe { fstat(fd, stat.as_mut_ptr()) == 0 && (*stat.as_ptr()).mode & S_IFMT == S_IFREG }
    {
        return Ok(fd);
    }
    Err(if unsafe { close(fd) } == 0 {
        OpenError::InvalidGrant
    } else if errno() == EINTR {
        OpenError::InvalidGrantCloseUncertain
    } else {
        OpenError::InvalidGrantCloseFailed
    })
}

fn open_file(out: &mut [u64; 2], dir: i64, path: &Bytes, access: i32) {
    match open_regular(dir as i32, path, access) {
        Ok(fd) => *out = [0, fd as u64],
        Err(error) => out[1] = error as u64,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn alu_open_read(out: &mut [u64; 2], dir: &i64, path: &Bytes) {
    open_file(out, *dir, path, O_RDONLY);
}

#[unsafe(no_mangle)]
pub extern "C" fn alu_open_append(out: &mut [u64; 2], dir: &i64, path: &Bytes) {
    open_file(out, *dir, path, O_WRONLY | O_APPEND);
}

#[unsafe(no_mangle)]
pub extern "C" fn alu_close_file(out: &mut [u64; 2], file: &i64) {
    if unsafe { close(*file as i32) } == 0 {
        *out = [0, 0];
    } else {
        out[1] = u64::from(errno() == EINTR);
    }
}

enum SyncError {
    NoSpace = 1,
    Quota,
    Denied,
    Interrupted,
    Unsupported,
    BindingError,
    Io,
}

#[unsafe(no_mangle)]
pub extern "C" fn alu_sync_file(out: &mut [u64; 2], file: &i64) {
    if unsafe { fsync(*file as i32) } == 0 {
        *out = [0, 0];
    } else {
        out[1] = match errno() {
            ENOSPC => SyncError::NoSpace,
            EDQUOT => SyncError::Quota,
            EACCES | EPERM => SyncError::Denied,
            EINTR => SyncError::Interrupted,
            ENOSYS | EINVAL | ENOTSUP | EOPNOTSUPP => SyncError::Unsupported,
            EBADF => SyncError::BindingError,
            _ => SyncError::Io,
        } as u64;
    }
}

const READ_ERROR: u64 = 1 << 16;
const WRITE_ERROR: u64 = 2 << 16;
const OVERFLOW: u64 = 5 << 16;
const IO_BINDING: u64 = u64::MAX - 1;
const IO_ZERO: u64 = u64::MAX - 2;

fn transfer(len: usize, error: u64, mut request: impl FnMut() -> isize) -> [u64; 2] {
    if len == 0 {
        return [0, 0];
    }
    loop {
        let n = request();
        if n < 0 {
            let code = errno();
            if code == EINTR {
                continue;
            }
            return [error, code as u64];
        }
        if n as usize > len {
            return [error, IO_BINDING];
        }
        if n == 0 && error == WRITE_ERROR {
            return [error, IO_ZERO];
        }
        return [0, n as u64];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_file_read(out: *mut [u64; 2], file: &i64, dest: &Bytes) {
    unsafe {
        *out = transfer(dest.len, READ_ERROR, || {
            read(*file as i32, dest.data, dest.len)
        })
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_file_read_at(
    out: *mut [u64; 2],
    file: &i64,
    offset: &u64,
    dest: &Bytes,
) {
    let result = if *offset > i64::MAX as u64 {
        [OVERFLOW, 0]
    } else {
        transfer(dest.len, READ_ERROR, || unsafe {
            pread(*file as i32, dest.data, dest.len, *offset as i64)
        })
    };
    unsafe { *out = result };
}

fn append_some(fd: i32, data: *const u8, len: usize) -> [u64; 2] {
    transfer(len, WRITE_ERROR, || unsafe { write(fd, data, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_file_append_some(out: *mut [u64; 2], file: &i64, src: &Bytes) {
    unsafe { *out = append_some(*file as i32, src.data, src.len) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_file_append(out: *mut [u64; 2], file: &i64, src: &Bytes) {
    let mut data = src.data;
    let mut len = src.len;
    while len != 0 {
        let result = append_some(*file as i32, data, len);
        if result[0] != 0 {
            unsafe { *out = result };
            return;
        }
        let written = result[1] as usize;
        data = unsafe { data.add(written) };
        len -= written;
    }
    unsafe { *out = [0, 0] };
}
