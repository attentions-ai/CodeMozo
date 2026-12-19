#import "Gig.h"  // => import App/Gig.h

@implementation Gig

- (void)tow:(DVTBoat *)other {  // => ref davit-kit:DavitKit/Boat.h::DVTBoat
    DVTBoat *spare = [[DVTBoat alloc] initWithName:@"spare" seats:2];  // => ref davit-kit:DavitKit/Boat.h::DVTBoat; call davit-kit:DavitKit/Boat.h::Boat; call davit-kit:DavitKit/Boat.m::Boat.initWithName:seats:
    [other rig];  // => call davit-kit:DavitKit/Boat+Rigging.m::Boat.rig
    [spare isFull];  // => call davit-kit:DavitKit/Boat.m::Boat.isFull
    [self isFull];  // => call davit-kit:DavitKit/Boat.m::Boat.isFull
}

@end
