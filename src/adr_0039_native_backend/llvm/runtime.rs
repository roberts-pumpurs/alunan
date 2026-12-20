#![no_std]
#[cfg(target_os = "macos")]
mod file_runtime;

// The LLVM backend passes addresses of 64-bit slots, including scalar arguments.
// All views borrow their storage. Only a buffer with nonzero capacity owns data.
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

unsafe extern "C" {
    fn strlen(s: *const core::ffi::c_char) -> usize;
    // A fixed arena cannot introduce heap imports into the linked command.
    static alu_system_allocator: u64;
    fn malloc(size: usize) -> *mut u8;
    fn free(data: *mut u8);
    fn read(fd: i32, data: *mut u8, len: usize) -> isize;
    fn write(fd: i32, data: *const u8, len: usize) -> isize;
    #[cfg_attr(target_os = "linux", link_name = "__errno_location")]
    #[cfg_attr(target_vendor = "apple", link_name = "__error")]
    fn errno_location() -> *mut i32;
}

const OK: u64 = 0;
const READ_ERROR: u64 = 1;
const WRITE_ERROR: u64 = 2;
const OUT_OF_MEMORY: u64 = 3;
const FULL: u64 = 4;
const UTF8_INVALID: u64 = 8;
const UTF8_INCOMPLETE: u64 = 255;

unsafe fn scalar(out: *mut u64, error: u64, value: u64) {
    unsafe { out.cast::<[u64; 2]>().write([error << 16, value]) }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct View<T> {
    data: *mut T,
    len: usize,
}

type Bytes = View<u8>;

impl<T> View<T> {
    unsafe fn items(&self) -> &[T] {
        if self.len == 0 {
            &[]
        } else {
            unsafe { core::slice::from_raw_parts(self.data, self.len) }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_argument(out: *mut u64, argv: *mut u64, index: *mut u64) {
    unsafe {
        let args = argv.cast::<View<*mut u8>>().read();
        let data = *args.data.add(*index as usize);
        out.cast::<Bytes>().write(Bytes {
            data,
            len: strlen(data.cast()),
        });
    }
}

#[repr(C)]
struct Arena {
    base: *mut u8,
    size: usize,
    used: usize,
}

unsafe fn allocate(alloc: *mut u64, size: usize) -> *mut u8 {
    unsafe {
        let arena = *alloc.cast::<*mut Arena>();
        if arena.is_null() {
            return if alu_system_allocator != 0 {
                malloc(size)
            } else {
                ptr::null_mut()
            };
        }
        let pool = &mut *arena;
        if size > pool.size - pool.used {
            return ptr::null_mut();
        }
        let block = pool.base.add(pool.used);
        pool.used += size;
        block
    }
}

#[repr(C)]
struct Buffer {
    data: *mut u8,
    len: usize,
    capacity: usize,
}

impl Buffer {
    const EMPTY: Self = Self {
        data: ptr::dangling_mut(),
        len: 0,
        capacity: 0,
    };

    unsafe fn release(&self, alloc: *mut u64) {
        unsafe {
            if alu_system_allocator != 0 && self.capacity != 0 && *alloc == 0 {
                free(self.data);
            }
        }
    }

    // Length and capacity count elements. Only allocation and copying count bytes.
    unsafe fn append(
        &mut self,
        data: *const u8,
        count: usize,
        stride: usize,
        alloc: *mut u64,
    ) -> u64 {
        unsafe {
            if count > self.capacity - self.len {
                if alloc.is_null() {
                    return FULL;
                }
                let Some(len) = self.len.checked_add(count) else {
                    return OUT_OF_MEMORY;
                };
                let capacity = self.capacity.saturating_mul(2).max(len);
                let Some(size) = capacity.checked_mul(stride) else {
                    return OUT_OF_MEMORY;
                };
                let next = allocate(alloc, size);
                if next.is_null() {
                    return OUT_OF_MEMORY;
                }
                if self.len != 0 {
                    ptr::copy_nonoverlapping(self.data, next, self.len * stride);
                }
                self.release(alloc);
                self.data = next;
                self.capacity = capacity;
            }
            if count != 0 {
                ptr::copy_nonoverlapping(data, self.data.add(self.len * stride), count * stride);
                self.len += count;
            }
            OK
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_empty(buffer: *mut u64) {
    unsafe { buffer.cast::<Buffer>().write(Buffer::EMPTY) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_release(buffer: *mut u64, alloc: *mut u64) {
    unsafe {
        (*buffer.cast::<Buffer>()).release(alloc);
        alu_empty(buffer);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_append(
    result: *mut u64,
    buffer: *mut u64,
    bytes: *mut u64,
    alloc: *mut u64,
) {
    unsafe {
        let src = bytes.cast::<Bytes>().read();
        let error = (*buffer.cast::<Buffer>()).append(src.data, src.len, 1, alloc);
        scalar(result, error, 0);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_append_record(
    result: *mut u64,
    buffer: *mut u64,
    item: *mut u64,
    stride: *mut u64,
    alloc: *mut u64,
) {
    unsafe {
        let error = (*buffer.cast::<Buffer>()).append(item.cast(), 1, *stride as usize, alloc);
        scalar(result, error, 0);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_concat(result: *mut u64, parts: *mut u64, alloc: *mut u64) {
    unsafe {
        let parts = (*parts.cast::<View<Bytes>>()).items();
        let out = result.add(1).cast::<Buffer>();
        result
            .cast::<[u64; 4]>()
            .write([OUT_OF_MEMORY << 16, 0, 0, 0]);
        let mut total = 0usize;
        for part in parts {
            let Some(sum) = total.checked_add(part.len) else {
                return;
            };
            total = sum;
        }
        if total == 0 {
            out.write(Buffer::EMPTY);
        } else {
            let data = allocate(alloc, total);
            if data.is_null() {
                return;
            }
            let mut offset = 0;
            for part in parts {
                if part.len != 0 {
                    ptr::copy_nonoverlapping(part.data, data.add(offset), part.len);
                    offset += part.len;
                }
            }
            out.write(Buffer {
                data,
                len: total,
                capacity: total,
            });
        }
        *result = OK;
    }
}

const EINTR: i32 = 4;
const IO_ZERO: u64 = u64::MAX - 2;
const IO_BINDING: u64 = u64::MAX - 1;

static INVALID_INPUT: AtomicBool = AtomicBool::new(false);
static INVALID_OUTPUT: AtomicBool = AtomicBool::new(false);
static INVALID_DIAGNOSTICS: AtomicBool = AtomicBool::new(false);

fn transfer(len: usize, invalid: &AtomicBool, call: impl Fn(usize) -> isize) -> Result<usize, u64> {
    if len == 0 {
        return Ok(0);
    }
    if invalid.load(Ordering::SeqCst) {
        return Err(IO_BINDING);
    }
    #[cfg(target_os = "linux")]
    let len = len.min(0x7ffff000);
    loop {
        let n = call(len);
        if n < 0 {
            let error = unsafe { *errno_location() };
            if error == EINTR {
                continue;
            }
            return Err(error as u64);
        }
        if n as usize > len {
            invalid.store(true, Ordering::SeqCst);
            return Err(IO_BINDING);
        }
        return Ok(n as usize);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_read(result: *mut u64, _ctx: *mut u64, array: *mut u64) {
    unsafe {
        let dest = array.cast::<Bytes>().read();
        match transfer(dest.len, &INVALID_INPUT, |len| read(0, dest.data, len)) {
            Ok(n) => scalar(result, OK, n as u64),
            Err(error) => scalar(result, READ_ERROR, error),
        }
    }
}

unsafe fn output(result: *mut u64, fd: i32, invalid: &AtomicBool, bytes: *mut u64, line: bool) {
    unsafe {
        let mut src = bytes.cast::<Bytes>().read();
        loop {
            match transfer(src.len, invalid, |len| write(fd, src.data, len)) {
                Err(error) => return scalar(result, WRITE_ERROR, error),
                Ok(n) if !line => return scalar(result, OK, n as u64),
                Ok(n) if n == src.len => break,
                Ok(0) => return scalar(result, WRITE_ERROR, IO_ZERO),
                Ok(n) => {
                    src.data = src.data.add(n);
                    src.len -= n;
                }
            }
        }
        match transfer(1, invalid, |len| write(fd, b"\n".as_ptr(), len)) {
            Err(error) => scalar(result, WRITE_ERROR, error),
            Ok(0) => scalar(result, WRITE_ERROR, IO_ZERO),
            Ok(_) => scalar(result, OK, 0),
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_stdout_line(result: *mut u64, _ctx: *mut u64, bytes: *mut u64) {
    unsafe { output(result, 1, &INVALID_OUTPUT, bytes, true) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_stderr_line(result: *mut u64, _ctx: *mut u64, bytes: *mut u64) {
    unsafe { output(result, 2, &INVALID_DIAGNOSTICS, bytes, true) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_stdout_write(result: *mut u64, _ctx: *mut u64, bytes: *mut u64) {
    unsafe { output(result, 1, &INVALID_OUTPUT, bytes, false) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_stderr_write(result: *mut u64, _ctx: *mut u64, bytes: *mut u64) {
    unsafe { output(result, 2, &INVALID_DIAGNOSTICS, bytes, false) }
}

fn name_component(name: &[u8], pattern: &[u8]) -> bool {
    if name.is_empty() || name.starts_with(b".") || name.len() < pattern.len() {
        return false;
    }
    let mut parts = pattern.split(|&b| b == b'*');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(prefix), Some(suffix), None) => name.starts_with(prefix) && name.ends_with(suffix),
        (Some(literal), None, None) => name == literal,
        _ => false,
    }
}

fn matches_path(name: &[u8], pattern: &[u8]) -> bool {
    if name.iter().any(|&c| c == 0) {
        return false;
    }
    let mut names = name.split(|&b| b == b'/');
    if pattern == b"**" {
        return names.all(|part| !matches!(part, b"" | b"." | b".."));
    }
    let mut rules = pattern.split(|&b| b == b'/');
    for _ in 0..2 {
        match (names.next(), rules.next()) {
            (Some(part), Some(rule)) if name_component(part, rule) => {}
            (None, None) => return true,
            _ => return false,
        }
    }
    names.next().is_none() && rules.next().is_none()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_matches_path(out: *mut u64, name: *mut u64, pattern: *mut u64) {
    unsafe {
        *out = matches_path(
            (*name.cast::<Bytes>()).items(),
            (*pattern.cast::<Bytes>()).items(),
        ) as u64;
    }
}

// Check each available continuation before classifying a truncated sequence.
fn validate_utf8(bytes: &[u8]) -> Result<(), (u64, usize)> {
    let mut iter = bytes.iter().copied().enumerate();
    while let Some((start, lead)) = iter.next() {
        let (remaining, mut low, mut high) = match lead {
            0..=0x7f => continue,
            0xc2..=0xdf => (1, 0x80, 0xbf),
            0xe0 => (2, 0xa0, 0xbf),
            0xed => (2, 0x80, 0x9f),
            0xe1..=0xec | 0xee..=0xef => (2, 0x80, 0xbf),
            0xf0 => (3, 0x90, 0xbf),
            0xf4 => (3, 0x80, 0x8f),
            0xf1..=0xf3 => (3, 0x80, 0xbf),
            _ => return Err((UTF8_INVALID, start)),
        };
        for _ in 0..remaining {
            let Some((_, byte)) = iter.next() else {
                return Err((UTF8_INCOMPLETE, start));
            };
            if byte < low || byte > high {
                return Err((UTF8_INVALID, start));
            }
            low = 0x80;
            high = 0xbf;
        }
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_utf8(result: *mut u64, bytes: *mut u64) {
    unsafe {
        let src = bytes.cast::<Bytes>().read();
        match validate_utf8(src.items()) {
            Ok(()) => {
                *result = OK;
                result.add(1).cast::<Bytes>().write(src);
            }
            Err((error, offset)) => {
                scalar(result, error, offset as u64);
                *result.add(2) = 0;
            }
        }
    }
}

// Optional text has no header. Only None has a null address.
const NONE: Bytes = Bytes {
    data: ptr::null_mut(),
    len: 0,
};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_slice_text(
    result: *mut u64,
    text: *mut u64,
    start: *mut u64,
    end: *mut u64,
) {
    unsafe {
        let text = text.cast::<Bytes>().read();
        let start = *start as usize;
        let end = *end as usize;
        let boundary = |i| i == text.len || (*text.data.add(i) & 0xc0) != 0x80;
        let view = if start <= end && end <= text.len && boundary(start) && boundary(end) {
            Bytes {
                data: text.data.add(start),
                len: end - start,
            }
        } else {
            NONE
        };
        result.cast::<Bytes>().write(view);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_find_text(result: *mut u64, text: *mut u64, needle: *mut u64) {
    unsafe {
        let text = text.cast::<Bytes>().read();
        let needle = needle.cast::<Bytes>().read();
        let out = result.cast::<Bytes>();
        if needle.len == 0 {
            out.write(Bytes {
                data: text.data,
                len: 0,
            });
            return;
        }
        if let Some(found) = text
            .items()
            .windows(needle.len)
            .find(|window| *window == needle.items())
        {
            out.write(Bytes {
                data: found.as_ptr().cast_mut(),
                len: needle.len,
            });
        } else {
            out.write(NONE);
        }
    }
}

// Capture closed standard streams before a grant can reuse their descriptors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn alu_bind_stdio(out: *mut u64, mask: *const u64) {
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    unsafe {
        *out = 1;
        for (fd, flag) in [&INVALID_INPUT, &INVALID_OUTPUT, &INVALID_DIAGNOSTICS]
            .into_iter()
            .enumerate()
        {
            if *mask & (1 << fd) == 0 {
                continue;
            }
            while fcntl(fd as i32, 1) < 0 {
                match *errno_location() {
                    EINTR => continue,
                    9 => {
                        flag.store(true, Ordering::SeqCst);
                        break;
                    }
                    _ => return,
                }
            }
        }
        *out = 0;
    }
}
