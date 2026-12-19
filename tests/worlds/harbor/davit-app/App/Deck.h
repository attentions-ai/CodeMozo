#import <Foundation/Foundation.h>
#import <DavitKit/DavitKit.h>  // => import davit-kit:DavitKit/DavitKit.h

@interface Deck : NSObject
@property (nonatomic, strong) NSArray<Davit *> *davits;  // => ref davit-kit:DavitKit/Davit.h::Davit
@property (nonatomic, strong) NSMutableArray<Boat *> *boats;  // => ref davit-kit:DavitKit/Boat.h::Boat
- (void)launch;
@end
