#import "LifeboatDavit.h"  // => import App/LifeboatDavit.h

@implementation LifeboatDavit

- (void)lower:(NSInteger)feet {  // => overrides davit-kit:DavitKit/Davit.m::Davit.lower:
    [super lower:feet];  // => call davit-kit:DavitKit/Davit.m::Davit.lower:
    [self.spare lower:feet];  // => field App/LifeboatDavit.h::LifeboatDavit.spare; call davit-kit:DavitKit/Lowering.h::Lowering.lower:
    [self.boat rig];  // => field davit-kit:DavitKit/Davit.h::Davit.boat; call davit-kit:DavitKit/Boat+Rigging.m::Boat.rig
}

- (void)drop:(id)thing {
    [thing lower:2];  // ??
}

@end
