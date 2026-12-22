#import "VirtualDisplayShim.h"

// CoreGraphics' virtual display classes are private. They are reached through NSClassFromString
// and these protocols instead of linking their symbols, so that a macOS without them still
// launches the agent, which then does nothing.
@protocol CueVDDescriptor <NSObject>
@property (retain) dispatch_queue_t queue;
@property (retain) NSString *name;
@property unsigned int maxPixelsHigh;
@property unsigned int maxPixelsWide;
@property CGSize sizeInMillimeters;
@property unsigned int productID;
@property unsigned int vendorID;
@property unsigned int serialNum;
@property (copy) void (^terminationHandler)(id, id);
@end

@protocol CueVDMode <NSObject>
- (instancetype)initWithWidth:(unsigned int)width
                       height:(unsigned int)height
                  refreshRate:(double)refreshRate;
@end

@protocol CueVDSettings <NSObject>
@property (retain) NSArray *modes;
@property unsigned int hiDPI;
@end

@protocol CueVD <NSObject>
- (instancetype)initWithDescriptor:(id)descriptor;
- (BOOL)applySettings:(id)settings;
@property (readonly) CGDirectDisplayID displayID;
@end

static const double kPointsPerInch = 110.0;

@implementation CueVirtualDisplay {
    id<CueVD> _display;
}

static BOOL respondsToAll(Class cls, NSArray<NSString *> *selectors) {
    if (!cls) {
        return NO;
    }
    for (NSString *selector in selectors) {
        if (![cls instancesRespondToSelector:NSSelectorFromString(selector)]) {
            return NO;
        }
    }
    return YES;
}

// Every selector the initializer sends is checked, so that a macOS that changed these classes
// makes the agent stand down instead of crashing on an unrecognized selector.
+ (BOOL)isAvailable {
    return respondsToAll(NSClassFromString(@"CGVirtualDisplayDescriptor"), @[
               @"setQueue:", @"setName:", @"setMaxPixelsWide:", @"setMaxPixelsHigh:",
               @"setSizeInMillimeters:", @"setVendorID:", @"setProductID:", @"setSerialNum:",
               @"setTerminationHandler:"
           ])
        && respondsToAll(NSClassFromString(@"CGVirtualDisplayMode"),
                         @[ @"initWithWidth:height:refreshRate:" ])
        && respondsToAll(NSClassFromString(@"CGVirtualDisplaySettings"),
                         @[ @"setModes:", @"setHiDPI:" ])
        && respondsToAll(NSClassFromString(@"CGVirtualDisplay"),
                         @[ @"initWithDescriptor:", @"applySettings:", @"displayID" ]);
}

- (nullable instancetype)initWithName:(NSString *)name
                           pointWidth:(uint32_t)pointWidth
                          pointHeight:(uint32_t)pointHeight
                                scale:(uint32_t)scale
                             vendorID:(uint32_t)vendorID
                            productID:(uint32_t)productID
                         serialNumber:(uint32_t)serialNumber
                         onTermination:(void (^)(void))onTermination {
    self = [super init];
    if (!self || ![CueVirtualDisplay isAvailable] || (scale != 1 && scale != 2)) {
        return nil;
    }
    id<CueVDDescriptor> descriptor =
        [[NSClassFromString(@"CGVirtualDisplayDescriptor") alloc] init];
    descriptor.queue = dispatch_get_main_queue();
    descriptor.name = name;
    descriptor.maxPixelsWide = pointWidth * scale;
    descriptor.maxPixelsHigh = pointHeight * scale;
    descriptor.sizeInMillimeters = CGSizeMake(pointWidth * 25.4 / kPointsPerInch,
                                              pointHeight * 25.4 / kPointsPerInch);
    descriptor.vendorID = vendorID;
    descriptor.productID = productID;
    descriptor.serialNum = serialNumber;
    // Called on the descriptor's queue, the main queue, which the Swift side relies on.
    void (^terminated)(void) = [onTermination copy];
    descriptor.terminationHandler = ^(id display, id reason) {
        terminated();
    };

    id<CueVD> display =
        [(id<CueVD>)[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:descriptor];
    if (!display) {
        return nil;
    }
    id<CueVDMode> mode = [(id<CueVDMode>)[NSClassFromString(@"CGVirtualDisplayMode") alloc]
        initWithWidth:pointWidth height:pointHeight refreshRate:60];
    if (!mode) {
        return nil;
    }
    id<CueVDSettings> settings = [[NSClassFromString(@"CGVirtualDisplaySettings") alloc] init];
    settings.hiDPI = scale == 2 ? 1 : 0;
    settings.modes = @[ mode ];
    if (![display applySettings:settings] || display.displayID == kCGNullDirectDisplay) {
        return nil;
    }
    _display = display;
    return self;
}

- (CGDirectDisplayID)displayID {
    return _display.displayID;
}

@end
