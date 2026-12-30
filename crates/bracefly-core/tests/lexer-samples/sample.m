// Tides of a harbor
#import <Foundation/Foundation.h>
#define LIMIT 3
NS_ASSUME_NONNULL_BEGIN
@protocol Named <NSObject>
@property (nonatomic, copy, readonly, nullable) NSString *name;
@end
@interface Harbor : Place <Named> { @private NSInteger _count; }
- (instancetype)initWithName:(NSString *)name days:(int)days NS_DESIGNATED_INITIALIZER;
+ (nullable Harbor *)harborNamed:(NSString *)name;
@end
@implementation Harbor
- (NSArray<Tide *> *)tides:(int)days {
    @autoreleasepool { NSLog(@"It's %@ and %d\n", self.name, days); }
    for (Tide *tide in _rows) { if (tide.height > 3.5f && !tide.isHigh) continue; }
    NSDictionary *map = @{ @"a": @1, @"b": @[ @YES, @(3 + 1) ] }; char c = '\n';
    dispatch_async(queue, ^{ [self draw:@selector(tides:) with:nil]; });
    @try { @throw [NSException new]; } @catch (NSException *e) { } @finally { }
    return self->_rows;
}
@end
static int find(const char *name) { return sizeof(name); }
