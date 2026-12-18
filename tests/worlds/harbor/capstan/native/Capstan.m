#import "Capstan.h"  // => import native/Capstan.h

static int clamp(int turns) { return turns < 0 ? 0 : turns; }

@implementation Capstan

- (int)wind:(int)turns {
    return clamp(turns) + [self rest:turns];  // => call ::clamp; call ::Capstan.rest:
}

- (int)rest:(int)n {
    return n;
}

// A method is named by its whole selector: `rest:by:` is not `rest:`.
- (int)rest:(int)n by:(int)k {
    return [self rest:n] - k;  // => call ::Capstan.rest:
}

- (int)slack {
    return [self rest:1 by:2];  // => call ::Capstan.rest:by:
}

@end
