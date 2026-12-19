#import "Davit.h"  // => import DavitKit/Davit.h
#import "Feet.h"  // => import DavitKit/Feet.h

NSString *const DVTDavitDidLower = @"DVTDavitDidLower";

static NSInteger clamp(NSInteger feet) {
    return feet > DVT_MAX_FEET ? DVT_MAX_FEET : feet;  // => ref DavitKit/Davit.h::DVT_MAX_FEET
}

@interface Davit () {
    id <Lowering> __strong _helper;  // => ref DavitKit/Lowering.h::Lowering
    Boat *_spare;  // => ref DavitKit/Boat.h::Boat
}
@property (nonatomic) NSInteger turns;
@end

@implementation Davit

- (instancetype)initWithBoat:(Boat *)boat {  // => ref DavitKit/Boat.h::Boat
    self = [super init];
    if (self) {
        _boat = boat;
        lifeboat = boat;  // => field DavitKit/Davit.h::Davit.lifeboat
        _spare = [[Boat alloc] initWithOldName:@"skiff"];  // => field ::Davit._spare; call DavitKit/Boat.h::Boat; call DavitKit/Boat.m::Boat.initWithOldName:
        self.state = DVTStateUp;  // => field DavitKit/Davit.h::Davit.state; ref DavitKit/Davit.h::DVTStateUp
    }
    return self;
}

+ (instancetype)davitWithBoat:(Boat *)boat {  // => ref DavitKit/Boat.h::Boat
    return [[self alloc] initWithBoat:boat];  // => call DavitKit/Davit.h::Davit; call ::Davit.initWithBoat:
}

- (void)lower:(NSInteger)feet {  // => overrides DavitKit/Lowering.h::Lowering.lower:
    [self lower:feet by:1];  // => call ::Davit.lower:by:
}

- (void)lower:(NSInteger)feet by:(NSInteger)step {
    self.turns += DVTTurns(clamp(feet), step);  // => field ::Davit.turns; call DavitKit/Feet.m::DVTTurns; call ::clamp
    self.state = DVTStateDown;  // => field DavitKit/Davit.h::Davit.state; ref DavitKit/Davit.h::DVTStateDown
    [[NSNotificationCenter defaultCenter] postNotificationName:DVTDavitDidLower object:self];  // => ref ::DVTDavitDidLower
}

- (Boat *)lifeboat {  // => ref DavitKit/Boat.h::Boat
    return lifeboat;  // => field DavitKit/Davit.h::Davit.lifeboat
}

- (NSInteger)feet {
    return self.turns * 2;  // => field ::Davit.turns
}

- (void)swingLater {
    // The object that a block keeps without holding it
    __weak typeof(self) weakSelf = self;
    dispatch_async(dispatch_get_main_queue(), ^{
        [weakSelf lower:1];  // => call ::Davit.lower:
        __strong __typeof__(weakSelf) strongSelf = weakSelf;
        [strongSelf lower:2];  // => call ::Davit.lower:
    });
}

- (void)swing:(void (^)(Boat *boat))then {
    if (![self.boat isFull]) {  // => field DavitKit/Davit.h::Davit.boat; call DavitKit/Boat.m::Boat.isFull
        then(self.boat);  // => field DavitKit/Davit.h::Davit.boat
    }
}

- (void)check {
    [_spare isFull];  // => field ::Davit._spare; call DavitKit/Boat.m::Boat.isFull
    _spare = nil;  // => field ::Davit._spare
    [_helper lower:1];  // => field ::Davit._helper; call DavitKit/Lowering.h::Lowering.lower:
}

- (void)stand:(DVTState)state {  // => ref DavitKit/Davit.h::DVTState
    switch (state) {
        case DVTStateUp:  // => ref DavitKit/Davit.h::DVTStateUp
            [self lower:1];  // => call ::Davit.lower:
            break;
        case DVTStateDown:  // => ref DavitKit/Davit.h::DVTStateDown
            [self lower:2 by:1];  // => call ::Davit.lower:by:
            break;
    }
    [self.boat isFull];  // => field DavitKit/Davit.h::Davit.boat; call DavitKit/Boat.m::Boat.isFull
}

// The first line of the method is written for each system, before one body.
#if TARGET_OS_IPHONE
- (void)hoist:(NSInteger)feet
#else
- (void)hoist:(long)feet
#endif
{
#if DVT_SAFE
    if (feet > 0) {
#endif
        [self lower:feet];  // => call ::Davit.lower:
#if DVT_SAFE
    }
#endif
}

#ifdef DVT_STOWING
- (void)stow {
    [self lower:0];  // => call ::Davit.lower:
}
#else
- (void)stowOnDeck:(Boat *)boat {  // => ref DavitKit/Boat.h::Boat
    [boat isFull];  // => call DavitKit/Boat.m::Boat.isFull
}
#endif

@end
