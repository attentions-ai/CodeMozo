#import "Boat+Rigging.h"  // => import DavitKit/Boat+Rigging.h

@implementation Boat (Rigging)

- (void)rig {
    self.seats = self.seats + 1;  // => field DavitKit/Boat.h::Boat.seats
}

@end
