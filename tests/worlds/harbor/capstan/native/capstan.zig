const std = @import("std");
const bar = @import("bar.zig");  // => import native/bar.zig

fn clamp(turns: i32) i32 {
    return if (turns < 0) 0 else turns;
}

pub const Capstan = struct {
    bars: i32,
    pub fn wind(self: Capstan, turns: i32) i32 {
        return clamp(turns) + self.rest(turns) + Capstan.size() + bar.push(1);  // => call ::clamp; call ::Capstan.rest; call ::Capstan.size; call native/bar.zig::push
    }
    fn rest(self: Capstan, n: i32) i32 {
        return n * self.bars;
    }
    fn size() i32 {
        return 4;
    }
};
