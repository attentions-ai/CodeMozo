#import "LifeboatDavit.h"  // => import App/LifeboatDavit.h

@implementation LifeboatDavit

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

- (void)drop:(id)thing {
    [thing lower:2];  // ??
}

@end
