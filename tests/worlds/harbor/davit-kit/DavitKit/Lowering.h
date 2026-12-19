#import <Foundation/Foundation.h>

// Anything that lowers a boat
@protocol Lowering <NSObject>
- (void)lower:(NSInteger)feet;
@optional
- (BOOL)canLower;
@end
