const std = @import("std");

extern "c" fn read(fd: c_int, data: [*]u8, len: usize) isize;
extern "c" fn write(fd: c_int, data: [*]const u8, len: usize) isize;

fn matches(line: []const u8, pattern: []const u8) bool {
    if (pattern.len > line.len) return false;
    var start: usize = 0;
    while (start <= line.len - pattern.len) : (start += 1) {
        var i: usize = 0;
        while (i < pattern.len and line[start + i] == pattern[i]) : (i += 1) {}
        if (i == pattern.len) return true;
    }
    return false;
}

fn report(line: []const u8, pattern: []const u8) !bool {
    if (!matches(line, pattern)) return false;
    if (write(1, line.ptr, line.len) != line.len or write(1, "\n", 1) != 1) return error.Write;
    return true;
}

fn search(pattern: []const u8) !bool {
    const alloc = std.heap.c_allocator;
    var pending: std.ArrayList(u8) = .empty;
    defer pending.deinit(alloc);
    var chunk: [8192]u8 = undefined;
    var found = false;
    while (true) {
        const n = read(0, &chunk, chunk.len);
        if (n < 0) return error.Read;
        if (n == 0) break;
        const bytes = chunk[0..@intCast(n)];
        var start: usize = 0;
        for (bytes, 0..) |byte, end| {
            if (byte != '\n') continue;
            const part = bytes[start..end];
            const line = if (pending.items.len == 0) part else blk: {
                try pending.appendSlice(alloc, part);
                break :blk pending.items;
            };
            if (try report(line, pattern)) found = true;
            pending.clearRetainingCapacity();
            start = end + 1;
        }
        try pending.appendSlice(alloc, bytes[start..]);
    }
    if (pending.items.len > 0 and try report(pending.items, pattern)) found = true;
    return found;
}

pub export fn main(argc: c_int, argv: [*][*:0]const u8) c_int {
    if (argc != 2) return 2;
    const pattern = std.mem.span(argv[1]);
    if (pattern.len == 0 or matches(pattern, "\n")) return 2;
    return if (search(pattern) catch return 2) 0 else 1;
}
