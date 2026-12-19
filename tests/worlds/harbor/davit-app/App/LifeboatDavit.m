#import "LifeboatDavit.h"  // => import App/LifeboatDavit.h

@implementation LifeboatDavit
{
  #if __has_feature(objc_arc_weak)
    __weak Davit *partner;  // => ref davit-kit:DavitKit/Davit.h::Davit
  #else
    __unsafe_unretained Davit *partner;  // => ref davit-kit:DavitKit/Davit.h::Davit
  #endif
}

- (void)pairWith:(Davit *)davit {  // => ref davit-kit:DavitKit/Davit.h::Davit
    partner = davit;  // => field App/LifeboatDavit.m::LifeboatDavit.partner
    [partner lower:1];  // => field App/LifeboatDavit.m::LifeboatDavit.partner; call davit-kit:DavitKit/Davit.m::Davit.lower:
}

- (void)lower:(NSInteger)feet {  // => overrides davit-kit:DavitKit/Davit.m::Davit.lower:
    [super lower:feet];  // => call davit-kit:DavitKit/Davit.m::Davit.lower:
    [self.spare lower:feet];  // => field App/LifeboatDavit.h::LifeboatDavit.spare; call davit-kit:DavitKit/Lowering.h::Lowering.lower:
    [self.boat rig];  // => field davit-kit:DavitKit/Davit.h::Davit.boat; call davit-kit:DavitKit/Boat+Rigging.m::Boat.rig
}

- (void)launch {
    // A name alone is the instance variable, and never the method of the same name.
    [lifeboat isFull];  // => field davit-kit:DavitKit/Davit.h::Davit.lifeboat; call davit-kit:DavitKit/Boat.m::Boat.isFull
    [self->lifeboat isFull];  // => field davit-kit:DavitKit/Davit.h::Davit.lifeboat; call davit-kit:DavitKit/Boat.m::Boat.isFull
    [[self lifeboat] isFull];  // => call davit-kit:DavitKit/Davit.m::Davit.lifeboat; call davit-kit:DavitKit/Boat.m::Boat.isFull
}

// A class with a protocol has the methods of both.
- (void)lowerWith:(NSObject<Lowering> *)helper boat:(Boat<Lowering> *)boat {  // => ref davit-kit:DavitKit/Lowering.h::Lowering; ref davit-kit:DavitKit/Boat.h::Boat
    [helper lower:1];  // => call davit-kit:DavitKit/Lowering.h::Lowering.lower:
    [boat lower:2];  // => call davit-kit:DavitKit/Lowering.h::Lowering.lower:
    [boat isFull];  // => call davit-kit:DavitKit/Boat.m::Boat.isFull
}

- (void)drop:(id)thing {
    [thing lower:2];  // ??
}

@end
