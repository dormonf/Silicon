#import "updater.h"
#import <Sparkle/Sparkle.h>

@interface SiliconUpdates : NSObject <SiliconUpdater, SPUUpdaterDelegate, SPUStandardUserDriverDelegate>
@property BOOL installPending;
@property(nonatomic) NSString *offered;
@property(copy) void (^changed)(void);
@property SPUStandardUpdaterController *controller;
@property(copy) BOOL (^busy)(void);
@end

@implementation SiliconUpdates
- (BOOL)startWithBusyCheck:(BOOL (^)(void))busy {
    self.busy = busy;
    self.controller = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:NO
                                                                    updaterDelegate:self
                                                                 userDriverDelegate:self];
    NSError *error = nil;
    if (![self.controller.updater startUpdater:&error]) {
        NSLog(@"Silicon updater unavailable: %@", error.localizedDescription);
        return NO;
    }
    return YES;
}

- (void)setOffered:(NSString *)version {
    if (version == _offered || [version isEqual:_offered])
        return;
    _offered = version;
    if (self.changed)
        self.changed();
}

// Sparkle opens scheduled updates behind other apps, so the menu bar points to them too.
- (BOOL)supportsGentleScheduledUpdateReminders {
    return YES;
}

- (void)standardUserDriverWillHandleShowingUpdate:(BOOL)handled
                                        forUpdate:(SUAppcastItem *)item
                                            state:(SPUUserUpdateState *)state {
    self.offered = item.displayVersionString;
}

- (void)updater:(SPUUpdater *)updater
    userDidMakeChoice:(SPUUserUpdateChoice)choice
            forUpdate:(SUAppcastItem *)item
                state:(SPUUserUpdateState *)state {
    if (choice == SPUUserUpdateChoiceSkip)
        self.offered = nil;
}

- (void)updaterDidNotFindUpdate:(SPUUpdater *)updater {
    self.offered = nil;
}

- (void)checkNow {
    [self.controller checkForUpdates:nil];
}

- (NSString *)mode {
    SPUUpdater *updater = self.controller.updater;
    if (!updater.automaticallyChecksForUpdates)
        return @"Manual checks only";
    return updater.automaticallyDownloadsUpdates ? @"Check hourly and install on quit"
                                                 : @"Check hourly and notify me";
}

- (void)configure {
    SPUUpdater *updater = self.controller.updater;
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Mac updates";
    alert.informativeText =
        @"Check GitHub for new Silicon builds, including previews. Automatic installation "
        @"downloads verified updates in the background and installs when you quit. macOS may ask "
        @"for Screen Recording access again.";
    NSPopUpButton *options = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 300, 28)];
    [options addItemsWithTitles:@[
        @"Manual checks only", @"Check hourly and notify me", @"Check hourly and install on quit"
    ]];
    [options selectItemWithTitle:self.mode];
    alert.accessoryView = options;
    [alert addButtonWithTitle:@"Save"];
    [alert addButtonWithTitle:@"Cancel"];
    if (alert.runModal == NSAlertFirstButtonReturn) {
        updater.automaticallyChecksForUpdates = options.indexOfSelectedItem != 0;
        updater.automaticallyDownloadsUpdates = options.indexOfSelectedItem == 2;
    }
}

- (BOOL)updaterShouldRelaunchApplication:(SPUUpdater *)updater {
    return !self.busy();
}

- (BOOL)updater:(SPUUpdater *)updater
       willInstallUpdateOnQuit:(SUAppcastItem *)item
    immediateInstallationBlock:(void (^)(void))install {
    self.installPending = YES;
    self.offered = item.displayVersionString;
    NSLog(@"Silicon update ready on quit: %@", item.versionString);
    return NO;
}

- (void)updater:(SPUUpdater *)updater didAbortWithError:(NSError *)error {
    self.installPending = NO;
    NSLog(@"Silicon update stopped: %@ (%ld)", error.localizedDescription, (long)error.code);
}
@end
