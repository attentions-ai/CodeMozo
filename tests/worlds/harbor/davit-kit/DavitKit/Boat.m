#import "Boat.h"  // => import DavitKit/Boat.h

@implementation Boat {
    NSInteger _aboard;
}

- (instancetype)initWithName:(NSString *)name seats:(NSInteger)seats {
    self = [super init];
    if (self) {
        _name = [name copy];
        _seats = seats;
        _aboard = 0;  // => field ::Boat._aboard
    }
    return self;
}

- (BOOL)isFull {
    return _aboard >= self.seats;  // => field ::Boat._aboard; field DavitKit/Boat.h::Boat.seats
}

@end
