const std = @import("std");
const testing = std.testing;
const Allocator = std.mem.Allocator;

fn validate(bytes: []const u8) !void {
    if (std.mem.indexOfScalar(u8, bytes, '\n') != null) return error.Newline;
}

fn build(alloc: Allocator, input: []const u8) ![]u8 {
    const buffer = try alloc.dupe(u8, input);
    errdefer alloc.free(buffer);
    try validate(buffer);
    return buffer;
}

const Buffer = struct {
    bytes: []u8,

    fn make(alloc: Allocator, input: []const u8) !Buffer {
        return .{ .bytes = try alloc.dupe(u8, input) };
    }

    fn free(self: Buffer, alloc: Allocator) void {
        alloc.free(self.bytes);
    }

    fn keepIfValid(self: Buffer, comptime check: anytype, comptime release: anytype, alloc: Allocator) !Buffer {
        check(self.bytes) catch |err| {
            release(self, alloc);
            return err;
        };
        return self;
    }
};

fn buildChained(alloc: Allocator, input: []const u8) ![]u8 {
    const buffer = try (try Buffer.make(alloc, input)).keepIfValid(validate, Buffer.free, alloc);
    return buffer.bytes;
}

test "failed allocation creates nothing to release" {
    inline for (.{ build, buildChained }) |create| {
        var tracker = testing.FailingAllocator.init(testing.allocator, .{ .fail_index = 0 });
        try testing.expectError(error.OutOfMemory, create(tracker.allocator(), "ark"));
        try testing.expectEqual(0, tracker.deallocations);
    }
}

test "propagated validation error releases the buffer once" {
    inline for (.{ build, buildChained }) |create| {
        var tracker = testing.FailingAllocator.init(testing.allocator, .{});
        try testing.expectError(error.Newline, create(tracker.allocator(), "ar\nk"));
        try testing.expectEqual(1, tracker.allocations);
        try testing.expectEqual(1, tracker.deallocations);
    }
}

test "success leaves the buffer for the caller" {
    inline for (.{ build, buildChained }) |create| {
        var tracker = testing.FailingAllocator.init(testing.allocator, .{});
        const alloc = tracker.allocator();
        const buffer = try create(alloc, "ark");
        try testing.expectEqual(0, tracker.deallocations);
        try testing.expectEqualStrings("ark", buffer);
        alloc.free(buffer);
        try testing.expectEqual(1, tracker.deallocations);
    }
}

fn reject(_: []const u8) error{Rejected}!void {
    return error.Rejected;
}

fn twoChecks(alloc: Allocator, input: []const u8) !Buffer {
    const buffer = try Buffer.make(alloc, input);
    errdefer buffer.free(alloc);
    try validate(buffer.bytes);
    try reject(buffer.bytes);
    return buffer;
}

fn twoChainedChecks(alloc: Allocator, input: []const u8) !Buffer {
    const buffer = try Buffer.make(alloc, input);
    const checked = try buffer.keepIfValid(validate, Buffer.free, alloc);
    return checked.keepIfValid(reject, Buffer.free, alloc);
}

test "failure after successful validation still frees once" {
    inline for (.{ twoChecks, twoChainedChecks }) |create| {
        var tracker = testing.FailingAllocator.init(testing.allocator, .{});
        try testing.expectError(error.Rejected, create(tracker.allocator(), "ark"));
        try testing.expectEqual(1, tracker.allocations);
        try testing.expectEqual(1, tracker.deallocations);
    }
}
