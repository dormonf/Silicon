// Time from starting Silicon's region selector to its first frame on the display, in ms.
// The overlay is nearly transparent and ignores the mouse, so it does not disturb the desktop.
#import "../../src/macos/region.h"
@interface QuietPicker : RegionPicker
@end
@implementation QuietPicker
- (void)present {
    for (RegionWindow *w in self.windows) {
        w.alphaValue = .01;
        w.ignoresMouseEvents = YES;
    }
    [super present];
}
@end
@interface Frame : NSObject
@property double after, shown;
@end
@implementation Frame
- (void)tick:(CADisplayLink *)link {
    // The first refresh that starts after the overlay was submitted is the one that shows it.
    if (!self.shown && link.timestamp >= self.after)
        self.shown = link.targetTimestamp;
}
@end
int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        if (!NSScreen.screens.count)
            return 2;
        // A locked or sleeping display draws no frames.
        NSDictionary *session = CFBridgingRelease(CGSessionCopyCurrentDictionary());
        if (CGDisplayIsAsleep(CGMainDisplayID()) ||
            [session[@"CGSSessionScreenIsLocked"] boolValue])
            return 3;
        for (int i = 0; i < 31; i++) {
            @autoreleasepool {
                QuietPicker *picker = [QuietPicker new];
                double start = CACurrentMediaTime();
                [picker beginOn:NSScreen.screens
                           done:^(CGRect area){
                           }];
                [CATransaction flush];
                Frame *frame = [Frame new];
                frame.after = CACurrentMediaTime();
                CADisplayLink *link =
                    [picker.windows.firstObject.contentView displayLinkWithTarget:frame
                                                                         selector:@selector(tick:)];
                [link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
                NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:2];
                while (!frame.shown && limit.timeIntervalSinceNow > 0)
                    [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode
                                           beforeDate:[NSDate dateWithTimeIntervalSinceNow:.005]];
                [link invalidate];
                [picker cancel];
                if (!frame.shown)
                    return 2;
                printf("%.3f\n", (frame.shown - start) * 1000);
                [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.05]];
            }
        }
    }
}
