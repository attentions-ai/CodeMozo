#import <DavitKit/DavitKit.h>  // => import davit-kit:DavitKit/DavitKit.h

@interface LifeboatDavit : Davit  // => inherits davit-kit:DavitKit/Davit.h::Davit
@property (nonatomic, weak) id<Lowering> spare;  // => ref davit-kit:DavitKit/Lowering.h::Lowering
@end
