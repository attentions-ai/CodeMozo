#import <Foundation/Foundation.h>
#import "Boat.h"  // => import DavitKit/Boat.h
#import "Lowering.h"  // => import DavitKit/Lowering.h

NS_ASSUME_NONNULL_BEGIN

#define DVT_MAX_FEET 40

typedef NS_ENUM(NSInteger, DVTState) {
    DVTStateUp,
    DVTStateDown,
};

FOUNDATION_EXPORT NSString *const DVTDavitDidLower;

@interface Davit : NSObject <Lowering> {  // => inherits DavitKit/Lowering.h::Lowering
    @protected
    Boat *lifeboat;  // => ref DavitKit/Boat.h::Boat
}

@property (nonatomic, strong) Boat *boat;  // => ref DavitKit/Boat.h::Boat
@property (nonatomic) DVTState state;  // => ref ::DVTState
@property (nonatomic, readonly) NSInteger feet;

- (instancetype)initWithBoat:(Boat *)boat NS_DESIGNATED_INITIALIZER;  // => ref DavitKit/Boat.h::Boat
+ (instancetype)davitWithBoat:(Boat *)boat;  // => ref DavitKit/Boat.h::Boat
- (void)lower:(NSInteger)feet by:(NSInteger)step;
- (void)swing:(void (^)(Boat *boat))then;
- (Boat *)lifeboat;  // => ref DavitKit/Boat.h::Boat

@end

NS_ASSUME_NONNULL_END
