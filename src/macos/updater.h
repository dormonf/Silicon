#import <Cocoa/Cocoa.h>

// The Sparkle plug-in targets macOS 12. The host still runs on macOS 11.
@protocol SiliconUpdater <NSObject>
- (BOOL)startWithBusyCheck:(BOOL (^)(void))busy;
@property(readonly) BOOL installPending;
// The version waiting for the user, or nil. `changed` runs on the main thread.
@property(readonly) NSString *offered;
@property(copy) void (^changed)(void);
- (void)checkNow;
- (NSString *)mode;
- (void)configure;
@end
