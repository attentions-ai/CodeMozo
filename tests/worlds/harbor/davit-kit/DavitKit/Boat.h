#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

@interface Boat : NSObject

@property (nonatomic, copy) NSString *name;
@property (nonatomic) NSInteger seats;

- (instancetype)initWithName:(NSString *)name seats:(NSInteger)seats NS_DESIGNATED_INITIALIZER;
- (BOOL)isFull;

@end

NS_ASSUME_NONNULL_END
