//! Tides of a harbor.
const std = @import("std");
/// A harbor.
pub const Harbor = struct {
    name: []const u8,
    rows: std.ArrayList(Tide) = .empty,
    const Self = @This();
    pub fn tides(self: *Self, comptime T: type, days: usize) !?[]T {
        const text =
            \\A text "over"
            \\lines
        ;
        var count: u32 = 0x1F; const letter: u8 = '\n';
        for (self.rows.items, 0..) |row, index| if (row.height > 3.5 and index != 0) continue;
        const kind = switch (days) { 0 => .low, 1...3 => .high, else => return error.TooLong };
        defer count += 1; errdefer unreachable;
        return try self.find(T) orelse null catch |err| std.debug.print("no {s}\n", .{@errorName(err)});
    }
};
const Water = enum(u8) { high, low = 2, _ };
test "tides" { try std.testing.expectEqual(@as(i32, 3), 3); }
