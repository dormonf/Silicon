#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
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
@property BOOL busy;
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
    EventTypeSpec event = {kEventClassKeyboard, kEventHotKeyPressed};
    if (InstallApplicationEventHandler(keyPressed, 1, &event, (__bridge void *)self, NULL) == noErr)
        [self bind];
    else
        message(@"Global shortcuts are unavailable. Use the capture menu.");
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
        NSString *path = [alert runModal] == NSAlertFirstButtonReturn ? self.folder : [self pickFolder];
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
    if (path)
        [self saveFolder:path];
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
    if (![fm createDirectoryAtPath:path withIntermediateDirectories:YES attributes:nil error:&error] ||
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
      if (!CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess()) {
          message(@"Allow Silicon in System Settings → Privacy & Security → Screen & System Audio "
                  @"Recording, then reopen Silicon.");
          self.busy = NO;
          return;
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
