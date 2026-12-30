#import <Foundation/Foundation.h>
#define LIMIT 3

typedef struct {
    double height;
    int hours;
} Tide;

typedef NS_ENUM(NSInteger, Kind) { KindHigh, KindLow };

@protocol Named <NSObject>
@property (nonatomic, copy, readonly) NSString *name;
@end

@interface Harbor : Place <Named>
@property (nonatomic, strong) NSArray<Tide *> *rows;
@property (nonatomic) NSInteger days;
- (instancetype)initWithName:(NSString *)name days:(int)days;
- (NSArray<Tide *> *)tides:(int)days;
+ (Harbor *)harborNamed:(NSString *)name;
@end

@implementation Harbor {
    NSInteger _count;
}

- (NSArray<Tide *> *)tides:(int)days {
    NSArray *found = [self.rows subarrayWithRange:NSMakeRange(0, days)];
    return found;
}
@end

static int find(const char *name, int from) {
    int at = from;
    return at + (int)strlen(name);
}
