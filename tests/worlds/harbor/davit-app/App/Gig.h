#import <DavitKit/DavitKit.h>  // => import davit-kit:DavitKit/DavitKit.h

@interface Gig : DVTBoat  // => ref davit-kit:DavitKit/Boat.h::DVTBoat; inherits davit-kit:DavitKit/Boat.h::Boat
- (void)tow:(DVTBoat *)other;  // => ref davit-kit:DavitKit/Boat.h::DVTBoat
@end
