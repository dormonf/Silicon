#import "updater.h"
#import <Sparkle/Sparkle.h>

@interface SiliconUpdates : NSObject <SiliconUpdater, SPUUpdaterDelegate>
@property BOOL installPending;
@property SPUStandardUpdaterController *controller;
@property(copy) BOOL (^busy)(void);
@end

@implementation SiliconUpdates
- (BOOL)startWithBusyCheck:(BOOL (^)(void))busy {
    self.busy = busy;
    self.controller = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:NO
                                                                    updaterDelegate:self
                                                                 userDriverDelegate:nil];
    NSError *error = nil;
    if (![self.controller.updater startUpdater:&error]) {
        NSLog(@"Silicon updater unavailable: %@", error.localizedDescription);
        return NO;
    }
    return YES;
}

- (void)checkNow {
    [self.controller checkForUpdates:nil];
}

- (NSString *)mode {
    SPUUpdater *updater = self.controller.updater;
    if (!updater.automaticallyChecksForUpdates)
        return @"Manual checks only";
    return updater.automaticallyDownloadsUpdates ? @"Check daily and install on quit"
                                                 : @"Check daily and notify me";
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
        @"Manual checks only", @"Check daily and notify me", @"Check daily and install on quit"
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
    NSLog(@"Silicon update ready on quit: %@", item.versionString);
    return NO;
}

- (void)updater:(SPUUpdater *)updater didAbortWithError:(NSError *)error {
    self.installPending = NO;
    NSLog(@"Silicon update stopped: %@ (%ld)", error.localizedDescription, (long)error.code);
}
@end
