#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
#include <dirent.h>
#include <fcntl.h>
#include <sys/stat.h>
// ImageIO's PNG thumbnails leave several megabytes of scattered buffers behind. Drawing the
// picture once at a small size does not. Rotated, damaged or very large files return NULL.
static CGImageRef smallPNG(CGImageSourceRef src, CGFloat side) {
    CFStringRef type = CGImageSourceGetType(src);
    if (!type || !CFEqual(type, CFSTR("public.png")))
        return NULL;
    NSDictionary *info = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
    NSNumber *turned = info[(id)kCGImagePropertyOrientation];
    double w = [info[(id)kCGImagePropertyPixelWidth] doubleValue],
           h = [info[(id)kCGImagePropertyPixelHeight] doubleValue],
           depth = [info[(id)kCGImagePropertyDepth] doubleValue];
    if ((turned && turned.intValue != 1) || w < 1 || h < 1 || w * h * depth / 2 > 96e6)
        return NULL;
    CGImageRef full = CGImageSourceCreateImageAtIndex(
        src, 0, (__bridge CFDictionaryRef) @{(id)kCGImageSourceShouldCache : @NO});
    if (!full)
        return NULL;
    double scale = MIN(1, side / MAX(w, h));
    CGRect r = CGRectMake(0, 0, MAX(1, round(w * scale)), MAX(1, round(h * scale)));
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(NULL, r.size.width, r.size.height, 8, 0, space,
                                           (CGBitmapInfo)kCGImageAlphaPremultipliedFirst |
                                               kCGBitmapByteOrder32Host);
    CGColorSpaceRelease(space);
    CGImageRef image = NULL;
    if (c) {
        CGContextSetInterpolationQuality(c, kCGInterpolationHigh);
        CGContextDrawImage(c, r, full);
        if (CGImageSourceGetStatusAtIndex(src, 0) == kCGImageStatusComplete)
            image = CGBitmapContextCreateImage(c);
        CGContextRelease(c);
    }
    CGImageRelease(full);
    return image;
}
static NSImage *thumbnail(NSURL *url) {
    CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    if (!src)
        return nil;
    NSDictionary *options = @{
        (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
        (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
        (id)kCGImageSourceShouldCacheImmediately : @YES,
        (id)kCGImageSourceThumbnailMaxPixelSize : @320
    };
    CGImageRef image = smallPNG(src, 320);
    if (!image)
        image = CGImageSourceCreateThumbnailAtIndex(src, CGImageSourceGetPrimaryImageIndex(src),
                                                    (__bridge CFDictionaryRef)options);
    CFRelease(src);
    if (!image)
        return nil;
    NSImage *result = [[NSImage alloc] initWithCGImage:image size:NSZeroSize];
    CGImageRelease(image);
    return result;
}

// Photos can take tens of milliseconds to decode. Keep that off the main thread.
@interface ThumbnailView : NSImageView
@property(copy) NSString *key;
@end
@implementation ThumbnailView
@end
static NSCache<NSString *, NSImage *> *thumbnailCache(void) {
    static NSCache *cache;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      cache = [NSCache new];
      cache.totalCostLimit = 4 << 20;
    });
    return cache;
}
static inline void showThumbnail(ThumbnailView *view, NSURL *url) {
    static NSOperationQueue *queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      queue = [NSOperationQueue new];
      // Parallel decoders keep extra buffers and leave the menu app above its memory target.
      queue.maxConcurrentOperationCount = 1;
      queue.qualityOfService = NSQualityOfServiceUserInitiated;
    });
    NSDate *date = nil;
    [url getResourceValue:&date forKey:NSURLContentModificationDateKey error:nil];
    NSString *key =
        [NSString stringWithFormat:@"%f %@", date.timeIntervalSinceReferenceDate, url.path];
    view.key = key;
    view.image = [thumbnailCache() objectForKey:key];
    if (view.image)
        return;
    __weak ThumbnailView *weak = view;
    [queue addOperationWithBlock:^{
      // Skip rows that were scrolled away or reused while waiting.
      if (![weak.key isEqual:key])
          return;
      NSImage *image = thumbnail(url);
      if (!image)
          return;
      NSUInteger cost = image.size.width * image.size.height * 4;
      [thumbnailCache() setObject:image forKey:key cost:cost];
      dispatch_async(dispatch_get_main_queue(), ^{
        if ([weak.key isEqual:key])
            weak.image = image;
      });
    }];
}
typedef struct {
    struct timespec changed;
    char *name;
} LibraryEntry;
// Newest first, then by name.
static int compareEntries(const void *left, const void *right) {
    const LibraryEntry *a = left, *b = right;
    if (a->changed.tv_sec != b->changed.tv_sec)
        return a->changed.tv_sec < b->changed.tv_sec ? 1 : -1;
    if (a->changed.tv_nsec != b->changed.tv_nsec)
        return a->changed.tv_nsec < b->changed.tv_nsec ? 1 : -1;
    return strcmp(a->name, b->name);
}
// Visible, regular images directly inside the folder. Foundation's listing creates several objects
// per file, which left tens of megabytes of scattered free memory behind in folders of thousands.
static NSArray<NSURL *> *libraryFiles(NSURL *folder, NSError **error) {
    DIR *dir = opendir(folder.fileSystemRepresentation);
    if (!dir) {
        if (error)
            *error = [NSError errorWithDomain:NSPOSIXErrorDomain code:errno userInfo:nil];
        return nil;
    }
    LibraryEntry *entries = NULL;
    size_t count = 0, room = 0;
    struct dirent *item;
    while ((errno = 0, item = readdir(dir))) {
        const char *dot = strrchr(item->d_name, '.');
        struct stat info;
        if (item->d_name[0] == '.' || !dot ||
            (strcasecmp(dot, ".png") && strcasecmp(dot, ".jpg") && strcasecmp(dot, ".jpeg") &&
             strcasecmp(dot, ".heic")) ||
            fstatat(dirfd(dir), item->d_name, &info, AT_SYMLINK_NOFOLLOW) ||
            !S_ISREG(info.st_mode) || (info.st_flags & UF_HIDDEN))
            continue;
        if (count == room) {
            room = room ? room * 2 : 256;
            entries = reallocf(entries, room * sizeof *entries);
            if (!entries)
                abort();
        }
        entries[count++] = (LibraryEntry){info.st_mtimespec, strdup(item->d_name)};
    }
    int failure = errno;
    closedir(dir);
    if (failure) {
        // Part of a folder is worse than none: the rest would look deleted.
        while (count)
            free(entries[--count].name);
        free(entries);
        if (error)
            *error = [NSError errorWithDomain:NSPOSIXErrorDomain code:failure userInfo:nil];
        return nil;
    }
    if (count)
        qsort(entries, count, sizeof *entries, compareEntries);
    NSMutableArray *files = [NSMutableArray arrayWithCapacity:count];
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *root = folder.path;
    for (size_t i = 0; i < count; i++) {
        @autoreleasepool {
            NSString *name = [fm stringWithFileSystemRepresentation:entries[i].name
                                                             length:strlen(entries[i].name)];
            [files addObject:[NSURL fileURLWithPath:[root stringByAppendingPathComponent:name]
                                        isDirectory:NO]];
        }
        free(entries[i].name);
    }
    free(entries);
    return files;
}
// Time-day-month-year. macOS reserves the colon, so the time uses dots.
static inline NSURL *freshFile(NSURL *folder, NSDate *date) {
    NSDateFormatter *format = [NSDateFormatter new];
    format.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    format.dateFormat = @"HH.mm.ss-dd-MM-yyyy";
    NSString *name = [format stringFromDate:date];
    NSURL *url = [folder URLByAppendingPathComponent:[name stringByAppendingString:@".png"]];
    for (int i = 2; [NSFileManager.defaultManager fileExistsAtPath:url.path]; i++)
        url = [folder
            URLByAppendingPathComponent:[NSString stringWithFormat:@"%@ (%d).png", name, i]];
    return url;
}
static inline BOOL isDeleteKey(NSEvent *event) {
    unichar key = event.characters.length ? [event.characters characterAtIndex:0] : 0;
    return key == NSDeleteCharacter || key == NSDeleteFunctionKey;
}
@interface LibraryTable : NSTableView
@property(copy) void (^onDelete)(void);
@property(copy) BOOL (^onKey)(NSEvent *);
@end
@implementation LibraryTable
- (void)keyDown:(NSEvent *)event {
    if (self.onDelete && isDeleteKey(event))
        self.onDelete();
    else if (!self.onKey || !self.onKey(event))
        [super keyDown:event];
}
@end
// The menu app and Studio share this setting: 0 follows the Mac, 1 is light and 2 is dark.
static NSString *const themeKey = @"Theme";
static inline NSInteger savedTheme(void) {
    NSInteger theme = [NSUserDefaults.standardUserDefaults integerForKey:themeKey];
    return theme == 1 || theme == 2 ? theme : 0;
}
static inline void applyTheme(void) {
    NSInteger theme = savedTheme();
    NSApp.appearance = theme ? [NSAppearance appearanceNamed:theme == 1 ? NSAppearanceNameAqua
                                                                        : NSAppearanceNameDarkAqua]
                             : nil;
}
// Layer colors are fixed when set, so they need setting again when the theme changes.
@interface ThemedView : NSView
@property(copy) void (^onTheme)(void);
@end
@implementation ThemedView
- (void)viewDidChangeEffectiveAppearance {
    [super viewDidChangeEffectiveAppearance];
    if (self.onTheme)
        self.onTheme();
}
@end
// Pictures only. The file name is available to assistive technology.
@interface GridItem : NSCollectionViewItem
@end
@implementation GridItem
- (void)loadView {
    ThemedView *box = [[ThemedView alloc] initWithFrame:NSMakeRect(0, 0, 160, 160)];
    box.wantsLayer = YES;
    box.layer.cornerRadius = 8;
    ThumbnailView *picture =
        [[ThumbnailView alloc] initWithFrame:NSInsetRect(box.bounds, 8, 8)];
    picture.imageScaling = NSImageScaleProportionallyUpOrDown;
    picture.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [picture unregisterDraggedTypes];
    [box addSubview:picture];
    self.imageView = picture;
    self.view = box;
    __weak GridItem *weak = self;
    box.onTheme = ^{
      [weak highlight];
    };
    [self highlight];
}
- (void)setSelected:(BOOL)selected {
    [super setSelected:selected];
    [self highlight];
}
- (void)highlight {
    self.view.layer.borderWidth = self.selected ? 3 : 0;
    [self.view.effectiveAppearance performAsCurrentDrawingAppearance:^{
      self.view.layer.borderColor = NSColor.controlAccentColor.CGColor;
      self.view.layer.backgroundColor =
          [NSColor.labelColor colorWithAlphaComponent:self.selected ? .14 : .05].CGColor;
    }];
}
@end
@interface LibraryGrid : NSCollectionView
- (void)updateSelectionButton:(NSButton *)button;
- (void)toggleSelection:(id)sender;
@property(copy) void (^onDelete)(void);
@property(copy) void (^onSelect)(void);
@end
@implementation LibraryGrid
- (BOOL)allSelected {
    NSUInteger selected = self.selectionIndexPaths.count;
    return selected && selected == [self numberOfItemsInSection:0];
}
- (void)updateSelectionButton:(NSButton *)button {
    button.enabled = [self numberOfItemsInSection:0] > 0;
    button.title = self.allSelected ? @"Deselect All" : @"Select All";
}
// Only the button toggles. Repeated Command-A should keep everything selected.
- (void)toggleSelection:(id)sender {
    if (!self.allSelected) {
        [self selectAll:sender];
        return;
    }
    [self deselectAll:sender];
    if (self.onSelect)
        self.onSelect();
}
// Neither app has an Edit menu to supply Select All.
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if (self.window.firstResponder == self &&
        (event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) ==
            NSEventModifierFlagCommand &&
        [event.charactersIgnoringModifiers isEqual:@"a"]) {
        [self selectAll:nil];
        return YES;
    }
    return [super performKeyEquivalent:event];
}
- (void)selectAll:(id)sender {
    [super selectAll:sender];
    if (self.onSelect)
        self.onSelect();
}
// A context menu acts on the picture under the pointer, or on the selection it belongs to.
- (NSMenu *)menuForEvent:(NSEvent *)event {
    NSIndexPath *path =
        [self indexPathForItemAtPoint:[self convertPoint:event.locationInWindow fromView:nil]];
    if (!self.menu || !path)
        return nil;
    if (![self.selectionIndexPaths containsObject:path]) {
        self.selectionIndexPaths = [NSSet setWithObject:path];
        if (self.onSelect)
            self.onSelect();
    }
    return self.menu;
}
- (void)keyDown:(NSEvent *)event {
    if (isDeleteKey(event))
        self.onDelete();
    else
        [super keyDown:event];
}
@end
static inline LibraryGrid *libraryGrid(id owner, SEL open, CGFloat side, CGFloat margin) {
    NSCollectionViewFlowLayout *flow = [NSCollectionViewFlowLayout new];
    flow.itemSize = NSMakeSize(side, side);
    flow.minimumInteritemSpacing = flow.minimumLineSpacing = 12;
    flow.sectionInset = NSEdgeInsetsMake(20, margin, 22, margin);
    LibraryGrid *grid = [[LibraryGrid alloc] initWithFrame:NSMakeRect(0, 0, 400, 400)];
    grid.collectionViewLayout = flow;
    grid.dataSource = owner;
    grid.delegate = owner;
    grid.selectable = grid.allowsMultipleSelection = YES;
    grid.backgroundColors = @[ NSColor.clearColor ];
    [grid registerClass:GridItem.class forItemWithIdentifier:@"picture"];
    [grid setDraggingSourceOperationMask:NSDragOperationCopy forLocal:NO];
    NSClickGestureRecognizer *twice = [[NSClickGestureRecognizer alloc] initWithTarget:owner
                                                                                action:open];
    twice.numberOfClicksRequired = 2;
    twice.delaysPrimaryMouseButtonEvents = NO;
    [grid addGestureRecognizer:twice];
    return grid;
}
static inline NSCollectionViewItem *gridItem(NSCollectionView *view, NSIndexPath *path,
                                             NSURL *url) {
    NSCollectionViewItem *item = [view makeItemWithIdentifier:@"picture" forIndexPath:path];
    showThumbnail((ThumbnailView *)item.imageView, url);
    item.imageView.accessibilityLabel = url.lastPathComponent;
    return item;
}
static inline NSArray<NSURL *> *chosenFiles(NSCollectionView *grid, NSArray<NSURL *> *files) {
    NSMutableIndexSet *rows = [NSMutableIndexSet indexSet];
    for (NSIndexPath *path in grid.selectionIndexPaths)
        if (path.item < files.count)
            [rows addIndex:path.item];
    return [files objectsAtIndexes:rows] ?: @[];
}
// Reload without losing what was selected.
static inline void reloadGrid(NSCollectionView *grid, NSArray<NSURL *> *files, NSArray *chosen) {
    [grid reloadData];
    NSSet *keep = [NSSet setWithArray:chosen];
    NSMutableSet *paths = [NSMutableSet set];
    [files enumerateObjectsUsingBlock:^(NSURL *url, NSUInteger i, BOOL *stop) {
      if ([keep containsObject:url])
          [paths addObject:[NSIndexPath indexPathForItem:i inSection:0]];
    }];
    grid.selectionIndexPaths = paths;
}
static inline NSSegmentedControl *layoutSwitch(id target, SEL action, NSString *list,
                                               NSString *symbol) {
    NSSegmentedControl *control = [NSSegmentedControl
        segmentedControlWithImages:@[
            [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:list],
            [NSImage imageWithSystemSymbolName:@"square.grid.2x2" accessibilityDescription:@"Grid"]
        ]
                      trackingMode:NSSegmentSwitchTrackingSelectOne
                            target:target
                            action:action];
    [control setToolTip:list forSegment:0];
    [control setToolTip:@"Grid" forSegment:1];
    return control;
}
