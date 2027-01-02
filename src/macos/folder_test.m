// Run separately from the app. No real user defaults or dialogs.
#import "host.m"
#include <assert.h>
bool silicon_expired(uint64_t modified, uint64_t now, int64_t days) {
    return days == 30 && now > modified + 30 * 86400;
}
int silicon_capture(int mode, const char *path) { abort(); }
int silicon_capture_area(double x, double y, double w, double h, const char *path) { abort(); }

@interface TestMenu : SiliconMenu
@property NSMutableDictionary *store;
@property NSString *selection;
@property BOOL reject;
@property NSMutableArray *trash;

@end
@implementation TestMenu
- (NSUserDefaults *)preferences {
    return (NSUserDefaults *)self.store;
}
- (BOOL)moveToTrash:(NSURL *)url {
    [self.trash addObject:url.lastPathComponent];
    return YES;
}
- (NSString *)pickFolder {
    return self.selection;
}
- (BOOL)prepareFolder:(NSString *)path {
    return !self.reject;
}
@end

// Foundation's own listing, slower and heavier, decides what the folder should contain.
static NSArray<NSString *> *expectedFiles(NSURL *folder) {
    NSArray *keys =
        @[ NSURLContentModificationDateKey, NSURLIsRegularFileKey, NSURLIsSymbolicLinkKey ];
    NSMutableArray<NSURL *> *files = [NSMutableArray array];
    for (NSURL *url in [NSFileManager.defaultManager
               contentsOfDirectoryAtURL:folder
             includingPropertiesForKeys:keys
                                options:NSDirectoryEnumerationSkipsHiddenFiles
                                  error:nil]) {
        NSDictionary *info = [url resourceValuesForKeys:keys error:nil];
        if ([@[ @"png", @"jpg", @"jpeg", @"heic" ]
                containsObject:url.pathExtension.lowercaseString] &&
            [info[NSURLIsRegularFileKey] boolValue] && ![info[NSURLIsSymbolicLinkKey] boolValue])
            [files addObject:url];
    }
    [files sortUsingComparator:^NSComparisonResult(NSURL *a, NSURL *b) {
      NSDate *x = nil, *y = nil;
      [a getResourceValue:&x forKey:NSURLContentModificationDateKey error:nil];
      [b getResourceValue:&y forKey:NSURLContentModificationDateKey error:nil];
      NSComparisonResult order = [y compare:x];
      return order == NSOrderedSame ? [a.lastPathComponent compare:b.lastPathComponent] : order;
    }];
    return [files valueForKey:@"lastPathComponent"];
}
static void testListing(void) {
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *root = [NSTemporaryDirectory() stringByAppendingPathComponent:NSUUID.UUID.UUIDString];
    NSURL *folder = [NSURL fileURLWithPath:root isDirectory:YES];
    NSError *error = nil;
    assert(!libraryFiles(folder, &error) && error && error.localizedDescription.length);
    assert([fm createDirectoryAtPath:[root stringByAppendingString:@"/Folder.png"]
         withIntermediateDirectories:YES
                          attributes:nil
                               error:nil]);
    error = nil;
    assert(libraryFiles(folder, &error).count == 0 && !error);
    NSArray *images = @[
        @"a.png", @"B.PNG", @"c.jpg", @"d.JpEg", @"e.heic", @"two.dots.png", @"100% #1?.png",
        @"Cafe\u0301.png", @"Caf\u00e9 2.png", @"写真 📷.jpg", @"flagged.png"
    ];
    NSArray *others = @[
        @".hidden.png", @"png", @"notes.txt", @"photo.gif", @"photo.png.part", @"trailing.", @".png"
    ];
    int age = 0;
    for (NSString *name in [images arrayByAddingObjectsFromArray:others]) {
        NSString *path = [root stringByAppendingPathComponent:name];
        assert([@"x" writeToFile:path atomically:NO encoding:NSUTF8StringEncoding error:nil]);
        // Pairs share a date, so names decide their order.
        NSDate *date = [NSDate dateWithTimeIntervalSince1970:1700000000 + age++ / 2 + .25];
        assert([fm setAttributes:@{NSFileModificationDate : date} ofItemAtPath:path error:nil]);
    }
    assert(!chflags([root stringByAppendingString:@"/flagged.png"].fileSystemRepresentation,
                    UF_HIDDEN));
    assert([fm createSymbolicLinkAtPath:[root stringByAppendingString:@"/link.png"]
                    withDestinationPath:@"a.png"
                                  error:nil]);
    assert([@"x" writeToFile:[root stringByAppendingString:@"/Folder.png/inside.png"]
                  atomically:NO
                    encoding:NSUTF8StringEncoding
                       error:nil]);
    NSArray<NSURL *> *files = libraryFiles(folder, &error);
    assert(!error && files.count == images.count - 1);
    assert([[files valueForKey:@"lastPathComponent"] isEqual:expectedFiles(folder)]);
    for (NSURL *url in files) {
        // Studio and the grids match pictures by URL.
        assert([url isEqual:[NSURL fileURLWithPath:url.path]]);
        assert([fm fileExistsAtPath:url.path]);
    }
    assert([fm removeItemAtPath:root error:nil]);
}

int main(void) {
    @autoreleasepool {
        testListing();
        NSURL *root =
            [NSURL fileURLWithPath:[NSTemporaryDirectory()
                                       stringByAppendingPathComponent:NSUUID.UUID.UUIDString]
                       isDirectory:YES];
        NSFileManager *fm = NSFileManager.defaultManager;
        assert([fm createDirectoryAtURL:root
            withIntermediateDirectories:NO
                             attributes:nil
                                  error:nil]);
        NSURL *file = [root URLByAppendingPathComponent:@"Silicon other.png"];
        assert([@"fixture" writeToURL:file atomically:NO encoding:NSUTF8StringEncoding error:nil]);
        CaptureMarker m;
        assert(!readCapture(file, &m));
        assert(markCapture(file));
        assert(readCapture(file, &m) && !m.pinned);
        assert(pinCapture(file, YES) && readCapture(file, &m) && m.pinned);
        assert(pinCapture(file, NO) && readCapture(file, &m) && !m.pinned);
        NSURL *copy = [root URLByAppendingPathComponent:@"copy.png"];
        assert([fm copyItemAtURL:file toURL:copy error:nil] && !readCapture(copy, &m));
        assert([@"changed content" writeToURL:file
                                   atomically:NO
                                     encoding:NSUTF8StringEncoding
                                        error:nil] &&
               !readCapture(file, &m));
        // Imported photos can never join automatic cleanup.
        for (NSString *name in @[ @"photo.jpg", @"photo.jpeg", @"photo.HEIC" ]) {
            NSURL *photo = [root URLByAppendingPathComponent:name];
            assert([@"photo" writeToURL:photo
                             atomically:NO
                               encoding:NSUTF8StringEncoding
                                  error:nil]);
            assert(!markCapture(photo) && !readCapture(photo, &m));
        }
        TestMenu *fixture = [TestMenu new];
        fixture.folder = root.path;
        fixture.store = [NSMutableDictionary dictionary];
        fixture.trash = [NSMutableArray array];
        for (NSString *name in
             @[ @"expired.png", @"pinned.png", @"recent.png", @"unmanaged.png" ]) {
            NSURL *url = [root URLByAppendingPathComponent:name];
            assert([@"test" writeToURL:url atomically:NO encoding:NSUTF8StringEncoding error:nil]);
            if (![name isEqual:@"recent.png"])
                assert([fm setAttributes:@{
                    NSFileModificationDate : [NSDate dateWithTimeIntervalSinceNow:-31 * 86400]
                }
                            ofItemAtPath:url.path
                                   error:nil]);
            if (![name isEqual:@"unmanaged.png"])
                assert(markCapture(url));
            if ([name isEqual:@"pinned.png"])
                assert(pinCapture(url, YES));
        }
        [fixture sweep];
        assert(!fixture.cleaning);
        fixture.store[@"KeepDays"] = @30;
        [fixture sweep];
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:5];
        while (fixture.cleaning && deadline.timeIntervalSinceNow > 0)
            [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]];
        assert(!fixture.cleaning && [fixture.trash isEqual:@[ @"expired.png" ]]);
        assert([fm removeItemAtURL:root error:nil]);
        TestMenu *menu = [TestMenu new];
        menu.store = [NSMutableDictionary dictionary];
        menu.folder = @"/Pictures/Silicon";
        assert([menu saveFolder:menu.folder]);
        assert([menu.store[@"CaptureFolder"] isEqual:menu.folder]);
        [menu choose:nil]; // Cancel.
        assert([menu.folder isEqual:@"/Pictures/Silicon"]);
        menu.selection = @"/Other Folder";
        menu.reject = YES;
        [menu choose:nil];
        assert([menu.store[@"CaptureFolder"] isEqual:@"/Pictures/Silicon"]);
        assert([menu.folder isEqual:@"/Pictures/Silicon"]);
        menu.reject = NO;
        [menu choose:nil];
        assert([menu.folder isEqual:menu.selection]);
        assert([menu.store[@"CaptureFolder"] isEqual:menu.selection]);
    }
}
