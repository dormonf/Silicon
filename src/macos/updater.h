#import <Cocoa/Cocoa.h>

// The Sparkle plug-in targets macOS 12. The host still runs on macOS 11.
@protocol SiliconUpdater <NSObject>
- (BOOL)startWithBusyCheck:(BOOL (^)(void))busy;
@property(readonly) BOOL installPending;
- (void)checkNow;
- (NSString *)mode;
- (void)configure;
@end
