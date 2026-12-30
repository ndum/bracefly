const std = @import("std");
const Allocator = std.mem.Allocator;

/// The metres above which a tide counts as high.
pub const limit: f64 = 3.5;
var count: usize = 0;

pub const Tide = struct {
    height: f64,
    name: []const u8 = "",

    const unit = "m";

    pub fn init(height: f64) Tide {
        return .{ .height = height };
    }

    pub fn isHigh(self: Tide) bool {
        return self.height > limit;
    }
};

const Kind = enum { high, low };

const Failure = error{ NoTide, TooLate };

pub const Value = union(enum) {
    whole: i64,
    text: []const u8,
};

fn highest(tides: []const Tide, allocator: Allocator) !?Tide {
    var found: ?Tide = null;
    for (tides) |tide| {
        const height = tide.height;
        if (found == null or height > found.?.height) found = tide;
    }
    return found;
}

pub fn main() !void {
    const tide = Tide.init(3.2);
    std.debug.print("{d}\n", .{tide.height});
}

test "a high tide" {
    const tide = Tide.init(4);
}
