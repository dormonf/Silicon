#import "updates.h"
#import "updater.h"
#import "recent.h"
#import "region.h"
#import "retention.h"
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
extern bool silicon_expired(uint64_t, uint64_t, int64_t);
extern int silicon_capture(int, const char *);
extern int silicon_capture_area(double, double, double, double, const char *);
static NSString *const keys = @"ASDFGHJKLQWERTYUIOPZXCVBNM";
static const UInt32 codes[] = {0,  1,  2,  3,  5,  4,  38, 40, 37, 12, 13, 14, 15,
                               17, 16, 32, 34, 31, 35, 6,  7,  8,  9,  11, 45, 46};
static void message(NSString *text) {
    NSAlert *a = [NSAlert new];
    a.messageText = text;
    [NSApp activateIgnoringOtherApps:YES];
    [a runModal];
}
@interface SiliconMenu : NSObject <NSApplicationDelegate, NSWindowDelegate, NSTableViewDataSource,
                                   NSTableViewDelegate, NSCollectionViewDataSource,
                                   NSCollectionViewDelegate> {
    EventHotKeyRef bindings[3];
}
@property NSStatusItem *item;
@property id<SiliconUpdater> updater;
@property NSArray *actions;
@property NSString *folder;
@property BOOL busy, cleaning, asked;
@property NSTimer *cleanupTimer;
@property NSTextField *customDays;
@property NSTask *studio;
@property NSPanel *panel;
@property(weak) NSView *strip;
@property id outside, local;
@property NSWindow *library;
@property(weak) NSButton *updateButton;
@property LibraryTable *table;
@property NSImage *icon;
@property LibraryGrid *grid;
@property NSScrollView *listScroll, *gridScroll;
@property NSSegmentedControl *layout;
@property NSTextField *hint;
@property NSArray<NSButton *> *gridButtons;
@property RegionPicker *picker;
@property NSUInteger confirmation;
@property NSUInteger historyRequest;
@property NSArray<NSURL *> *files;
@property dispatch_source_t watcher;
@property NSPipe *commands;
- (void)capture:(NSInteger)mode;
@end
static OSStatus keyPressed(EventHandlerCallRef next, EventRef event, void *context) {
    EventHotKeyID key;
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(key),
                          NULL, &key) != noErr ||
        key.signature != 'Sili' || key.id >= 3)
        return eventNotHandledErr;
    [(__bridge SiliconMenu *)context capture:key.id];
    return noErr;
}
// The dot means an update is waiting.
static NSImage *menuIcon(BOOL dot) {
    NSImage *icon = [NSImage
         imageWithSize:NSMakeSize(18, 18)
               flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
          [NSColor.blackColor setStroke];
          NSBezierPath *frame = [NSBezierPath bezierPathWithRoundedRect:NSMakeRect(1, 3, 16, 12)
                                                                xRadius:2
                                                                yRadius:2];
          frame.lineWidth = 1.6;
          [frame stroke];
          NSBezierPath *lens = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(5.5, 5.5, 7, 7)];
          lens.lineWidth = 1.6;
          [lens stroke];
          if (dot) {
              // Clear a ring so the dot stays readable over the frame.
              NSGraphicsContext *context = NSGraphicsContext.currentContext;
              context.compositingOperation = NSCompositingOperationClear;
              [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(9.5, 9.5, 8.5, 8.5)] fill];
              context.compositingOperation = NSCompositingOperationSourceOver;
              [NSColor.blackColor setFill];
              [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(11, 11, 6.5, 6.5)] fill];
          }
          return YES;
        }];
    icon.template = YES;
    return icon;
}
@implementation SiliconMenu
- (void)bind {
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    NSArray *letters = [prefs arrayForKey:@"CaptureKeys"] ?: @[ @"S", @"W", @"G" ];
    NSMutableArray *errors = [NSMutableArray array];
    for (int i = 0; i < 3; i++) {
        if (bindings[i])
            UnregisterEventHotKey(bindings[i]);
        bindings[i] = NULL;
    }
    for (int i = 0; i < 3; i++) {
        NSString *letter = letters[i];
        NSUInteger index = [keys rangeOfString:letter].location;

        if (index >= keys.length ||
            RegisterEventHotKey(codes[index], cmdKey | optionKey, (EventHotKeyID){'Sili', i},
                                GetApplicationEventTarget(), 0, &bindings[i]) != noErr) {
            [errors addObject:letter];
            continue;
        }
    }
    if (errors.count)
        message([NSString
            stringWithFormat:@"Shortcut unavailable for ⌥⌘%@. Choose another letter in Shortcuts…",
                             [errors componentsJoinedByString:@", ⌥⌘"]]);
}
- (void)shortcuts:(id)sender {
    NSAlert *a = [NSAlert new];
    a.messageText = @"Capture shortcuts";
    a.informativeText = @"Use Option + Command with a different letter for each action.";
    NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 280, 108)];
    NSMutableArray *choices = [NSMutableArray array];
    NSArray *current =
        [NSUserDefaults.standardUserDefaults arrayForKey:@"CaptureKeys"] ?: @[ @"S", @"W", @"G" ];
    for (int i = 0; i < 3; i++) {
        NSTextField *label = [NSTextField labelWithString:self.actions[i]];
        label.frame = NSMakeRect(0, 78 - 36 * i, 185, 22);
        [v addSubview:label];
        NSPopUpButton *p = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(190, 78 - 36 * i, 80, 26)
                                                      pullsDown:NO];
        for (int j = 0; j < keys.length; j++)
            [p addItemWithTitle:[keys substringWithRange:NSMakeRange(j, 1)]];
        [p selectItemWithTitle:current[i]];
        [choices addObject:p];
        [v addSubview:p];
    }
    a.accessoryView = v;
    [a addButtonWithTitle:@"Save"];
    [a addButtonWithTitle:@"Cancel"];
    [NSApp activateIgnoringOtherApps:YES];
    if ([a runModal] != NSAlertFirstButtonReturn)
        return;
    NSArray *letters = [choices valueForKey:@"titleOfSelectedItem"];
    if ([NSSet setWithArray:letters].count != 3) {
        message(@"Choose three different letters.");
        return;
    }
    [NSUserDefaults.standardUserDefaults setObject:letters forKey:@"CaptureKeys"];
    [self bind];
}
- (BOOL)updateBusy {
    return self.busy || self.cleaning || self.studio.running || self.picker != nil;
}
- (void)startUpdates {
    if (@available(macOS 12, *)) {
        NSURL *url = [NSBundle.mainBundle.builtInPlugInsURL
            URLByAppendingPathComponent:@"SiliconUpdates.bundle"];
        NSBundle *bundle = [NSBundle bundleWithURL:url];
        id<SiliconUpdater> updater = [[bundle.principalClass alloc] init];
        __weak SiliconMenu *owner = self;
        updater.changed = ^{
          [owner showOffer];
        };
        if ([updater startWithBusyCheck:^BOOL {
              return owner.updateBusy;
            }])
            self.updater = updater;
    }
}
- (void)showOffer {
    NSString *version = self.updater.offered;
    if (version)
        NSLog(@"Silicon update offered: %@", version);
    self.icon = menuIcon(version != nil);
    self.item.button.image = self.icon;
    NSString *label =
        version ? [NSString stringWithFormat:@"Silicon, update %@ ready", version] : @"Silicon";
    self.item.button.toolTip = label;
    [self.item.button setAccessibilityLabel:label];
    [self labelUpdate];
}
- (void)labelUpdate {
    NSString *version = self.updater.offered;
    self.updateButton.title = version ? [@"Install " stringByAppendingString:version] : @"Update";
    self.updateButton.contentTintColor =
        version ? NSColor.controlAccentColor : NSColor.labelColor;
}
- (void)installUpdate:(id)sender {
    [self dismissPanel];
    [self checkUpdate:nil];
}
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    self.folder = [[self preferences] stringForKey:@"CaptureFolder"]
                      ?: [NSHomeDirectory() stringByAppendingPathComponent:@"Pictures/Silicon"];
    applyTheme();
    self.item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    self.icon = menuIcon(NO);
    self.item.button.image = self.icon;
    [self.item.button setAccessibilityLabel:@"Silicon"];
    self.item.button.toolTip = @"Silicon";
    self.item.button.target = self;
    self.item.button.action = @selector(togglePanel:);
    self.actions = @[ @"Capture Region", @"Capture Window", @"Capture Main Display" ];
    // Test apps have an isolated identity and never touch hotkeys or the capture folder.
    if ([NSBundle.mainBundle.bundleIdentifier hasPrefix:@"org.silicon.fixture."]) {
        [self startUpdates];
        NSLog(@"Fixture updater: %@", self.updater.mode);
        return;
    }
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--idle-check"]) {
        // Include the loaded updater in idle measurements without real checks or user defaults.
        NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
        NSMutableDictionary *args = [[defaults volatileDomainForName:NSArgumentDomain] mutableCopy];
        args[@"SUEnableAutomaticChecks"] = @NO;
        [defaults removeVolatileDomainForName:NSArgumentDomain];
        [defaults setVolatileDomain:args forName:NSArgumentDomain];
        [self startUpdates];
        self.item.button.enabled = NO;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 130 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{
                         [NSApp terminate:nil];
                       });
        return;
    }

    if (![self.preferences boolForKey:@"CompletedGuideV1"]) {
        [self welcome];
        [self.preferences setBool:YES forKey:@"CompletedGuideV1"];
        [self rememberBuild];
    } else if (CGPreflightScreenCaptureAccess())
        [self rememberBuild];
    [self scheduleCleanup];
    [self startUpdates];
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--request-screen-access"] &&
        !CGPreflightScreenCaptureAccess()) {
        self.asked = YES;
        CGRequestScreenCaptureAccess();
    }
    EventTypeSpec event = {kEventClassKeyboard, kEventHotKeyPressed};
    if (InstallApplicationEventHandler(keyPressed, 1, &event, (__bridge void *)self, NULL) == noErr)
        [self bind];
    else
        message(@"Global shortcuts are unavailable. Use the capture menu.");
}
- (NSString *)build {
    return [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleVersion"] ?: @"";
}
// The last build that had access, or that was installed fresh.
- (void)rememberBuild {
    [self.preferences setObject:self.build forKey:@"AccessBuild"];
}
// After an update macOS can keep showing Silicon as allowed while refusing the new copy. Its own
// prompt does not appear then, so offer the reset instead.
- (BOOL)updatedSinceAccess {
    return ![[self.preferences stringForKey:@"AccessBuild"] isEqual:self.build];
}
- (void)permission:(id)sender {
    BOOL allowed = CGPreflightScreenCaptureAccess();
    if (allowed) {
        [self rememberBuild];
        message(@"Screen recording access is enabled for this build of Silicon.");
        return;
    }
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"This copy of Silicon needs screen recording access.";
    alert.informativeText = @"In Privacy & Security → Screen & System Audio Recording, allow "
                            @"Silicon. If it’s already enabled, choose Repair Access to reset the "
                            @"old entry. Quit and reopen Silicon after the change.";
    [alert addButtonWithTitle:@"Open Settings"];
    [alert addButtonWithTitle:@"Show App in Finder"];
    [alert addButtonWithTitle:@"Repair Access…"];
    [alert addButtonWithTitle:@"Cancel"];
    [NSApp activateIgnoringOtherApps:YES];
    NSModalResponse answer = [alert runModal];
    if (answer == NSAlertFirstButtonReturn)
        [NSWorkspace.sharedWorkspace
            openURL:[NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?"
                                         @"Privacy_ScreenCapture"]];
    else if (answer == NSAlertSecondButtonReturn)
        [NSWorkspace.sharedWorkspace
            activateFileViewerSelectingURLs:@[ NSBundle.mainBundle.bundleURL ]];
    else if (answer == NSAlertThirdButtonReturn)
        [self repairAccess];
}

static NSArray<NSString *> *resetArguments(NSString *identifier) {
    if (![identifier isEqual:@"com.github.gunter1235.silicon"])
        return nil;
    return @[ @"reset", @"ScreenCapture", identifier ];
}

- (NSAlert *)repairAlert {
    BOOL updated = self.updatedSinceAccess;
    NSAlert *alert = [NSAlert new];
    alert.messageText = updated ? @"Silicon was updated. Allow screen recording again?"
                                : @"Reset Silicon’s Screen Recording permission?";
    alert.informativeText =
        updated ? @"macOS doesn’t recognize this copy yet, even if Silicon still looks enabled in "
                  @"System Settings. This removes only Silicon’s old Screen Recording entry, then "
                  @"asks macOS for access. Turn Silicon on, then quit and reopen it if asked."
                : @"Use this if an older copy of Silicon is still listed. Only Silicon’s Screen "
                  @"Recording entry will be removed. You’ll need to authorize this copy again in "
                  @"System Settings.";
    [alert addButtonWithTitle:@"Cancel"];
    [alert addButtonWithTitle:@"Reset and Request Access"];
    return alert;
}

- (void)repairAccess {
    if (CGPreflightScreenCaptureAccess() || self.updateBusy)
        return;
    NSAlert *alert = [self repairAlert];
    [NSApp activateIgnoringOtherApps:YES];
    if (alert.runModal != NSAlertSecondButtonReturn || CGPreflightScreenCaptureAccess())
        return;
    NSArray *arguments = resetArguments(NSBundle.mainBundle.bundleIdentifier);
    if (!arguments)
        return;
    NSTask *reset = [NSTask new];
    reset.executableURL = [NSURL fileURLWithPath:@"/usr/bin/tccutil"];
    reset.arguments = arguments;
    reset.terminationHandler = ^(NSTask *task) {
      dispatch_async(dispatch_get_main_queue(), ^{
        if (task.terminationStatus != 0) {
            message(@"Couldn’t reset access. Remove Silicon from Screen Recording in System "
                    @"Settings, then reopen Silicon.");
            return;
        }
        self.asked = YES;
        if (!CGRequestScreenCaptureAccess())
            message(@"Enable Silicon in System Settings → Privacy & Security → Screen Recording. "
                    @"Quit and reopen Silicon if asked.");
      });
    };
    if (![reset launchAndReturnError:nil])
        message(@"Couldn’t start the permission reset. Remove the old Silicon entry in System "
                @"Settings.");
}
- (void)selectAge:(NSPopUpButton *)menu {
    self.customDays.enabled = menu.selectedTag == -1;
}
- (void)cleanupSettings:(id)sender {
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Automatic cleanup";
    alert.informativeText =
        @"Move expired Silicon captures in the current folder to Trash on "
        @"saving this setting, at launch and daily. Pinned captures, edited copies and "
        @"unmarked files stay. Cleanup waits while Studio is open.";
    NSView *row = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 315, 34)];
    NSPopUpButton *choices = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 2, 165, 28)
                                                        pullsDown:NO];
    NSInteger days = [self.preferences integerForKey:@"KeepDays"];
    for (NSNumber *n in @[ @0, @7, @14, @30, @90, @(-1) ]) {
        NSInteger d = n.integerValue;
        [choices addItemWithTitle:d == 0  ? @"Keep forever"
                                  : d < 0 ? @"Custom…"
                                          : [NSString stringWithFormat:@"%ld days", (long)d]];
        choices.lastItem.tag = d;
    }
    if (![choices selectItemWithTag:days])
        [choices selectItemWithTag:-1];
    self.customDays = [NSTextField textFieldWithString:@(days > 0 ? days : 30).stringValue];
    self.customDays.frame = NSMakeRect(174, 5, 76, 24);
    self.customDays.accessibilityLabel = @"Custom days";
    NSTextField *label = [NSTextField labelWithString:@"days"];
    label.frame = NSMakeRect(256, 7, 54, 20);
    choices.target = self;
    choices.action = @selector(selectAge:);
    [self selectAge:choices];
    [row addSubview:choices];
    [row addSubview:self.customDays];
    [row addSubview:label];
    alert.accessoryView = row;
    [alert addButtonWithTitle:@"Save"];
    [alert addButtonWithTitle:@"Cancel"];
    [alert addButtonWithTitle:@"Delete All…"];
    [NSApp activateIgnoringOtherApps:YES];
    NSModalResponse answer;
    while ((answer = [alert runModal]) == NSAlertFirstButtonReturn) {
        NSInteger selected = choices.selectedTag;
        if (selected == -1) {
            NSString *text = self.customDays.stringValue;
            selected = text.integerValue;
            if (selected < 1 || selected > 36500 ||
                [text rangeOfCharacterFromSet:NSCharacterSet.decimalDigitCharacterSet.invertedSet]
                        .location != NSNotFound) {
                message(@"Enter a whole number from 1 to 36,500 days.");
                continue;
            }
        }
        [self.preferences setInteger:selected forKey:@"KeepDays"];
        [self scheduleCleanup];
        break;
    }
    self.customDays = nil;
    if (answer == NSAlertThirdButtonReturn)
        [self deleteAll];
}
// Cancel is the default, so Return never deletes anything.
- (BOOL)confirm:(NSString *)title detail:(NSString *)detail {
    NSAlert *alert = [NSAlert new];
    alert.alertStyle = NSAlertStyleWarning;
    alert.messageText = title;
    alert.informativeText = detail;
    [alert addButtonWithTitle:@"Cancel"];
    NSButton *move = [alert addButtonWithTitle:@"Move to Trash"];
    move.hasDestructiveAction = YES;
    [NSApp activateIgnoringOtherApps:YES];
    return [alert runModal] == NSAlertSecondButtonReturn;
}
- (void)report:(NSString *)text {
    message(text);
}
- (void)deleteAll {
    if (self.cleaning) {
        [self report:@"Cleanup is already running. Try again in a moment."];
        return;
    }
    NSError *error = nil;
    NSMutableArray *urls = [NSMutableArray array];
    NSUInteger pinned = 0;
    for (NSURL *url in libraryFiles([NSURL fileURLWithPath:self.folder isDirectory:YES], &error)) {
        CaptureMarker m;
        if (readCapture(url, &m) && m.pinned)
            pinned++;
        else
            [urls addObject:url];
    }
    if (error || !urls.count) {
        [self report:error ? error.localizedDescription : @"There are no screenshots to delete."];
        return;
    }
    NSString *title = [NSString stringWithFormat:@"Are you sure you want to delete %lu image%@?",
                                                 urls.count, urls.count == 1 ? @"" : @"s"];
    NSString *detail = [NSString
        stringWithFormat:@"Every PNG, JPEG and HEIC in %@ moves to Trash, including edited copies "
                         @"and images from other apps. Subfolders stay.%@ You can restore files "
                         @"from Trash until you empty it.",
                         self.folder.stringByAbbreviatingWithTildeInPath,
                         pinned ? [NSString stringWithFormat:@" %lu pinned stay%@.", pinned,
                                                             pinned == 1 ? @"s" : @""]
                                : @""];
    if ([self confirm:title detail:detail])
        [self moveAll:urls];
}
- (void)moveAll:(NSArray<NSURL *> *)urls {
    self.cleaning = YES;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      NSUInteger failed = 0;
      for (NSURL *url in urls)
          @autoreleasepool {
              failed += ![self moveToTrash:url];
          }
      dispatch_async(dispatch_get_main_queue(), ^{
        self.cleaning = NO;
        [self reloadHistory];
        if (failed)
            [self report:[NSString stringWithFormat:@"%lu of %lu could not be moved to Trash and "
                                                    @"stayed in place.",
                                                    failed, urls.count]];
      });
    });
}
- (void)removeFiles:(NSArray<NSURL *> *)urls {
    if (!urls.count || self.cleaning)
        return;
    if (urls.count > 1 &&
        ![self confirm:[NSString stringWithFormat:@"Move %lu images to Trash?", urls.count]
                detail:@"You can restore them from Trash."])
        return;
    [self moveAll:urls];
}
// The clicked row, or the whole selection when the click landed inside it.
- (NSArray<NSURL *> *)historyTargets {
    if (!self.gridScroll.hidden)
        return chosenFiles(self.grid, self.files);
    NSInteger row = self.table.clickedRow;
    NSIndexSet *rows = self.table.selectedRowIndexes;
    if (row >= 0 && ![rows containsIndex:row])
        rows = [NSIndexSet indexSetWithIndex:row];
    return rows.lastIndex == NSNotFound || rows.lastIndex >= self.files.count
               ? @[]
               : [self.files objectsAtIndexes:rows];
}
- (void)removeHistory:(id)sender {
    [self removeFiles:self.historyTargets];
}
- (void)removeRow:(NSButton *)sender {
    NSInteger row = [self.table rowForView:sender];
    if (row >= 0 && row < self.files.count)
        [self removeFiles:@[ self.files[row] ]];
}
- (void)editHistory:(id)sender {
    NSURL *url = self.historyTargets.firstObject;
    if (url)
        [self openStudio:url];
}
- (void)showHistory:(id)sender {
    if (self.historyTargets.count)
        [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:self.historyTargets];
}
- (void)browse:(id)sender {
    [self openStudio:nil];
}
- (BOOL)reveal:(NSURL *)folder {
    return [NSWorkspace.sharedWorkspace openURL:folder];
}
- (void)openFolder:(id)sender {
    BOOL directory = NO;
    if (![NSFileManager.defaultManager fileExistsAtPath:self.folder isDirectory:&directory] ||
        !directory || ![self reveal:[NSURL fileURLWithPath:self.folder isDirectory:YES]])
        [self report:@"The screenshot folder is unavailable. Reconnect its drive or choose another "
                     @"folder."];
}
// Shown only after the file is saved, so neither effect can appear in the image.
- (void)confirmCapture:(NSInteger)mode {
    NSUInteger request = ++self.confirmation;
    NSImage *check = [NSImage imageWithSystemSymbolName:@"checkmark.circle.fill"
                               accessibilityDescription:@"Screenshot saved"];
    self.item.button.image = check;
    NSAccessibilityPostNotificationWithUserInfo(
        NSApp, NSAccessibilityAnnouncementRequestedNotification,
        @{NSAccessibilityAnnouncementKey : @"Screenshot saved"});
    if (mode == 2)
        [self flash];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 1.5 * NSEC_PER_SEC), dispatch_get_main_queue(),
                   ^{
                     if (request == self.confirmation)
                         self.item.button.image = self.icon;
                   });
}
// The first screen is the main display, the one a full-screen capture records.
- (void)flash {
    NSScreen *screen = NSScreen.screens.firstObject;
    if (!screen)
        return;
    NSPanel *flash = [[NSPanel alloc]
        initWithContentRect:screen.frame
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                    backing:NSBackingStoreBuffered
                      defer:NO];
    flash.releasedWhenClosed = NO;
    flash.backgroundColor = NSColor.whiteColor;
    flash.alphaValue = .45;
    flash.level = NSScreenSaverWindowLevel;
    flash.ignoresMouseEvents = YES;
    flash.sharingType = NSWindowSharingNone;
    flash.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                               NSWindowCollectionBehaviorFullScreenAuxiliary;
    [flash orderFrontRegardless];
    [NSAnimationContext
        runAnimationGroup:^(NSAnimationContext *context) {
          context.duration = .35;
          flash.animator.alphaValue = 0;
        }
        completionHandler:^{
          [flash close];
        }];
}
- (void)scheduleCleanup {
    [self.cleanupTimer invalidate];
    self.cleanupTimer = nil;
    if ([self.preferences integerForKey:@"KeepDays"] <= 0)
        return;
    [self sweep];
    self.cleanupTimer = [NSTimer scheduledTimerWithTimeInterval:86400
                                                        repeats:YES
                                                          block:^(NSTimer *timer) {
                                                            [self sweep];
                                                          }];
    self.cleanupTimer.tolerance = 300;
}
- (BOOL)moveToTrash:(NSURL *)url {
    return [NSFileManager.defaultManager trashItemAtURL:url resultingItemURL:nil error:nil];
}
- (void)sweep {
    NSInteger days = [self.preferences integerForKey:@"KeepDays"];
    if (days <= 0 || self.studio.running || self.cleaning)
        return;
    NSString *folder = self.folder;
    self.cleaning = YES;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
      NSFileManager *fm = NSFileManager.defaultManager;
      NSArray *files = [fm contentsOfDirectoryAtURL:[NSURL fileURLWithPath:folder isDirectory:YES]
                         includingPropertiesForKeys:@[]
                                            options:NSDirectoryEnumerationSkipsHiddenFiles
                                              error:nil];
      uint64_t now = (uint64_t)NSDate.date.timeIntervalSince1970;
      for (NSURL *url in files)
          @autoreleasepool {
              CaptureMarker m;
              if (!readCapture(url, &m) || m.pinned || !silicon_expired(m.seconds, now, days))
                  continue;
              __block BOOL stop;
              dispatch_sync(dispatch_get_main_queue(), ^{
                stop = self.studio.running || ![self.folder isEqual:folder] ||
                       [self.preferences integerForKey:@"KeepDays"] != days;
              });
              if (stop)
                  break;
              CaptureMarker check;
              if (readCapture(url, &check) && !memcmp(&check, &m, sizeof m)) {
                  if (![self moveToTrash:url])
                      NSLog(@"Silicon could not move an expired capture to Trash. It was left in "
                            @"place.");
              }
          }
      dispatch_async(dispatch_get_main_queue(), ^{
        self.cleaning = NO;
      });
    });
}
- (void)quit:(id)sender {
    if (self.updater.installPending && self.updateBusy) {
        message(@"An update is ready. Finish capturing and close Studio before quitting to install it.");
        return;
    }
    [NSApp terminate:nil];
}
- (NSAlert *)guide {
    NSArray *letters = [self.preferences arrayForKey:@"CaptureKeys"] ?: @[ @"S", @"W", @"G" ];
    NSAlert *alert = [NSAlert new];
    alert.icon = NSApp.applicationIconImage;
    alert.messageText = @"Welcome to Silicon";
    alert.informativeText =
        @"Look for the camera in your menu bar. Here’s how to get your first screenshot.";
    NSView *guide = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 365, 438)];
    NSArray *icons = @[ @"viewfinder", @"doc.on.clipboard", @"cursorarrow.motionlines", @"folder" ];
    NSArray *titles =
        @[ @"Capture a region", @"Paste or drag", @"Edit in Studio", @"Save screenshots in" ];
    NSArray *lines = @[
        [NSString stringWithFormat:@"Press ⌥⌘%@ and drag. Use ⌥⌘%@ for a window or ⌥⌘%@ for the "
                                   @"main display. Allow screen recording if asked.",
                                   letters[0], letters[1], letters[2]],
        @"Press ⌘V to paste. For file uploads, click the camera and drag one of your last three shots.",
        @"Double-click a recent shot to annotate it. Open History for older shots. Save Copy keeps the original.",
        self.folder.stringByAbbreviatingWithTildeInPath
    ];
    for (int i = 0; i < 4; i++) {
        CGFloat y = 415 - i * 79;
        NSImageView *icon =
            [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:icons[i]
                                                      accessibilityDescription:nil]];
        icon.contentTintColor = NSColor.systemOrangeColor;
        icon.frame = NSMakeRect(0, y - 2, 24, 24);
        [guide addSubview:icon];
        caption(guide, titles[i], NSMakeRect(34, y, 326, 20), 14, YES);
        NSTextField *line = caption(guide, lines[i], NSMakeRect(34, y - 53, 326, 52), 13, NO);
        if (i < 3) {
            line.lineBreakMode = NSLineBreakByWordWrapping;
            line.cell.wraps = YES;
            line.usesSingleLineMode = NO;
        } else {
            line.frame = NSMakeRect(34, y - 22, 326, 20);
            line.toolTip = self.folder;
        }
    }
    caption(guide, @"Choose your region style", NSMakeRect(34, 125, 326, 20), 14, YES);
    NSView *styles = [self styleCards];
    styles.frameOrigin = NSMakePoint(31, 8);
    [guide addSubview:styles];
    alert.accessoryView = guide;
    [alert addButtonWithTitle:@"Use This Folder"];
    [alert addButtonWithTitle:@"Choose Folder…"];
    return alert;
}
- (BOOL)siliconStyle {
    return [[self.preferences stringForKey:@"RegionStyle"] isEqual:@"silicon"];
}
// Two pictures that behave like radio buttons. The choice applies immediately.
- (NSView *)styleCards {
    NSView *row = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 328, 104)];
    for (int i = 0; i < 2; i++) {
        StyleCard *card = [[StyleCard alloc] initWithFrame:NSMakeRect(i * 170, 0, 154, 102)];
        [card setButtonType:NSButtonTypeRadio];
        card.image = stylePreview(i);
        card.title = i ? @"Silicon" : @"macOS";
        card.tag = i;
        card.target = self;
        card.action = @selector(pickStyle:);
        card.state = self.siliconStyle == i;
        card.accessibilityLabel = i ? @"Silicon region style" : @"macOS region style";
        [row addSubview:card];
    }
    return row;
}
- (void)pickStyle:(StyleCard *)card {
    [self.preferences setObject:card.tag ? @"silicon" : @"system" forKey:@"RegionStyle"];
    for (StyleCard *other in card.superview.subviews)
        other.state = other == card;
}
- (void)regionStyle:(id)sender {
    NSString *before = [self.preferences stringForKey:@"RegionStyle"];
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Region style";
    alert.informativeText = @"Choose how Capture Region looks. Silicon dims the screen and shows "
                            @"the size in orange. Press Space in the macOS style to pick a window.";
    alert.accessoryView = [self styleCards];
    [alert addButtonWithTitle:@"Done"];
    [alert addButtonWithTitle:@"Cancel"];
    [NSApp activateIgnoringOtherApps:YES];
    if ([alert runModal] == NSAlertFirstButtonReturn)
        return;
    if (before)
        [self.preferences setObject:before forKey:@"RegionStyle"];
    else
        [self.preferences removeObjectForKey:@"RegionStyle"];
}
- (void)welcome {
    NSAlert *alert = [self guide];
    [NSApp activateIgnoringOtherApps:YES];
    while (YES) {
        NSString *path =
            [alert runModal] == NSAlertFirstButtonReturn ? self.folder : [self pickFolder];
        if (path && [self saveFolder:path])
            return;
    }
}
- (NSString *)pickFolder {
    NSOpenPanel *p = [NSOpenPanel openPanel];
    p.canChooseDirectories = YES;
    p.canChooseFiles = NO;
    p.canCreateDirectories = YES;
    p.allowsMultipleSelection = NO;
    p.prompt = @"Use Folder";
    p.message = @"Choose where Silicon saves screenshots and looks for Studio history.";
    p.directoryURL = [NSURL fileURLWithPath:self.folder isDirectory:YES];
    [NSApp activateIgnoringOtherApps:YES];
    return [p runModal] == NSModalResponseOK ? p.URL.path : nil;
}
- (void)choose:(id)sender {
    NSString *path = [self pickFolder];
    if (path && [self saveFolder:path])
        [self sweep];
}
- (NSUserDefaults *)preferences {
    return NSUserDefaults.standardUserDefaults;
}
- (BOOL)saveFolder:(NSString *)path {
    if (![self prepareFolder:path])
        return NO;
    self.folder = path;
    [[self preferences] setObject:path forKey:@"CaptureFolder"];
    return YES;
}
- (BOOL)prepareFolder:(NSString *)path {
    NSError *error = nil;
    NSFileManager *fm = NSFileManager.defaultManager;
    if (![fm createDirectoryAtPath:path
            withIntermediateDirectories:YES
                             attributes:nil
                                  error:&error] ||
        ![fm isWritableFileAtPath:path] || ![fm isReadableFileAtPath:path]) {
        message(error.localizedDescription ?: @"Choose a folder Silicon can read and write.");
        return NO;
    }
    return YES;
}
- (void)dismissPanel {
    if (self.outside)
        [NSEvent removeMonitor:self.outside];
    if (self.local)
        [NSEvent removeMonitor:self.local];
    self.local = nil;
    self.outside = nil;
    [self.panel orderOut:nil];
    self.panel = nil;
    [self watchLibrary];
}
- (void)presentPanel {
    [self.panel orderFrontRegardless];
}
- (void)presentLibrary {
    [NSApp activateIgnoringOtherApps:YES];
    [self.library makeKeyAndOrderFront:nil];
}
- (void)togglePanel:(id)sender {
    if (self.panel) {
        [self dismissPanel];
        return;
    }
    if (NSApp.modalWindow)
        return;
    NSStatusBarButton *button = self.item.button;
    NSRect anchor = [button.window convertRectToScreen:[button convertRect:button.bounds
                                                                    toView:nil]];
    NSRect frame = button.window.screen.visibleFrame;
    CGFloat x = MAX(NSMinX(frame) + 5, MIN(NSMaxX(frame) - 345, NSMidX(anchor) - 170));
    NSString *version = self.updater.offered;
    CGFloat extra = version ? 38 : 0;
    NSPanel *panel = [[NSPanel alloc]
        initWithContentRect:NSMakeRect(x, NSMinY(anchor) - 319 - extra, 340, 316 + extra)
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                    backing:NSBackingStoreBuffered
                      defer:NO];
    panel.level = NSPopUpMenuWindowLevel;
    panel.hidesOnDeactivate = NO;
    panel.opaque = NO;
    panel.backgroundColor = NSColor.clearColor;
    panel.hasShadow = YES;
    panel.collectionBehavior =
        NSWindowCollectionBehaviorMoveToActiveSpace | NSWindowCollectionBehaviorFullScreenAuxiliary;
    self.panel = panel;
    NSVisualEffectView *v = [[NSVisualEffectView alloc] initWithFrame:panel.contentView.bounds];
    v.material = NSVisualEffectMaterialMenu;
    v.state = NSVisualEffectStateActive;
    v.wantsLayer = YES;
    v.layer.cornerRadius = 16;
    v.layer.masksToBounds = YES;
    panel.contentView = v;
    if (version) {
        PanelAction *update =
            panelAction(v, [NSString stringWithFormat:@"Install Silicon %@…", version],
                        @"arrow.down.circle.fill", NSMakeRect(8, 311, 324, 30), self,
                        @selector(installUpdate:));
        update.normalTint = update.contentTintColor = NSColor.controlAccentColor;
    }
    NSArray *symbols = @[ @"viewfinder", @"macwindow", @"display" ];
    NSArray *letters = [self.preferences arrayForKey:@"CaptureKeys"] ?: @[ @"S", @"W", @"G" ];
    for (int i = 0; i < 3; i++) {
        CGFloat y = 274 - i * 32;
        PanelAction *capture = panelAction(v, self.actions[i], symbols[i],
                                           NSMakeRect(8, y, 324, 30), self, @selector(start:));
        capture.tag = i;
        if (bindings[i]) {
            capture.shortcut = [@"⌥⌘" stringByAppendingString:letters[i]];
            capture.accessibilityHelp = capture.shortcut;
        }
    }
    for (NSNumber *y in @[ @205, @80 ]) {
        NSBox *line = [[NSBox alloc] initWithFrame:NSMakeRect(16, y.doubleValue, 308, 1)];
        line.boxType = NSBoxSeparator;
        [v addSubview:line];
    }
    caption(v, @"Recent", NSMakeRect(16, 177, 80, 20), 13, YES);
    caption(v, @"Drag to share · Double-click to edit", NSMakeRect(97, 178, 227, 18), 12, NO)
        .alignment = NSTextAlignmentRight;
    panelAction(v, @"History", @"clock", NSMakeRect(8, 43, 324, 31), self, @selector(history:));
    panelAction(v, @"Settings", @"gearshape", NSMakeRect(8, 10, 211, 31), self,
                @selector(settings:));
    panelAction(v, @"Quit Silicon", nil, NSMakeRect(221, 10, 111, 31), self, @selector(quit:));
    __weak SiliconMenu *weak = self;
    NSEventMask clicks = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown;
    self.outside = [NSEvent addGlobalMonitorForEventsMatchingMask:clicks
                                                          handler:^(NSEvent *event) {
                                                            if (!weak.busy)
                                                                [weak dismissPanel];
                                                          }];
    self.local = [NSEvent
        addLocalMonitorForEventsMatchingMask:clicks | NSEventMaskKeyDown
                                     handler:^NSEvent *(NSEvent *event) {
                                       if (event.type == NSEventTypeKeyDown) {
                                           if (event.keyCode == kVK_Escape) {
                                               [weak dismissPanel];
                                               return nil;
                                           }
                                       } else if (event.window != weak.panel &&
                                                  event.window != weak.item.button.window &&
                                                  !weak.busy)
                                           [weak dismissPanel];
                                       return event;
                                     }];
    [self presentPanel];
    [self watchLibrary];
    [self loadRecents];
}
- (void)loadRecents {
    NSView *parent = self.panel.contentView;
    if (!parent)
        return;
    for (RecentTile *tile in self.strip.subviews)
        if ([tile isKindOfClass:RecentTile.class] && tile.dragging)
            return;
    [self.strip removeFromSuperview];
    NSView *strip = [[NSView alloc] initWithFrame:NSMakeRect(16, 92, 308, 80)];
    self.strip = strip;
    [parent addSubview:strip];
    NSURL *folder = [NSURL fileURLWithPath:self.folder isDirectory:YES];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      NSError *error = nil;
      NSArray *files = libraryFiles(folder, &error);
      NSMutableArray *images = [NSMutableArray array], *urls = [NSMutableArray array];
      for (NSURL *url in files) {
          NSImage *image = thumbnail(url);
          if (image) {
              [images addObject:image];
              [urls addObject:url];
          }
          if (images.count == 3)
              break;
      }
      dispatch_async(dispatch_get_main_queue(), ^{
        if (strip != self.strip || !self.panel)
            return;
        [self fillStrip:strip files:urls images:images error:error];
      });
    });
}
- (void)fillStrip:(NSView *)strip
            files:(NSArray *)files
           images:(NSArray *)images
            error:(NSError *)error {
    if (!files.count) {
        caption(strip,
                error ? @"Folder unavailable. Check Settings."
                      : @"Your next capture will appear here.",
                NSMakeRect(0, 30, 308, 22), 13, NO)
            .alignment = NSTextAlignmentCenter;
    }
    __weak SiliconMenu *weak = self;
    for (NSUInteger i = 0; i < MIN(files.count, 3); i++) {
        RecentTile *tile = [[RecentTile alloc] initWithFrame:NSMakeRect(i * 105, 1, 98, 78)];
        tile.file = files[i];
        tile.image = images[i];
        tile.imageScaling = NSImageScaleProportionallyUpOrDown;
        tile.wantsLayer = YES;
        tile.layer.cornerRadius = 7;
        tile.layer.masksToBounds = YES;
        tile.layer.backgroundColor = [NSColor.labelColor colorWithAlphaComponent:0.08].CGColor;
        tile.accessibilityLabel = tile.file.lastPathComponent;
        tile.toolTip = [tile.file.lastPathComponent
            stringByAppendingString:@"\n⌘-click to select several, then drag"];
        tile.edit = ^(NSURL *url) {
          [weak openStudio:url];
        };
        tile.finishDrag = ^{
          [weak dismissPanel];
        };
        trackHover(tile);
        [strip addSubview:tile];
    }
}
- (void)history:(id)sender {
    [self showPage:NO];
}
- (void)settings:(id)sender {
    [self showPage:YES];
}
- (void)checkUpdate:(NSButton *)sender {
    if (!self.updater)
        checkMacUpdate(sender);
    else if (self.updateBusy)
        message(@"Finish capturing and close Studio before checking for an update.");
    else
        [self.updater checkNow];
}
// Sits in the title bar, so it stays in the corner on both pages.
- (void)addThemeSwitch {
    NSArray *names = @[ @"Match the Mac", @"Light", @"Dark" ],
            *symbols = @[ @"display", @"sun.max", @"moon" ];
    NSMutableArray *images = [NSMutableArray array];
    for (int i = 0; i < 3; i++)
        [images addObject:[NSImage imageWithSystemSymbolName:symbols[i]
                                    accessibilityDescription:names[i]]];
    NSSegmentedControl *themes =
        [NSSegmentedControl segmentedControlWithImages:images
                                          trackingMode:NSSegmentSwitchTrackingSelectOne
                                                target:self
                                                action:@selector(pickTheme:)];
    themes.controlSize = NSControlSizeSmall;
    themes.accessibilityLabel = @"Theme";
    for (int i = 0; i < 3; i++) {
        [themes setWidth:28 forSegment:i];
        [themes setToolTip:names[i] forSegment:i];
    }
    themes.selectedSegment = savedTheme();
    [themes sizeToFit];
    NSSize size = themes.frame.size;
    NSView *box = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, size.width + 10, 28)];
    [themes setFrameOrigin:NSMakePoint(0, (28 - size.height) / 2)];
    themes.autoresizingMask = NSViewMinYMargin | NSViewMaxYMargin;
    [box addSubview:themes];
    NSTitlebarAccessoryViewController *corner = [NSTitlebarAccessoryViewController new];
    corner.layoutAttribute = NSLayoutAttributeRight;
    corner.view = box;
    [self.library addTitlebarAccessoryViewController:corner];
}
- (void)pickTheme:(NSSegmentedControl *)themes {
    [self.preferences setInteger:themes.selectedSegment forKey:themeKey];
    applyTheme();
}
- (void)showPage:(BOOL)settings {
    [self dismissPanel];
    if (!self.library) {
        self.library = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(0, 0, 714, 474)
                      styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                NSWindowStyleMaskMiniaturizable
                        backing:NSBackingStoreBuffered
                          defer:NO];
        self.library.releasedWhenClosed = NO;
        self.library.delegate = self;
        [self addThemeSwitch];
        [self.library center];
    }
    self.library.title = settings ? @"Silicon — Settings" : @"Silicon — History";
    self.table = nil;
    self.grid = nil;
    self.listScroll = self.gridScroll = nil;
    self.files = nil;
    NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 714, 474)];
    self.library.contentView = root;
    NSVisualEffectView *side =
        [[NSVisualEffectView alloc] initWithFrame:NSMakeRect(0, 0, 160, 474)];
    side.material = NSVisualEffectMaterialSidebar;
    [root addSubview:side];
    caption(side, @"Silicon", NSMakeRect(18, 418, 128, 30), 21, YES);
    for (int i = 0; i < 2; i++) {
        BOOL active = (i == settings);
        NSButton *nav = rowButton(side, i ? @"Settings" : @"History", i ? @"gearshape" : @"clock",
                                  NSMakeRect(18, 367 - 39 * i, 130, 34), self,
                                  i ? @selector(settings:) : @selector(history:));
        if (active)
            nav.contentTintColor = NSColor.controlAccentColor;
    }
    self.updateButton = rowButton(side, @"Update", @"arrow.triangle.2.circlepath",
                                  NSMakeRect(18, 36, 130, 34), self, @selector(checkUpdate:));
    [self labelUpdate];
    NSString *tag = [NSBundle.mainBundle objectForInfoDictionaryKey:@"SiliconReleaseTag"];
    NSString *version = macVersion(tag) ? [tag substringFromIndex:7] : @"Development";
    caption(side, version, NSMakeRect(20, 15, 136, 18), 11, NO).textColor = NSColor.secondaryLabelColor;
    caption(root, settings ? @"Settings" : @"History", NSMakeRect(186, 416, 480, 34), 23, YES);
    if (settings) {
        NSArray *letters = [self.preferences arrayForKey:@"CaptureKeys"] ?: @[ @"S", @"W", @"G" ];
        NSInteger days = [self.preferences integerForKey:@"KeepDays"];
        NSArray *titles = @[
            @"Screenshot folder", @"Capture shortcuts", @"Automatic cleanup", @"Screen recording",
            @"Getting started", @"Region style", @"Mac updates"
        ];
        NSArray *details = @[
            self.folder.stringByAbbreviatingWithTildeInPath,
            [@"⌥⌘" stringByAppendingString:[letters componentsJoinedByString:@"   ⌥⌘"]],
            days ? [NSString stringWithFormat:@"Move to Trash after %ld days", (long)days]
                 : @"Keep forever",
            CGPreflightScreenCaptureAccess() ? @"Allowed" : @"Access required to capture",
            @"Learn how to capture, edit and share",
            self.siliconStyle ? @"Silicon" : @"macOS", self.updater.mode ?: @"Manual checks only"
        ];
        NSArray *buttons = @[
            @"Choose Folder…", @"Shortcuts…", @"Cleanup…", @"Check Access…", @"Show Guide",
            @"Choose Style…", @"Updates…"
        ];
        NSArray *order = self.updater ? @[ @0, @1, @5, @2, @3, @6, @4 ] : @[ @0, @1, @5, @2, @3, @4 ];
        for (NSUInteger slot = 0; slot < order.count; slot++) {
            int i = [order[slot] intValue];
            CGFloat y = 349 - slot * (self.updater ? 54.0 : 64.0);
            caption(root, titles[i], NSMakeRect(188, y + 17, 330, 22), 15, YES);
            caption(root, details[i], NSMakeRect(188, y - 6, i ? 330 : 300, 21), 13, NO).toolTip =
                details[i];
            actionButton(root, buttons[i], NSMakeRect(534, y, 156, 32), self, @selector(setting:))
                .tag = i;
        }
        NSButton *open =
            [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"arrow.up.forward.square"
                                                accessibilityDescription:@"Open in Finder"]
                               target:self
                               action:@selector(openFolder:)];
        open.frame = NSMakeRect(496, 349, 34, 32);
        open.toolTip = open.accessibilityLabel = @"Open in Finder";
        [root addSubview:open];
    } else {
        self.hint = caption(root, @"", NSMakeRect(188, 390, 300, 22), 13, NO);
        self.layout = layoutSwitch(self, @selector(switchLayout:), @"List", @"list.bullet");
        self.layout.frame = NSMakeRect(606, 421, 86, 28);
        [root addSubview:self.layout];
        NSButton *all = actionButton(root, @"Select All", NSMakeRect(378, 388, 108, 32), self,
                                     @selector(selectPictures:));
        NSButton *trash = actionButton(root, @"Delete", NSMakeRect(494, 388, 78, 32), self,
                                       @selector(removeHistory:));
        self.gridButtons = @[ all, trash ];
        actionButton(root, @"Open Studio", NSMakeRect(580, 388, 112, 32), self, @selector(browse:));
        LibraryTable *table = [LibraryTable new];
        table.allowsMultipleSelection = YES;
        __weak SiliconMenu *owner = self;
        table.onDelete = ^{
          // The keyboard acts on the selection, wherever the last click was.
          NSIndexSet *rows = owner.table.selectedRowIndexes;
          if (rows.count && rows.lastIndex < owner.files.count)
              [owner removeFiles:[owner.files objectsAtIndexes:rows]];
        };
        NSMenu *menu = [NSMenu new];
        [menu addItemWithTitle:@"Edit in Studio" action:@selector(editHistory:) keyEquivalent:@""];
        [menu addItemWithTitle:@"Show in Finder" action:@selector(showHistory:) keyEquivalent:@""];
        [menu addItem:NSMenuItem.separatorItem];
        [menu addItemWithTitle:@"Move to Trash" action:@selector(removeHistory:) keyEquivalent:@""];
        for (NSMenuItem *entry in menu.itemArray)
            entry.target = self;
        table.menu = menu;
        self.table = table;
        table.headerView = nil;
        table.rowHeight = 92;
        table.dataSource = self;
        table.delegate = self;
        table.target = self;
        table.doubleAction = @selector(editRow:);
        NSTableColumn *col = [[NSTableColumn alloc] initWithIdentifier:@"Capture"];
        col.width = 478;
        [table addTableColumn:col];
        [table setDraggingSourceOperationMask:NSDragOperationCopy forLocal:NO];
        NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(186, 22, 504, 356)];
        scroll.documentView = table;
        scroll.hasVerticalScroller = YES;
        [root addSubview:scroll];
        self.listScroll = scroll;
        self.grid = libraryGrid(self, @selector(openPicture:), 148, 32);
        self.grid.menu = menu;
        self.grid.onSelect = ^{
          [owner updateHint];
        };
        self.grid.onDelete = ^{
          [owner removeFiles:chosenFiles(owner.grid, owner.files)];
        };
        // Keep the blank margins inside the collection view for rubber-band selection.
        self.gridScroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(160, 0, 554, 388)];
        self.gridScroll.documentView = self.grid;
        self.gridScroll.hasVerticalScroller = YES;
        self.gridScroll.drawsBackground = NO;
        [root addSubview:self.gridScroll];
        [self showGrid:[self.preferences boolForKey:@"HistoryGrid"]];
        [self reloadHistory];
    }
    [self watchLibrary];
    [self presentLibrary];
}
- (void)showGrid:(BOOL)grid {
    self.layout.selectedSegment = grid;
    self.listScroll.hidden = grid;
    self.gridScroll.hidden = !grid;
    for (NSButton *button in self.gridButtons)
        button.hidden = !grid;
    [self updateHint];
    [self.library makeFirstResponder:grid ? self.grid : self.table];
}
- (void)updateHint {
    BOOL grid = !self.gridScroll.hidden;
    NSUInteger picked = self.grid.selectionIndexPaths.count;
    NSRect frame = self.hint.frame;
    frame.size.width = grid ? 186 : 380;
    self.hint.frame = frame;
    self.hint.stringValue =
        !grid    ? @"Double-click to edit or drag files to another app."
        : picked ? [NSString stringWithFormat:@"%lu of %lu selected", picked, self.files.count]
                 : @"Select to drag or delete.";
    [self.grid updateSelectionButton:self.gridButtons.firstObject];
    self.gridButtons.lastObject.enabled = picked > 0;
}
- (void)switchLayout:(NSSegmentedControl *)control {
    BOOL grid = control.selectedSegment == 1;
    [self.preferences setBool:grid forKey:@"HistoryGrid"];
    [self showGrid:grid];
}
- (void)selectPictures:(id)sender {
    [self.grid toggleSelection:sender];
}
- (NSInteger)collectionView:(NSCollectionView *)view numberOfItemsInSection:(NSInteger)section {
    return self.files.count;
}
- (NSCollectionViewItem *)collectionView:(NSCollectionView *)view
     itemForRepresentedObjectAtIndexPath:(NSIndexPath *)path {
    return gridItem(view, path, self.files[path.item]);
}
- (void)collectionView:(NSCollectionView *)view
    didSelectItemsAtIndexPaths:(NSSet<NSIndexPath *> *)paths {
    [self updateHint];
}
- (void)collectionView:(NSCollectionView *)view
    didDeselectItemsAtIndexPaths:(NSSet<NSIndexPath *> *)paths {
    [self updateHint];
}
- (id<NSPasteboardWriting>)collectionView:(NSCollectionView *)view
           pasteboardWriterForItemAtIndexPath:(NSIndexPath *)path {
    return self.files[path.item];
}
- (void)openPicture:(NSGestureRecognizer *)click {
    NSIndexPath *path = [self.grid indexPathForItemAtPoint:[click locationInView:self.grid]];
    if (path)
        [self openStudio:self.files[path.item]];
}
- (void)windowWillClose:(NSNotification *)notification {
    if (notification.object == self.library) {
        self.grid = nil;
        self.listScroll = self.gridScroll = nil;
        self.layout = nil;
        self.hint = nil;
        self.gridButtons = nil;
        self.table = nil;
        self.files = nil;
        self.library = nil;
        [thumbnailCache() removeAllObjects];
        [self watchLibrary];
    }
}
- (void)setting:(NSButton *)sender {
    switch (sender.tag) {
    case 0:
        [self choose:sender];
        break;
    case 1:
        [self shortcuts:sender];
        break;
    case 2:
        [self cleanupSettings:sender];
        break;
    case 3:
        [self permission:sender];
        return;
    case 6:
        [self.updater configure];
        break;
    case 5:
        [self regionStyle:sender];
        break;
    case 4:
        [self welcome];
        break;
    }
    [self showPage:YES];
}
- (void)reloadHistory {
    NSTableView *table = self.table;
    if (!table)
        return;
    NSUInteger request = ++self.historyRequest;
    NSURL *folder = [NSURL fileURLWithPath:self.folder isDirectory:YES];
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      NSError *error = nil;
      NSArray *files = libraryFiles(folder, &error);
      dispatch_async(dispatch_get_main_queue(), ^{
        if (table != self.table || request != self.historyRequest)
            return;
        NSArray *chosen = chosenFiles(self.grid, self.files);
        self.files = files;
        [table reloadData];
        reloadGrid(self.grid, files, chosen);
        [self updateHint];
        self.library.title = error         ? @"Silicon — Folder unavailable"
                             : files.count ? @"Silicon — History"
                                           : @"Silicon — No screenshots yet";
      });
    });
}
- (NSInteger)numberOfRowsInTableView:(NSTableView *)table {
    return self.files.count;
}
- (NSView *)tableView:(NSTableView *)table
    viewForTableColumn:(NSTableColumn *)column
                   row:(NSInteger)row {
    NSURL *url = self.files[row];
    NSView *cell = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 478, 92)];
    ThumbnailView *image = [[ThumbnailView alloc] initWithFrame:NSMakeRect(6, 5, 126, 82)];
    showThumbnail(image, url);
    [cell addSubview:image];
    caption(cell, url.lastPathComponent, NSMakeRect(150, 47, 284, 22), 14, YES);
    NSDate *date = nil;
    [url getResourceValue:&date forKey:NSURLContentModificationDateKey error:nil];
    if (date)
        caption(cell,
                [NSDateFormatter localizedStringFromDate:date
                                               dateStyle:NSDateFormatterMediumStyle
                                               timeStyle:NSDateFormatterShortStyle],
                NSMakeRect(150, 23, 284, 20), 13, NO);
    NSButton *trash = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"trash"
                                                          accessibilityDescription:@"Move to Trash"]
                                         target:self
                                         action:@selector(removeRow:)];
    trash.bordered = NO;
    trash.contentTintColor = NSColor.secondaryLabelColor;
    trash.frame = NSMakeRect(440, 32, 28, 28);
    trash.toolTip = @"Move to Trash";
    [cell addSubview:trash];
    return cell;
}
- (id<NSPasteboardWriting>)tableView:(NSTableView *)table pasteboardWriterForRow:(NSInteger)row {
    return self.files[row];
}
- (void)editRow:(NSTableView *)table {
    if (table.clickedRow >= 0 && table.clickedRow < self.files.count)
        [self openStudio:self.files[table.clickedRow]];
}

- (void)watchLibrary {
    if (self.watcher) {
        dispatch_source_cancel(self.watcher);
        self.watcher = nil;
    }
    if (!self.table && !self.panel)
        return;
    int fd = open(self.folder.fileSystemRepresentation, O_EVTONLY);
    if (fd < 0)
        return;
    self.watcher =
        dispatch_source_create(DISPATCH_SOURCE_TYPE_VNODE, fd,
                               DISPATCH_VNODE_WRITE | DISPATCH_VNODE_RENAME | DISPATCH_VNODE_DELETE,
                               dispatch_get_main_queue());
    __weak SiliconMenu *weak = self;
    dispatch_source_set_event_handler(self.watcher, ^{
      [weak reloadHistory];
      if (!weak.busy)
          [weak loadRecents];
    });
    dispatch_source_set_cancel_handler(self.watcher, ^{
      close(fd);
    });
    dispatch_resume(self.watcher);
}
// Without an image, Studio opens the library in the last view used.
- (void)openStudio:(NSURL *)url {
    [self dismissPanel];
    if (url && ![NSFileManager.defaultManager isReadableFileAtPath:url.path]) {
        message(@"This screenshot is no longer available.");
        return;
    }
    if (self.studio.running && [self.studio.arguments.firstObject isEqual:self.folder]) {
        NSMutableData *data =
            [[url.lastPathComponent ?: @"" dataUsingEncoding:NSUTF8StringEncoding] mutableCopy];
        [data increaseLengthBy:1];
        if ([self.commands.fileHandleForWriting writeData:data error:nil])
            return;
    }
    NSTask *task = [NSTask new];
    task.executableURL = [[[NSBundle.mainBundle executableURL] URLByDeletingLastPathComponent]
        URLByAppendingPathComponent:@"SiliconStudio"];
    task.arguments = @[ self.folder, url.lastPathComponent ?: @"", @"--listen" ];
    NSPipe *pipe = [NSPipe pipe];
    task.standardInput = pipe;
    NSError *error = nil;
    __weak SiliconMenu *weakSelf = self;
    task.terminationHandler = ^(NSTask *finished) {
      dispatch_async(dispatch_get_main_queue(), ^{
        [weakSelf sweep];
      });
    };
    if (![task launchAndReturnError:&error])
        message(error.localizedDescription);
    else {
        self.studio = task;
        self.commands = pipe;
    }
}
- (void)start:(NSButton *)item {
    [self dismissPanel];
    [self capture:item.tag];
}
- (void)capture:(NSInteger)mode {
    // Any capture shortcut backs out of an open selector.
    if (self.picker) {
        [self.picker cancel];
        return;
    }
    if (self.busy || NSApp.modalWindow)
        return;
    self.busy = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
      if (!CGPreflightScreenCaptureAccess()) {
          if (!self.asked && self.updatedSinceAccess) {
              self.asked = YES;
              self.busy = NO;
              // Repair waits for Studio to close. Explain the options meanwhile.
              self.updateBusy ? [self permission:nil] : [self repairAccess];
              return;
          } else if (!self.asked) {
              self.asked = YES;
              if (!CGRequestScreenCaptureAccess()) {
                  self.busy = NO;
                  return;
              }
          } else {
              self.busy = NO;
              [self permission:nil];
              return;
          }
      }
      if (![self prepareFolder:self.folder]) {
          self.busy = NO;
          return;
      }
      if (mode == 0 && self.siliconStyle) {
          self.picker = [RegionPicker new];
          [self.picker beginOn:NSScreen.screens
                          done:^(CGRect area) {
                            self.picker = nil;
                            if (CGRectIsNull(area))
                                self.busy = NO;
                            else
                                [self take:mode area:area];
                          }];
      } else
          [self take:mode area:CGRectNull];
    });
}
- (void)take:(NSInteger)mode area:(CGRect)area {
    NSString *path =
        freshFile([NSURL fileURLWithPath:self.folder isDirectory:YES], NSDate.date).path;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      int result = CGRectIsNull(area)
                       ? silicon_capture((int)mode, path.fileSystemRepresentation)
                       : silicon_capture_area(area.origin.x, area.origin.y, area.size.width,
                                              area.size.height, path.fileSystemRepresentation);
      if (result == 1)
          markCapture([NSURL fileURLWithPath:path]);
      NSData *png = result == 1 ? [NSData dataWithContentsOfFile:path] : nil;
      dispatch_async(dispatch_get_main_queue(), ^{
        self.busy = NO;
        if (self.panel)
            [self loadRecents];
        if (result == 1)
            [self confirmCapture:mode];
        if (png) {
            NSPasteboard *pb = NSPasteboard.generalPasteboard;
            [pb clearContents];
            if (![pb setData:png forType:NSPasteboardTypePNG])
                message(@"The PNG was saved, but copying to the clipboard failed.");
        } else if (result == -2)
            message(@"Could not save the screenshot. Choose a writable folder with free space.");
        else if (result == -3)
            message(@"Could not launch the macOS screenshot tool.");
        else if (result == -5)
            message(@"The macOS screenshot tool did not produce a readable PNG.");
        else if (result == 1)
            message(@"The screenshot was saved, but Silicon could not read it for copying.");
        else if (result != 0)
            message(@"macOS could not complete this capture. Try selecting the region again.");
      });
    });
}
@end
void silicon_menu(void) {
    __attribute__((objc_precise_lifetime)) SiliconMenu *delegate;
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        delegate = [SiliconMenu new];
        NSApp.delegate = delegate;
    }
    @autoreleasepool {
        [NSApp run];
        (void)delegate;
    }
}
