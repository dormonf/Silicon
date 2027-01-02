// Offscreen AppKit fixture. No desktop capture, shortcuts or shared clipboard.
#import "host.m"
#include <assert.h>
bool silicon_expired(uint64_t modified, uint64_t now, int64_t days) { abort(); }
int silicon_capture(int mode, const char *path) { abort(); }
int silicon_capture_area(double x, double y, double w, double h, const char *path) { abort(); }
@interface PanelFixture : SiliconMenu
@property NSURL *opened;
@property NSInteger mode, flashes, prompts;
@property BOOL agree, failTrash;
@property NSURL *revealed;
@property(copy) NSString *reported;
@end
@implementation PanelFixture
- (void)flash {
    self.flashes++;
}
- (BOOL)confirm:(NSString *)title detail:(NSString *)detail {
    self.prompts++;
    return self.agree;
}
- (void)report:(NSString *)text {
    self.reported = text;
}
- (BOOL)reveal:(NSURL *)folder {
    self.revealed = folder;
    return YES;
}
// Never touch the real Trash.
- (BOOL)moveToTrash:(NSURL *)url {
    return !self.failTrash && [NSFileManager.defaultManager removeItemAtURL:url error:nil];
}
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
@interface FixtureUpdater : NSObject <SiliconUpdater>
@property BOOL installPending;
@property NSString *offered;
@property(copy) void (^changed)(void);
@property NSUInteger checks, configurations;
@end
@implementation FixtureUpdater
- (BOOL)startWithBusyCheck:(BOOL (^)(void))busy { return YES; }
- (NSString *)mode { return @"Check hourly and install on quit"; }
- (void)checkNow { self.checks++; }
- (void)configure { self.configurations++; }
@end

static void testMacUpdates(void) {
    assert(!resetArguments(nil) && !resetArguments(@"org.silicon.fixture"));
    NSString *appID = @"com.github.gunter1235.silicon";
    assert(([resetArguments(appID) isEqual:@[ @"reset", @"ScreenCapture", appID ]]));
    NSString *preview = @"macos-v1.1.6-preview.2";
    NSString *final = @"macos-v1.1.6";
    assert(newerMacVersion(@"macos-v1.1.6-preview.10", preview));
    assert(newerMacVersion(final, preview));
    assert(!newerMacVersion(preview, final));
    assert(!newerMacVersion(final, final));
    assert(newerMacVersion(@"macos-v1.10.0", @"macos-v1.9.9"));
    assert(!macVersion(@"macos-v1.2.3/other"));
    assert(!latestMacTag(@{@"message": @"rate limited"}));
    NSArray *assets = @[ @{@"name": @"Silicon-macOS-arm64.dmg", @"state": @"uploaded"} ];
    NSArray *releases = @[
        @{@"tag_name": @"v9.0.0", @"draft": @NO, @"assets": assets},
        @{@"tag_name": @"macos-v8.0.0", @"draft": @YES, @"assets": assets},
        @{@"tag_name": @"macos-v7.0.0", @"draft": @NO, @"assets": @[]},
        @{@"tag_name": preview, @"draft": @NO, @"assets": assets},
        @{@"tag_name": @"macos-v1.1.5", @"draft": @NO, @"assets": assets},
        NSNull.null
    ];
    assert([latestMacTag(releases) isEqual:preview]);
}

static void checkUpdateButton(NSWindow *window) {
    for (NSView *view in window.contentView.subviews)
        for (NSButton *button in view.subviews)
            if ([button isKindOfClass:NSButton.class] && button.action == @selector(checkUpdate:)) {
                assert([button.title isEqual:@"Update"] && NSMaxY(button.frame) < 80);
                return;
            }
    assert(false);
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        testMacUpdates();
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
        assert(guide.buttons.count == 2 && guide.accessoryView.subviews.count == 14);
        // An update without access offers the reset. A build that had access does not.
        [app.preferences removeObjectForKey:@"AccessBuild"];
        assert(app.updatedSinceAccess);
        NSAlert *renew = [app repairAlert];
        assert([renew.messageText containsString:@"updated"] && renew.buttons.count == 2);
        assert([renew.buttons[0].title isEqual:@"Cancel"]);
        [app rememberBuild];
        assert(!app.updatedSinceAccess);
        assert([[app repairAlert].messageText hasPrefix:@"Reset"]);
        [app.preferences setObject:@"older" forKey:@"AccessBuild"];
        assert(app.updatedSinceAccess);
        [app.preferences removeObjectForKey:@"AccessBuild"];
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
        checkUpdateButton(app.library);
        waitFor(^BOOL {
          return app.files.count == 5;
        });
        assert(!app.panel);
        NSWindow *library = app.library;
        [app settings:nil];
        checkUpdateButton(app.library);
        assert(app.library == library && !app.table);
        // One theme switch stays in the title bar across pages and remembers its choice.
        assert(library.titlebarAccessoryViewControllers.count == 1);
        NSSegmentedControl *themes =
            library.titlebarAccessoryViewControllers[0].view.subviews.firstObject;
        assert(themes.segmentCount == 3);
        GridItem *cell = [GridItem new];
        [library.contentView addSubview:cell.view];
        NSArray *looks = @[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ];
        for (NSNumber *pick in @[ @2, @1 ]) {
            themes.selectedSegment = pick.integerValue;
            [themes sendAction:themes.action to:themes.target];
            assert(savedTheme() == pick.integerValue);
            assert([[library.effectiveAppearance bestMatchFromAppearancesWithNames:looks]
                isEqual:looks[pick.integerValue - 1]]);
            // The picture tiles follow: light ink on dark, dark ink on light.
            NSColor *tile = [[NSColor colorWithCGColor:cell.view.layer.backgroundColor]
                colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
            assert((tile.redComponent > .5) == (pick.integerValue == 2));
        }
        [cell.view removeFromSuperview];
        themes.selectedSegment = 0;
        [themes sendAction:themes.action to:themes.target];
        assert(!NSApp.appearance && !savedTheme());
        [app.preferences setObject:@"broken" forKey:themeKey];
        applyTheme();
        assert(!NSApp.appearance);
        [app.preferences removeObjectForKey:themeKey];
        FixtureUpdater *updater = [FixtureUpdater new];
        app.updater = updater;
        [app settings:nil];
        NSButton *settingsButton = nil;
        for (NSView *view in app.library.contentView.subviews)
            if ([view isKindOfClass:NSButton.class] && view.tag == 6)
                settingsButton = (NSButton *)view;
        assert(settingsButton && NSMinY(settingsButton.frame) > 0);
        [settingsButton performClick:nil];
        [app checkUpdate:nil];
        assert(updater.checks == 1 && updater.configurations == 1);
        app.busy = YES;
        assert(app.updateBusy);
        app.busy = NO;
        app.cleaning = YES;
        assert(app.updateBusy);
        app.cleaning = NO;
        // A waiting update shows in the open window, the menu bar and the panel.
        assert([app.updateButton.title isEqual:@"Update"]);
        updater.offered = @"1.1.11";
        [app showOffer];
        assert([app.updateButton.title isEqual:@"Install 1.1.11"]);
        NSData *dotted = app.icon.TIFFRepresentation;
        assert(dotted.length);
        NSButton * (^offer)(void) = ^NSButton * {
          for (NSButton *view in app.panel.contentView.subviews)
              if ([view isKindOfClass:NSButton.class] && view.action == @selector(installUpdate:))
                  return view;
          return nil;
        };
        [app togglePanel:nil];
        assert(offer() && NSMaxY(offer().frame) < NSMaxY(app.panel.contentView.bounds));
        [offer() performClick:nil];
        assert(!app.panel && updater.checks == 2);
        [app history:nil];
        assert([app.updateButton.title isEqual:@"Install 1.1.11"]);
        updater.offered = nil;
        [app showOffer];
        assert([app.updateButton.title isEqual:@"Update"]);
        assert(![app.icon.TIFFRepresentation isEqual:dotted]);
        [app togglePanel:nil];
        assert(app.panel && !offer());
        [app dismissPanel];
        app.updater = nil;
        [app history:nil];
        checkUpdateButton(app.library);
        assert(app.library == library && app.table);
        [app.library close];
        // The region style defaults to macOS and changes with the picture that was clicked.
        [app.preferences removeObjectForKey:@"RegionStyle"];
        assert(!app.siliconStyle);
        NSArray<StyleCard *> *cards = [app styleCards].subviews;
        assert(cards[0].state == NSControlStateValueOn && !cards[1].state);
        [app pickStyle:cards[1]];
        assert(app.siliconStyle && !cards[0].state && cards[1].state);
        [app.preferences removeObjectForKey:@"RegionStyle"];
        // A display to the left of and above the main one has negative coordinates.
        NSRect mainScreen = NSMakeRect(0, 0, 1000, 800), other = NSMakeRect(-600, 500, 600, 400);
        assert(CGRectEqualToRect(globalRect(NSMakeRect(10, 20, 30, 40), mainScreen, 800),
                                 CGRectMake(10, 20, 30, 40)));
        assert(CGRectEqualToRect(globalRect(NSMakeRect(10, 20, 30, 40), other, 800),
                                 CGRectMake(-590, -80, 30, 40)));
        assert(NSEqualRects(dragRect(NSMakePoint(50.6, 60), NSMakePoint(-20, 20.2),
                                     NSMakeRect(0, 0, 100, 100)),
                            NSMakeRect(0, 20, 51, 40)));
        // Drag, stray click, Escape and right-click in an offscreen selector.
        NSWindow *stage = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 400, 300)
                                                      styleMask:NSWindowStyleMaskBorderless
                                                        backing:NSBackingStoreBuffered
                                                          defer:YES];
        stage.releasedWhenClosed = NO;
        RegionView *region = [[RegionView alloc] initWithFrame:NSMakeRect(0, 0, 400, 300)];
        stage.contentView = region;
        __block int finished = 0;
        __block NSRect result = NSZeroRect;
        region.finish = ^(RegionView *view, NSRect r) {
          finished++;
          result = r;
        };
        NSEvent * (^mouse)(NSEventType, double, double) =
            ^NSEvent *(NSEventType type, double x, double y) {
              return [NSEvent mouseEventWithType:type
                                        location:[region convertPoint:NSMakePoint(x, y) toView:nil]
                                   modifierFlags:0
                                       timestamp:0
                                    windowNumber:stage.windowNumber
                                         context:nil
                                     eventNumber:0
                                      clickCount:1
                                        pressure:1];
            };
        [region mouseDown:mouse(NSEventTypeLeftMouseDown, 40, 40)];
        [region mouseUp:mouse(NSEventTypeLeftMouseUp, 41, 41)];
        assert(!finished);
        [region mouseDown:mouse(NSEventTypeLeftMouseDown, 200, 150)];
        [region mouseDragged:mouse(NSEventTypeLeftMouseDragged, 90, 60)];
        assert(region.border.path && !region.badge.hidden);
        [region mouseUp:mouse(NSEventTypeLeftMouseUp, 80, 50)];
        assert(finished == 1 && NSEqualRects(result, NSMakeRect(80, 50, 120, 100)));
        [region keyDown:[NSEvent keyEventWithType:NSEventTypeKeyDown
                                                location:NSZeroPoint
                                           modifierFlags:0
                                               timestamp:0
                                            windowNumber:stage.windowNumber
                                                 context:nil
                                              characters:@"\x1b"
                             charactersIgnoringModifiers:@"\x1b"
                                               isARepeat:NO
                                                 keyCode:53]];
        assert(finished == 2 && NSIsEmptyRect(result));
        [region rightMouseDown:mouse(NSEventTypeRightMouseDown, 5, 5)];
        assert(finished == 3 && NSIsEmptyRect(result));
        // The picker reports once, even if it is canceled while the overlay is leaving.
        RegionPicker *picker = [RegionPicker new];
        __block int reports = 0;
        __block CGRect area = CGRectNull;
        [picker beginOn:@[]
                   done:^(CGRect r) {
                     reports++;
                     area = r;
                   }];
        [picker end:CGRectMake(1, 2, 30, 40)];
        [picker cancel];
        waitFor(^BOOL {
          return reports > 0;
        });
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]];
        assert(reports == 1 && CGRectEqualToRect(area, CGRectMake(1, 2, 30, 40)));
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
        // Command-click picks several recent shots and drags them together.
        NSEvent *pick = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown
                                           location:NSZeroPoint
                                      modifierFlags:NSEventModifierFlagCommand
                                          timestamp:0
                                       windowNumber:0
                                            context:nil
                                        eventNumber:0
                                         clickCount:1
                                           pressure:1];
        RecentTile *one = (RecentTile *)fresh.strip.subviews[0],
                   *two = (RecentTile *)fresh.strip.subviews[2];
        assert(one.dragItems.count == 1);
        [one mouseDown:pick];
        [two mouseDown:pick];
        NSArray<NSDraggingItem *> *both = one.dragItems;
        assert(both.count == 2 && [(NSURL *)both[1].item isEqual:two.file]);
        assert(!NSEqualPoints(both[0].draggingFrame.origin, both[1].draggingFrame.origin));
        [two mouseDown:pick];
        assert(one.dragItems.count == 1 && !fresh.opened);
        [fresh dismissPanel];
        // The flash belongs to a full-screen capture only.
        [fresh confirmCapture:0];
        assert(!fresh.flashes);
        [fresh confirmCapture:2];
        assert(fresh.flashes == 1);
        // Names are readable, unique and never reuse an existing file.
        NSURL *root = [NSURL fileURLWithPath:app.folder isDirectory:YES];
        NSDateComponents *when = [NSDateComponents new];
        when.year = 2027;
        when.month = 2;
        when.day = 9;
        when.hour = 14;
        when.minute = 36;
        when.second = 8;
        NSDate *moment = [[NSCalendar calendarWithIdentifier:NSCalendarIdentifierGregorian]
            dateFromComponents:when];
        NSURL *named = freshFile(root, moment);
        assert([named.lastPathComponent isEqual:@"14.36.08-09-02-2027.png"]);
        assert([png writeToURL:named atomically:NO]);
        assert([freshFile(root, moment).lastPathComponent
            isEqual:@"14.36.08-09-02-2027 (2).png"]);
        // Open the folder, and explain when it is missing.
        [fresh openFolder:nil];
        assert([fresh.revealed.path isEqual:root.path] && !fresh.reported);
        NSString *kept = fresh.folder;
        fresh.folder = [kept stringByAppendingPathComponent:@"Missing"];
        fresh.revealed = nil;
        [fresh openFolder:nil];
        assert(!fresh.revealed && fresh.reported);
        fresh.folder = kept;
        fresh.reported = nil;
        // Delete one row at once, several only after confirmation.
        [fresh history:nil];
        waitFor(^BOOL {
          return fresh.files.count > 0;
        });
        NSUInteger total = fresh.files.count;
        NSURL *doomed = fresh.files[0];
        [fresh.table selectRowIndexes:[NSIndexSet indexSetWithIndex:0] byExtendingSelection:NO];
        fresh.table.onDelete();
        waitFor(^BOOL {
          return fresh.files.count == total - 1;
        });
        assert(!fresh.prompts && ![fm fileExistsAtPath:doomed.path]);
        [fresh.table selectRowIndexes:[NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0, 3)]
                 byExtendingSelection:NO];
        fresh.table.onDelete();
        assert(fresh.prompts == 1 && !fresh.cleaning && fresh.files.count == total - 1);
        fresh.agree = YES;
        fresh.table.onDelete();
        waitFor(^BOOL {
          return fresh.files.count == total - 4;
        });
        // The grid keeps its selection across a reload and deletes it together.
        fresh.agree = NO;
        [fresh showGrid:YES];
        [fresh.library.contentView layoutSubtreeIfNeeded];
        // These points used to hit the window background outside the scroll view.
        NSView *content = fresh.library.contentView;
        for (NSValue *value in @[ [NSValue valueWithPoint:NSMakePoint(174, 200)],
                                  [NSValue valueWithPoint:NSMakePoint(694, 200)],
                                  [NSValue valueWithPoint:NSMakePoint(400, 382)] ]) {
            NSPoint point = value.pointValue;
            assert([content hitTest:point] == fresh.grid);
            assert(![fresh.grid indexPathForItemAtPoint:[fresh.grid convertPoint:point fromView:content]]);
        }
        NSUInteger shown = fresh.files.count;
        assert([fresh.grid numberOfItemsInSection:0] == shown);
        assert(!fresh.gridButtons.lastObject.enabled && !fresh.historyTargets.count);
        NSIndexPath *second = [NSIndexPath indexPathForItem:1 inSection:0],
                    *fourth = [NSIndexPath indexPathForItem:3 inSection:0];
        fresh.grid.selectionIndexPaths = [NSSet setWithObjects:second, fourth, nil];
        NSArray<NSURL *> *pictures = fresh.historyTargets;
        assert(pictures.count == 2 && [pictures[0] isEqual:fresh.files[1]]);
        assert([(NSURL *)[fresh collectionView:fresh.grid
            pasteboardWriterForItemAtIndexPath:fourth] isEqual:fresh.files[3]]);
        NSArray *listed = fresh.files;
        [fresh reloadHistory];
        waitFor(^BOOL {
          return fresh.files != listed;
        });
        assert([fresh.historyTargets isEqual:pictures]);
        fresh.grid.onDelete();
        assert(fresh.files.count == shown);
        fresh.agree = YES;
        fresh.grid.onDelete();
        waitFor(^BOOL {
          return fresh.files.count == shown - 2;
        });
        assert(![fm fileExistsAtPath:pictures[1].path]);
        NSButton *all = fresh.gridButtons.firstObject;
        assert([all.title isEqual:@"Select All"]);
        [all performClick:nil];
        assert(fresh.historyTargets.count == shown - 2 && fresh.gridButtons.lastObject.enabled);
        assert([all.title isEqual:@"Deselect All"]);
        [fresh.grid selectAll:nil];
        assert(fresh.historyTargets.count == shown - 2);
        [all performClick:nil];
        assert(!fresh.historyTargets.count && !fresh.gridButtons.lastObject.enabled);
        assert([all.title isEqual:@"Select All"]);
        // A selection made directly in the grid should also flip the button.
        fresh.grid.selectionIndexes = [NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0, shown - 2)];
        [fresh collectionView:fresh.grid didSelectItemsAtIndexPaths:fresh.grid.selectionIndexPaths];
        assert([all.title isEqual:@"Deselect All"]);
        [all performClick:nil];
        [fresh showGrid:NO];
        // Delete All: cancel, failure, then everything except pinned shots and subfolders.
        NSURL *pinnedShot = [root URLByAppendingPathComponent:@"Pinned.png"];
        assert([png writeToURL:pinnedShot atomically:NO]);
        assert(markCapture(pinnedShot) && pinCapture(pinnedShot, YES));
        fresh.agree = NO;
        [fresh deleteAll];
        assert(!fresh.cleaning && [fm fileExistsAtPath:named.path]);
        fresh.agree = fresh.failTrash = YES;
        [fresh deleteAll];
        waitFor(^BOOL {
          return fresh.reported != nil;
        });
        assert([fm fileExistsAtPath:named.path]);
        fresh.failTrash = NO;
        [fresh deleteAll];
        waitFor(^BOOL {
          return !fresh.cleaning && fresh.files.count == 1;
        });
        assert([fm fileExistsAtPath:pinnedShot.path]);
        assert([fm fileExistsAtPath:[nested stringByAppendingPathComponent:@"nested.png"]]);
        assert([fm fileExistsAtPath:[app.folder stringByAppendingPathComponent:@"other.gif"]]);
        fresh.reported = nil;
        [fresh deleteAll];
        assert([fresh.reported containsString:@"no screenshots"]);
        [fresh.library close];
        assert([fm removeItemAtPath:app.folder error:nil]);
        puts("Panel fixture passed");
    }
}
