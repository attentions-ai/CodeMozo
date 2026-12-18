#import "Capstan.h"  // => import native/Capstan.h

static int clamp(int turns) { return turns < 0 ? 0 : turns; }

@implementation Capstan

- (int)wind:(int)turns {
    return clamp(turns) + [self rest:turns];  // => call ::clamp; call ::Capstan.rest
}

- (int)rest:(int)n {
    return n;
}

@end
