#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

@interface Boat : NSObject

@property (nonatomic, copy) NSString *name;
@property (nonatomic) NSInteger seats;

- (instancetype)initWithName:(NSString *)name seats:(NSInteger)seats NS_DESIGNATED_INITIALIZER;
// Written before instancetype: an init gives back an object of its class all the same.
- (id)initWithOldName:(NSString *)name;
- (BOOL)isFull;

@end

#if TARGET_OS_IPHONE
// On iOS, code written for the old name of the class gets this one.
#ifndef DVTBoat
  #define DVTBoat Boat  // => ref ::Boat
#endif
#endif

NS_ASSUME_NONNULL_END
