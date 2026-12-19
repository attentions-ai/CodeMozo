#import "Deck.h"  // => import App/Deck.h
#import "LifeboatDavit.h"  // => import App/LifeboatDavit.h
#include <stdlib.h>

@implementation Deck

- (void)launch {
    Boat *boat = [[Boat alloc] initWithName:@"gig" seats:4];  // => ref davit-kit:DavitKit/Boat.h::Boat; call davit-kit:DavitKit/Boat.h::Boat; call davit-kit:DavitKit/Boat.m::Boat.initWithName:seats:
    Davit *davit = [Davit davitWithBoat:boat];  // => ref davit-kit:DavitKit/Davit.h::Davit; call davit-kit:DavitKit/Davit.m::Davit.davitWithBoat:
    [davit lower:DVTTurns(2, 1)];  // => call davit-kit:DavitKit/Davit.m::Davit.lower:; call davit-kit:DavitKit/Feet.m::DVTTurns
    [davit.boat rig];  // => field davit-kit:DavitKit/Davit.h::Davit.boat; call davit-kit:DavitKit/Boat+Rigging.m::Boat.rig
    LifeboatDavit *spare = [LifeboatDavit new];  // => ref App/LifeboatDavit.h::LifeboatDavit; call App/LifeboatDavit.h::LifeboatDavit
    spare.spare = davit;  // => field App/LifeboatDavit.h::LifeboatDavit.spare
    [spare lower:3];  // => call App/LifeboatDavit.m::LifeboatDavit.lower:
    [spare swing:^(Boat *b) {  // => call davit-kit:DavitKit/Davit.m::Davit.swing:; ref davit-kit:DavitKit/Boat.h::Boat
        [self.boats addObject:b];  // => field App/Deck.h::Deck.boats
    }];
    // An init that gives back id gives back an object of its class.
    [[[Boat alloc] initWithOldName:@"skiff"] isFull];  // => call davit-kit:DavitKit/Boat.h::Boat; call davit-kit:DavitKit/Boat.m::Boat.initWithOldName:; call davit-kit:DavitKit/Boat.m::Boat.isFull
    __weak typeof(Davit) *weakDavit = davit;  // => ref davit-kit:DavitKit/Davit.h::Davit
    [spare swing:^(Boat *b) {  // => call davit-kit:DavitKit/Davit.m::Davit.swing:; ref davit-kit:DavitKit/Boat.h::Boat
        [weakDavit lower:3];  // => call davit-kit:DavitKit/Davit.m::Davit.lower:
    }];
    // A block that says what it gives back
    [spare swing:^void(Boat *b) {  // => call davit-kit:DavitKit/Davit.m::Davit.swing:; ref davit-kit:DavitKit/Boat.h::Boat
        [b rig];  // => call davit-kit:DavitKit/Boat+Rigging.m::Boat.rig
    }];
    for (Davit *d in self.davits) {  // => ref davit-kit:DavitKit/Davit.h::Davit; field App/Deck.h::Deck.davits
        NSLog(@"%ld", (long)d.feet);  // => field davit-kit:DavitKit/Davit.h::Davit.feet
    }
    NSLog(@"%@", self.boats.firstObject.name);  // => field App/Deck.h::Deck.boats; field davit-kit:DavitKit/Boat.h::Boat.name
    if (davit.state == DVTStateDown) {  // => field davit-kit:DavitKit/Davit.h::Davit.state; ref davit-kit:DavitKit/Davit.h::DVTStateDown
        [davit respondsToSelector:@selector(canLower)];
    }
    id<Lowering> any = davit;  // => ref davit-kit:DavitKit/Lowering.h::Lowering
    [any lower:1];  // => call davit-kit:DavitKit/Lowering.h::Lowering.lower:
    const char *depth = getenv("DAVIT_DEPTH");  // => setting .env::DAVIT_DEPTH
    NSString *home = NSProcessInfo.processInfo.environment[@"DAVIT_HOME"];  // => setting .env::DAVIT_HOME
}

@end
