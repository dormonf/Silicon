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
        NSUInteger actions = 0;
        NSEvent *enter = [NSEvent enterExitEventWithType:NSEventTypeMouseEntered
                                                location:NSZeroPoint
                                           modifierFlags:0
                                               timestamp:0
                                            windowNumber:0
                                                 context:nil
                                             eventNumber:1
                                          trackingNumber:1
                                                userData:NULL];
        NSEvent *leave = [NSEvent enterExitEventWithType:NSEventTypeMouseExited
                                                location:NSZeroPoint
                                           modifierFlags:0
                                               timestamp:0
                                            windowNumber:0
                                                 context:nil
                                             eventNumber:2
                                          trackingNumber:1
                                                userData:NULL];
        for (NSView *v in app.panel.contentView.subviews) {
            if (![v isKindOfClass:PanelAction.class])
                continue;
            PanelAction *action = (PanelAction *)v;
            assert(action.trackingAreas.count > 0);
            [action mouseEntered:enter];
            assert(action.hovered &&
                   [action.contentTintColor isEqual:NSColor.selectedMenuItemTextColor]);
            [action mouseExited:leave];
            assert(!action.hovered && [action.contentTintColor isEqual:action.normalTint]);
            actions++;
        }
        assert(actions == 6);
        for (int i = 0; i < 3; i++) {
            RecentTile *tile = (RecentTile *)app.strip.subviews[i];
            assert(([tile.file.lastPathComponent
                isEqual:[NSString stringWithFormat:@"Sample %d.png", 4 - i]]));
            assert(tile.trackingAreas.count > 0);
            [tile mouseEntered:enter];
            assert(tile.hovered);
            NSDraggingItem *drag = tile.dragItem;
            [tile mouseExited:leave];
            assert(!tile.hovered);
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
        // Simulate reinstalling into an existing folder without a Silicon index.
        NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        NSData *jpg = [bitmap representationUsingType:NSBitmapImageFileTypeJPEG properties:@{}];
        NSMutableData *heic = [NSMutableData data];
        CGImageDestinationRef encoder = CGImageDestinationCreateWithData(
            (__bridge CFMutableDataRef)heic, CFSTR("public.heic"), 1, NULL);
        CGImageDestinationAddImage(encoder, bitmap.CGImage, NULL);
        assert(CGImageDestinationFinalize(encoder));
        CFRelease(encoder);
        NSArray *kinds = @[ @"PNG", @"jpg", @"JPEG", @"HEIC" ];
        NSArray *bodies = @[ png, jpg, jpg, heic ];
        for (int i = 0; i < 2000; i++) {
            NSString *name = [NSString stringWithFormat:@"Prior app %d.%@", i, kinds[i % 4]];
            assert([bodies[i % 4] writeToFile:[app.folder stringByAppendingPathComponent:name]
                         atomically:NO]);
        }
        NSString *nested = [app.folder stringByAppendingPathComponent:@"Older"];
        assert([fm createDirectoryAtPath:nested
             withIntermediateDirectories:NO
                              attributes:nil
                                   error:nil]);
        assert([png writeToFile:[nested stringByAppendingPathComponent:@"nested.png"]
                     atomically:NO]);
        assert([png writeToFile:[app.folder stringByAppendingPathComponent:@".hidden.png"]
                     atomically:NO]);
        assert([jpg writeToFile:[nested stringByAppendingPathComponent:@"nested.jpg"]
                     atomically:NO]);
        assert([heic writeToFile:[app.folder stringByAppendingPathComponent:@".hidden.heic"]
                      atomically:NO]);
        assert([jpg writeToFile:[app.folder stringByAppendingPathComponent:@"other.gif"]
                     atomically:NO]);
        assert([fm createSymbolicLinkAtPath:[app.folder stringByAppendingPathComponent:@"link.jpg"]
                        withDestinationPath:[nested stringByAppendingPathComponent:@"nested.jpg"]
                                      error:nil]);
        PanelFixture *fresh = [PanelFixture new];
        fresh.folder = app.folder;
        [fresh history:nil];
        waitFor(^BOOL {
          return fresh.files.count == 2005;
        });
        assert(fresh.table.numberOfRows == 2005);
        assert([fresh.files.firstObject.lastPathComponent hasPrefix:@"Prior app"]);
        assert([fresh.files.lastObject.lastPathComponent isEqual:@"Sample 0.png"]);
        assert(thumbnail(fresh.files.firstObject) && thumbnail(fresh.files.lastObject));
        // History rows fill in from the background queue.
        for (NSURL *url in [fresh.files subarrayWithRange:NSMakeRange(0, 4)]) {
            ThumbnailView *view = [ThumbnailView new];
            showThumbnail(view, url);
            waitFor(^BOOL {
              return view.image != nil;
            });
        }
        [fresh.library close];
        // Recents mixes formats and passes over a damaged newest file.
        NSArray *latest = @[ @"Newest.jpg", @"Photo.heic", @"Photo.jpeg", @"Shot.png" ];
        NSArray *contents = @[ [NSData dataWithBytes:"broken" length:6], heic, jpg, png ];
        for (int i = 0; i < 4; i++) {
            NSString *path = [app.folder stringByAppendingPathComponent:latest[i]];
            assert([contents[i] writeToFile:path atomically:NO]);
            assert([fm setAttributes:@{
                NSFileModificationDate : [NSDate dateWithTimeIntervalSinceNow:600 - i]
            }
                        ofItemAtPath:path
                               error:nil]);
        }
        [fresh togglePanel:nil];
        waitFor(^BOOL {
          return fresh.strip.subviews.count == 3;
        });
        for (int i = 0; i < 3; i++) {
            RecentTile *tile = (RecentTile *)fresh.strip.subviews[i];
            assert([tile.file.lastPathComponent isEqual:latest[i + 1]]);
            assert([(NSURL *)tile.dragItem.item isEqual:tile.file]);
        }
        [fresh dismissPanel];
        assert([fm removeItemAtPath:app.folder error:nil]);
        puts("Panel fixture passed");
    }
}
