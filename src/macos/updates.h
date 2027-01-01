#import <Cocoa/Cocoa.h>

// macos-vX.Y.Z[-preview.N]. A final release sorts after previews of the same version.
static NSArray<NSNumber *> *macVersion(NSString *tag) {
    if (![tag isKindOfClass:NSString.class])
        return nil;
    NSRegularExpression *pattern = [NSRegularExpression
        regularExpressionWithPattern:@"^macos-v([0-9]{1,6})[.]([0-9]{1,6})[.]([0-9]{1,6})(?:-"
                                     @"preview[.]([1-9][0-9]{0,5}))?\\z"
                             options:0
                               error:nil];
    NSTextCheckingResult *match = [pattern firstMatchInString:tag
                                                      options:0
                                                        range:NSMakeRange(0, tag.length)];
    if (!match)
        return nil;
    NSMutableArray *parts = [NSMutableArray array];
    for (NSUInteger i = 1; i <= 4; i++) {
        NSRange range = [match rangeAtIndex:i];
        [parts addObject:range.location == NSNotFound
                             ? @(NSIntegerMax)
                             : @([tag substringWithRange:range].integerValue)];
    }
    return parts;
}

static BOOL newerMacVersion(NSString *candidate, NSString *current) {
    NSArray *a = macVersion(candidate), *b = macVersion(current);
    if (!a || !b)
        return NO;
    for (NSUInteger i = 0; i < a.count; i++) {
        NSComparisonResult order = [a[i] compare:b[i]];
        if (order != NSOrderedSame)
            return order == NSOrderedDescending;
    }
    return NO;
}

static NSString *latestMacTag(id releases) {
    if (![releases isKindOfClass:NSArray.class])
        return nil;
    NSString *latest = nil;
    for (NSDictionary *release in releases) {
        if (![release isKindOfClass:NSDictionary.class] || ![release[@"draft"] isEqual:@NO] ||
            ![release[@"assets"] isKindOfClass:NSArray.class])
            continue;
        NSString *tag = release[@"tag_name"];
        if (!macVersion(tag) || (latest && !newerMacVersion(tag, latest)))
            continue;
        for (NSDictionary *asset in release[@"assets"]) {
            if ([asset isKindOfClass:NSDictionary.class] &&
                [asset[@"name"] isEqual:@"Silicon-macOS-arm64.dmg"] &&
                [asset[@"state"] isEqual:@"uploaded"]) {
                latest = tag;
                break;
            }
        }
    }
    return latest;
}

// Query only on a click. Never execute code or follow a download URL from the response.
static void checkMacUpdate(NSButton *button) {
    NSString *installed = [NSBundle.mainBundle objectForInfoDictionaryKey:@"SiliconReleaseTag"];
    NSWindow *window = button.window;
    button.enabled = NO;
    button.title = @"Checking…";
    NSURL *url =
        [NSURL URLWithString:@"https://api.github.com/repos/dormonf/Silicon/releases?per_page=100"];
    NSMutableURLRequest *request =
        [NSMutableURLRequest requestWithURL:url
                                cachePolicy:NSURLRequestReloadIgnoringLocalCacheData
                            timeoutInterval:15];
    [request setValue:@"Silicon-macOS" forHTTPHeaderField:@"User-Agent"];
    [[NSURLSession.sharedSession
        dataTaskWithRequest:request
          completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            NSString *tag = nil;
            if (!error && data && [(NSHTTPURLResponse *)response statusCode] == 200)
                tag = latestMacTag([NSJSONSerialization JSONObjectWithData:data
                                                                   options:0
                                                                     error:nil]);
            BOOL valid = tag && macVersion(installed);
            BOOL newer = valid && newerMacVersion(tag, installed);
            dispatch_async(dispatch_get_main_queue(), ^{
              button.title = @"Update";
              button.enabled = YES;
              if (!window.visible || button.window != window)
                  return;
              NSAlert *alert = [NSAlert new];
              alert.messageText = !valid  ? @"Couldn’t check for updates"
                                  : newer ? @"A Silicon update is available"
                                          : @"Silicon is up to date";
              alert.informativeText =
                  !valid ? @"Try again later or check the Mac releases on GitHub."
                  : newer
                      ? [NSString
                            stringWithFormat:
                                @"Version %@ is available. Open the DMG, quit Silicon and Studio, "
                                @"then drag Silicon into Applications and replace the old copy. "
                                @"macOS may ask for Screen Recording access again.",
                                [tag substringFromIndex:7]]
                      : @"You have the latest available Mac build or a newer development build.";
              if (!valid || newer)
                  [alert addButtonWithTitle:newer ? @"Download DMG" : @"View Releases"];
              [alert addButtonWithTitle:newer || !valid ? @"Cancel" : @"OK"];
              [alert
                  beginSheetModalForWindow:window
                         completionHandler:^(NSModalResponse result) {
                           if (result != NSAlertFirstButtonReturn || (valid && !newer))
                               return;
                           NSString *link =
                               newer ? [NSString stringWithFormat:
                                                     @"https://github.com/dormonf/Silicon/releases/"
                                                     @"download/%@/Silicon-macOS-arm64.dmg",
                                                     tag]
                                     : @"https://github.com/dormonf/Silicon/releases";
                           [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:link]];
                         }];
            });
          }] resume];
}
