// Offscreen AppKit fixture. No desktop capture, shortcuts or shared clipboard.
#import "host.m"
#include <assert.h>
bool silicon_expired(uint64_t modified, uint64_t now, int64_t days) { abort(); }
int silicon_capture(int mode, const char *path) { abort(); }
@interface PanelFixture : SiliconMenu
@property NSURL *opened;
@property NSInteger mode;
@end
@implementation PanelFixture
- (void)presentPanel {
}
- (void)presentLibrary {
}
- (void)openStudio:(NSURL *)url {
    self.opened = url;
}
- (void)capture:(NSInteger)mode {
    self.mode = mode;
}
@end

static void waitFor(BOOL (^ready)(void)) {
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:5];
    while (!ready() && limit.timeIntervalSinceNow > 0)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
    assert(ready());
}
int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        PanelFixture *app = [PanelFixture new];
        app.folder = [NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
        assert([app prepareFolder:app.folder]);
        NSBitmapImageRep *bitmap =
            [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                    pixelsWide:150
                                                    pixelsHigh:100
                                                 bitsPerSample:8
                                               samplesPerPixel:4
                                                      hasAlpha:YES
                                                      isPlanar:NO
                                                colorSpaceName:NSDeviceRGBColorSpace
                                                   bytesPerRow:0
                                                  bitsPerPixel:32];
        NSFileManager *fm = NSFileManager.defaultManager;
        for (int i = 0; i < 5; i++) {
            NSString *name = [NSString stringWithFormat:@"Sample %d.png", i];
            NSString *path = [app.folder stringByAppendingPathComponent:name];
            memset(bitmap.bitmapData, 255, bitmap.bytesPerRow * 100);
            for (int p = 0; p < 15000; p++)
                bitmap.bitmapData[p * 4 + i % 3] = 40;
            assert([[bitmap representationUsingType:NSBitmapImageFileTypePNG
                                         properties:@{}] writeToFile:path atomically:YES]);
            assert([fm setAttributes:@{
                NSFileModificationDate : [NSDate dateWithTimeIntervalSince1970:1700000000 + i]
            }
                        ofItemAtPath:path
                               error:nil]);
        }
        app.actions = @[ @"Capture Region", @"Capture Window", @"Capture Main Display" ];
        NSAlert *guide = [app guide];
        assert(guide.buttons.count == 2 && guide.accessoryView.subviews.count == 12);
        [app togglePanel:nil];
        waitFor(^BOOL {
          return app.strip.subviews.count == 3;
        });
        for (int i = 0; i < 3; i++) {
            RecentTile *tile = (RecentTile *)app.strip.subviews[i];
            assert(([tile.file.lastPathComponent
                isEqual:[NSString stringWithFormat:@"Sample %d.png", 4 - i]]));
            NSDraggingItem *drag = tile.dragItem;
            assert([(NSURL *)drag.item isEqual:tile.file]);
            [tile mouseDown:[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown
                                               location:NSZeroPoint
                                          modifierFlags:0
                                              timestamp:0
                                           windowNumber:0
                                                context:nil
                                            eventNumber:0
                                             clickCount:2
                                               pressure:1]];
            assert([app.opened isEqual:tile.file]);
        }
        // Route a Carbon hotkey through the same handler while the panel exists.
        EventRef event = NULL;
        EventHotKeyID key = {'Sili', 1};
        assert(CreateEvent(NULL, kEventClassKeyboard, kEventHotKeyPressed, 0, kEventAttributeNone,
                           &event) == noErr);
        SetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, sizeof key, &key);
        assert(keyPressed(NULL, event, (__bridge void *)app) == noErr && app.mode == 1 &&
               app.panel);
        ReleaseEvent(event);
        [app history:nil];
        waitFor(^BOOL {
          return app.files.count == 5;
        });
        assert(!app.panel);
        NSWindow *library = app.library;
        [app settings:nil];
        assert(app.library == library && !app.table);
        [app history:nil];
        assert(app.library == library && app.table);
        [app.library close];
        assert([fm removeItemAtPath:app.folder error:nil]);
        puts("Panel fixture passed");
    }
}
