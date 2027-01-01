#import "retention.h"
#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
extern bool silicon_expired(uint64_t, uint64_t, int64_t);
extern int silicon_capture(int, const char *);
static NSString *const keys = @"ASDFGHJKLQWERTYUIOPZXCVBNM";
static const UInt32 codes[] = {0,  1,  2,  3,  5,  4,  38, 40, 37, 12, 13, 14, 15,
                               17, 16, 32, 34, 31, 35, 6,  7,  8,  9,  11, 45, 46};
static void message(NSString *text) {
    NSAlert *a = [NSAlert new];
    a.messageText = text;
    [NSApp activateIgnoringOtherApps:YES];
    [a runModal];
}
@interface SiliconMenu : NSObject <NSApplicationDelegate> {
    EventHotKeyRef bindings[3];
}
@property NSStatusItem *item;
@property NSArray *actions;
@property NSString *folder;
@property BOOL busy, cleaning, asked;
@property NSTimer *cleanupTimer;
@property NSTextField *customDays;
@property NSTask *studio;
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
@implementation SiliconMenu
- (NSMenuItem *)add:(NSString *)name action:(SEL)action {
    NSMenuItem *i = [self.item.menu addItemWithTitle:name action:action keyEquivalent:@""];
    i.target = self;
    return i;
}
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
        NSMenuItem *item = self.item.menu.itemArray[i];
        item.title = self.actions[i];
        if (index >= keys.length ||
            RegisterEventHotKey(codes[index], cmdKey | optionKey, (EventHotKeyID){'Sili', i},
                                GetApplicationEventTarget(), 0, &bindings[i]) != noErr) {
            [errors addObject:letter];
            continue;
        }
        item.title = [NSString stringWithFormat:@"%@      ⌥⌘%@", self.actions[i], letter];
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
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    self.folder = [[self preferences] stringForKey:@"CaptureFolder"]
                      ?: [NSHomeDirectory() stringByAppendingPathComponent:@"Pictures/Silicon"];
    self.item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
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
          return YES;
        }];
    icon.template = YES;
    self.item.button.image = icon;
    [self.item.button setAccessibilityLabel:@"Silicon"];
    self.item.button.toolTip = @"Silicon";
    self.item.menu = [NSMenu new];
    self.actions = @[ @"Capture Region", @"Capture Window", @"Capture Main Display" ];
    for (int i = 0; i < 3; i++)
        [self add:self.actions[i] action:@selector(start:)].tag = i;
    [self.item.menu addItem:NSMenuItem.separatorItem];
    [self add:@"History & Studio…" action:@selector(history:)];
    [self add:@"Choose Folder…" action:@selector(choose:)];
    [self add:@"Automatic Cleanup…" action:@selector(cleanupSettings:)];
    [self add:@"Screen Recording Access…" action:@selector(permission:)];
    [self add:@"Shortcuts…" action:@selector(shortcuts:)];
    [self.item.menu addItem:NSMenuItem.separatorItem];
    [self add:@"Quit Silicon" action:@selector(quit:)];
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--idle-check"]) {
        self.item.menu.autoenablesItems = NO;
        for (NSMenuItem *i in self.item.menu.itemArray)
            i.enabled = NO;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 130 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{
                         [NSApp terminate:nil];
                       });
        return;
    }
    // A saved path, including the default, doubles as the onboarding flag.
    if (![[self preferences] stringForKey:@"CaptureFolder"])
        [self welcome];
    [self scheduleCleanup];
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
- (void)permission:(id)sender {
    BOOL allowed = CGPreflightScreenCaptureAccess();
    if (allowed) {
        message(@"Screen recording access is enabled for this build of Silicon.");
        return;
    }
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"This copy of Silicon needs screen recording access.";
    alert.informativeText = @"In Privacy & Security → Screen & System Audio Recording, allow "
                            @"Silicon. If it’s already enabled, remove the old Silicon entry and "
                            @"add this copy from Finder. Quit and reopen Silicon after the change.";
    [alert addButtonWithTitle:@"Open Settings"];
    [alert addButtonWithTitle:@"Show App in Finder"];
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
}
- (void)selectAge:(NSPopUpButton *)menu {
    self.customDays.enabled = menu.selectedTag == -1;
}
- (void)cleanupSettings:(id)sender {
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Automatic cleanup";
    alert.informativeText = @"Move expired Silicon captures in the current folder to Trash on "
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
    [NSApp activateIgnoringOtherApps:YES];
    while ([alert runModal] == NSAlertFirstButtonReturn) {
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
    [NSApp terminate:nil];
}
- (void)welcome {
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Where should Silicon save your screenshots?";
    alert.informativeText = @"Studio shows the PNGs in this folder. You can change it anytime "
                            @"from the camera icon in the menu bar.";
    [alert addButtonWithTitle:@"Use Pictures/Silicon"];
    [alert addButtonWithTitle:@"Choose Folder…"];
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
- (void)history:(id)sender {
    if (![self prepareFolder:self.folder])
        return;
    if (self.studio.running && [self.studio.arguments.firstObject isEqual:self.folder]) {
        [[NSRunningApplication
            runningApplicationWithProcessIdentifier:self.studio.processIdentifier]
            activateWithOptions:0];
        return;
    }
    NSTask *task = [NSTask new];
    task.executableURL = [[[NSBundle.mainBundle executableURL] URLByDeletingLastPathComponent]
        URLByAppendingPathComponent:@"SiliconStudio"];
    task.arguments = @[ self.folder ];
    NSError *error = nil;
    __weak SiliconMenu *weakSelf = self;
    task.terminationHandler = ^(NSTask *finished) {
      dispatch_async(dispatch_get_main_queue(), ^{
        [weakSelf sweep];
      });
    };
    if (![task launchAndReturnError:&error])
        message(error.localizedDescription);
    else
        self.studio = task;
}
- (void)start:(NSMenuItem *)item {
    [self capture:item.tag];
}
- (void)capture:(NSInteger)mode {
    if (self.busy)
        return;
    self.busy = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
      if (!CGPreflightScreenCaptureAccess()) {
          if (!self.asked) {
              self.asked = YES;
              if (!CGRequestScreenCaptureAccess()) {
                  self.busy = NO;
                  return;
              }
          } else {
              [self permission:nil];
              self.busy = NO;
              return;
          }
      }
      if (![self prepareFolder:self.folder]) {
          self.busy = NO;
          return;
      }
      NSString *path = [self.folder
          stringByAppendingPathComponent:[NSString stringWithFormat:@"Silicon %@-%@.png",
                                                                    @((long long)NSDate.date
                                                                          .timeIntervalSince1970),
                                                                    [NSUUID.UUID.UUIDString
                                                                        substringToIndex:12]]];
      dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        int result = silicon_capture((int)mode, path.fileSystemRepresentation);
        if (result == 1)
            markCapture([NSURL fileURLWithPath:path]);
        NSData *png = result == 1 ? [NSData dataWithContentsOfFile:path] : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
          self.busy = NO;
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
