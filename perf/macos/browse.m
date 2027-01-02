// Offscreen History workload with disposable photos. Reports release timings and memory.
#import "../../src/macos/host.m"
#include <mach/mach.h>
bool silicon_expired(uint64_t modified, uint64_t now, int64_t days) { abort(); }
int silicon_capture(int mode, const char *path) { abort(); }
int silicon_capture_area(double x, double y, double w, double h, const char *path) { abort(); }
// Megabytes left after History closes. Above the target, optimize before adding features.
static const double target = 30, limit = 40;
// 95% of rows and pictures fit in one 60 Hz frame. A single one may take two, since one slow start
// or a busy machine says little about scrolling.
static const double usual = 16, worst = 33;
static double percentile(NSArray<NSNumber *> *times, double part) {
    NSArray<NSNumber *> *sorted = [times sortedArrayUsingSelector:@selector(compare:)];
    return sorted.count ? sorted[(NSUInteger)ceil(part * sorted.count) - 1].doubleValue : 0;
}
static BOOL report(const char *name, NSArray<NSNumber *> *times) {
    double p95 = percentile(times, .95), most = percentile(times, 1);
    printf("%s: %lu built, p95 %.2f ms (limit %.0f), slowest %.2f ms (limit %.0f)\n", name,
           times.count, p95, usual, most, worst);
    return p95 > 0 && p95 < usual && most < worst;
}
@interface BrowseFixture : SiliconMenu
@property NSMutableArray<NSNumber *> *rows, *pictures;
@end
@implementation BrowseFixture
- (void)presentPanel {
}
- (void)presentLibrary {
}
- (NSView *)tableView:(NSTableView *)table
    viewForTableColumn:(NSTableColumn *)column
                   row:(NSInteger)row {
    double start = CFAbsoluteTimeGetCurrent();
    NSView *view = [super tableView:table viewForTableColumn:column row:row];
    [self.rows addObject:@((CFAbsoluteTimeGetCurrent() - start) * 1000)];
    return view;
}
- (NSCollectionViewItem *)collectionView:(NSCollectionView *)view
     itemForRepresentedObjectAtIndexPath:(NSIndexPath *)path {
    double start = CFAbsoluteTimeGetCurrent();
    NSCollectionViewItem *item = [super collectionView:view
                   itemForRepresentedObjectAtIndexPath:path];
    [self.pictures addObject:@((CFAbsoluteTimeGetCurrent() - start) * 1000)];
    return item;
}
@end
static double megabytes(void) {
    task_vm_info_data_t info;
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &count) != KERN_SUCCESS)
        abort();
    return info.phys_footprint / 1e6;
}
static void spin(double seconds) {
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:seconds]];
}
static BOOL encode(CGImageRef image, NSString *path, CFStringRef type) {
    CGImageDestinationRef d = CGImageDestinationCreateWithURL(
        (__bridge CFURLRef)[NSURL fileURLWithPath:path], type, 1, NULL);
    if (!d)
        return NO;
    CGImageDestinationAddImage(d, image, NULL);
    BOOL done = CGImageDestinationFinalize(d);
    CFRelease(d);
    return done;
}
// Create photos in a separate process so encoder memory is not counted.
static int prepare(NSString *folder, int each) {
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(NULL, 4032, 3024, 8, 0, space,
                                           (CGBitmapInfo)kCGImageAlphaNoneSkipLast);
    CGColorSpaceRelease(space);
    for (int i = 0; i < 400; i++) {
        CGContextSetRGBFillColor(c, i % 7 / 7., i % 11 / 11., i % 13 / 13., 1);
        CGContextFillRect(c, CGRectMake(i * 97 % 4032, i * 61 % 3024, 500, 400));
    }
    CGImageRef image = CGBitmapContextCreateImage(c);
    CGContextRelease(c);
    NSArray *kinds = @[ @"heic", @"jpg", @"png" ];
    NSArray *types = @[ @"public.heic", @"public.jpeg", @"public.png" ];
    NSFileManager *fm = NSFileManager.defaultManager;
    for (int k = 0; k < 3; k++) {
        NSString *first = [folder stringByAppendingFormat:@"/Photo 0.%@", kinds[k]];
        if (!encode(image, first, (__bridge CFStringRef)types[k])) {
            printf("SKIPPED: no %s encoder on this machine\n", [kinds[k] UTF8String]);
            [fm removeItemAtPath:first error:nil];
            if (k)
                return 2;
            continue;
        }
        for (int i = 1; i < each; i++)
            if (![fm copyItemAtPath:first
                             toPath:[folder stringByAppendingFormat:@"/Photo %d.%@", i, kinds[k]]
                              error:nil])
                return 2;
    }
    CGImageRelease(image);
    return 0;
}
int main(int argc, const char **argv) {
    @autoreleasepool {
        // Copies are clones on APFS, so a large folder takes little time or space.
        if (argc == 4 && !strcmp(argv[1], "--prepare"))
            return prepare(@(argv[2]), atoi(argv[3]) / 3);
        if (argc != 2)
            return 2;
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        BrowseFixture *app = [BrowseFixture new];
        app.folder = @(argv[1]);
        app.rows = [NSMutableArray array];
        app.pictures = [NSMutableArray array];
        double before = megabytes(), peak = before;
        NSUInteger rows = 0;
        double listed = 0;
        // Drain as the real event loop does, so the closed window can be freed.
        @autoreleasepool {
            double opened = CFAbsoluteTimeGetCurrent();
            [app history:nil];
            NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:10];
            while (!app.files.count && deadline.timeIntervalSinceNow > 0)
                spin(.01);
            rows = app.files.count;
            listed = (CFAbsoluteTimeGetCurrent() - opened) * 1000;
            if (rows < 200)
                return 2;
            [app showGrid:NO];
            [app.library.contentView layoutSubtreeIfNeeded];
            for (NSUInteger row = 0; row < rows; row += MAX(3, rows / 100)) {
                @autoreleasepool {
                    [app.table scrollRowToVisible:row];
                    [app.table layoutSubtreeIfNeeded];
                    spin(.05);
                    peak = MAX(peak, megabytes());
                }
            }
            [app showGrid:YES];
            [app.library.contentView layoutSubtreeIfNeeded];
            for (NSUInteger i = 0; i < rows; i += MAX(6, rows / 50)) {
                @autoreleasepool {
                    NSSet *paths = [NSSet setWithObject:[NSIndexPath indexPathForItem:i
                                                                            inSection:0]];
                    [app.grid scrollToItemsAtIndexPaths:paths
                                         scrollPosition:NSCollectionViewScrollPositionTop];
                    [app.grid layoutSubtreeIfNeeded];
                    spin(.05);
                    peak = MAX(peak, megabytes());
                }
            }
            [app.library close];
        }
        @autoreleasepool {
            spin(3);
        }
        double after = megabytes();
        printf("%lu photos, listed in %.0f ms\n", rows, listed);
        BOOL smooth = report("List rows", app.rows);
        smooth = report("Grid pictures", app.pictures) && smooth;
        printf("Memory before %.1f MB, peak while scrolling %.1f MB, after closing %.1f MB "
               "(target %.0f, limit %.0f)\n",
               before, peak, after, target, limit);
        // The memory limit was agreed for 300 photos. Larger folders only report it for now.
        BOOL large = rows > 1000;
        if (large && after >= limit)
            puts("OPTIMIZE: over the 300-photo memory limit. Not enforced for large folders yet.");
        else if (after >= target && after < limit)
            puts("OPTIMIZE: memory is above its target. Bring it down before adding features.");
        BOOL passed = smooth && (large || after < limit);
        puts(passed ? "PASS for History browsing" : "FAIL for History browsing");
        return passed ? 0 : 1;
    }
}
