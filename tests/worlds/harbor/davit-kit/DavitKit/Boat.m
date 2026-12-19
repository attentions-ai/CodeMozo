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

- (id)initWithOldName:(NSString *)name {
    return [self initWithName:name seats:1];  // => call ::Boat.initWithName:seats:
}

- (BOOL)isFull {
    return _aboard >= self.seats;  // => field ::Boat._aboard; field DavitKit/Boat.h::Boat.seats
}

@end
