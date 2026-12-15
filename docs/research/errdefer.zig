const std = @import("std");
const testing = std.testing;

fn validate(bytes: []const u8) !void {
    if (std.mem.indexOfScalar(u8, bytes, '\n') != null) return error.Newline;
}

fn build(alloc: std.mem.Allocator, input: []const u8) ![]u8 {
    const buffer = try alloc.dupe(u8, input);
    errdefer alloc.free(buffer);
    try validate(buffer);
    return buffer;
}

test "failed allocation creates nothing to release" {
    var tracker = testing.FailingAllocator.init(testing.allocator, .{ .fail_index = 0 });
    try testing.expectError(error.OutOfMemory, build(tracker.allocator(), "ark"));
    try testing.expectEqual(0, tracker.deallocations);
}

test "propagated validation error releases the buffer once" {
    var tracker = testing.FailingAllocator.init(testing.allocator, .{});
    try testing.expectError(error.Newline, build(tracker.allocator(), "ar\nk"));
    try testing.expectEqual(1, tracker.allocations);
    try testing.expectEqual(1, tracker.deallocations);
}

test "success leaves the buffer for the caller" {
    var tracker = testing.FailingAllocator.init(testing.allocator, .{});
    const alloc = tracker.allocator();
    const buffer = try build(alloc, "ark");
    try testing.expectEqual(0, tracker.deallocations);
    try testing.expectEqualStrings("ark", buffer);
    alloc.free(buffer);
    try testing.expectEqual(1, tracker.deallocations);
}
