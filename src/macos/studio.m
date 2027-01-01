#import "retention.h"
#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
typedef struct {
    int kind, x, y, u, v;
} Shape;
extern void silicon_render_pixels(const unsigned char *, uint32_t, uint32_t, const Shape *, size_t,
                                  void (*)(const unsigned char *, size_t));
// Synchronous callback on the main thread.
static NSData *output;
static void receive(const unsigned char *bytes, size_t count) {
    output = [NSData dataWithBytes:bytes length:count];
}
#import "library.h"

// Decode upright at full size. Studio draws and exports these same pixels, so annotations stay
// aligned. An ordinary PNG is upright and correctly named, and can be saved in place.
static CGImageRef copyUpright(NSURL *url, BOOL *png) CF_RETURNS_RETAINED {
    CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    CGImageRef image = NULL;
    size_t index = src ? CGImageSourceGetPrimaryImageIndex(src) : 0;
    NSDictionary *info =
        src ? CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, index, NULL)) : nil;
    *png = src && CFEqual(CGImageSourceGetType(src) ?: CFSTR(""), CFSTR("public.png")) &&
           [url.pathExtension.lowercaseString isEqual:@"png"] &&
           [info[(id)kCGImagePropertyOrientation] intValue] <= 1;
    if (src) {
        long long w = [info[(id)kCGImagePropertyPixelWidth] longLongValue],
                  h = [info[(id)kCGImagePropertyPixelHeight] longLongValue];
        // Match the renderer's limits before allocating.
        if (w > 0 && h > 0 && w <= 65535 && h <= 65535 && w * h <= 100000000)
            image = *png ? CGImageSourceCreateImageAtIndex(
                               src, index,
                               (__bridge CFDictionaryRef)
                                   @{(id)kCGImageSourceShouldCacheImmediately : @YES})
                         : CGImageSourceCreateThumbnailAtIndex(
                               src, index, (__bridge CFDictionaryRef) @{
                                   (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
                                   (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
                                   (id)kCGImageSourceShouldCacheImmediately : @YES,
                                   (id)kCGImageSourceThumbnailMaxPixelSize : @(MAX(w, h))
                               });
    }
    if (src)
        CFRelease(src);
    return image;
}
// The exported PNG carries no profile, so convert display and wide color to sRGB first.
static void render(CGImageRef image, NSData *marks) {
    size_t w = CGImageGetWidth(image), h = CGImageGetHeight(image);
    NSMutableData *pixels = [NSMutableData dataWithLength:w * h * 4];
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef context = CGBitmapContextCreate(
        pixels.mutableBytes, w, h, 8, w * 4, space,
        (CGBitmapInfo)kCGImageAlphaPremultipliedLast | (CGBitmapInfo)kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!context)
        return;
    CGContextSetBlendMode(context, kCGBlendModeCopy);
    CGContextDrawImage(context, CGRectMake(0, 0, w, h), image);
    CGContextRelease(context);
    silicon_render_pixels(pixels.bytes, (uint32_t)w, (uint32_t)h, marks.bytes,
                          marks.length / sizeof(Shape), receive);
}
@interface Canvas : NSView
@property NSImage *image;
@property NSMutableData *marks;
@property int tool;
@property BOOL drawing;
@property Shape pending;
@end
@implementation Canvas
- (BOOL)isFlipped {
    return YES;
}
- (NSRect)area {
    NSSize s = self.image.size;
    if (!s.width || !s.height)
        return NSZeroRect;
    CGFloat scale =
        MIN((self.bounds.size.width - 36) / s.width, (self.bounds.size.height - 36) / s.height);
    return NSMakeRect((self.bounds.size.width - scale * s.width) / 2,
                      (self.bounds.size.height - scale * s.height) / 2, scale * s.width,
                      scale * s.height);
}
- (NSPoint)pixel:(NSEvent *)event {
    NSRect r = self.area;
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    NSSize s = self.image.size;
    return NSMakePoint(MAX(0, MIN(s.width - 1, (p.x - r.origin.x) * s.width / r.size.width)),
                       MAX(0, MIN(s.height - 1, (p.y - r.origin.y) * s.height / r.size.height)));
}
- (void)mouseDown:(NSEvent *)e {
    if (!NSPointInRect([self convertPoint:e.locationInWindow fromView:nil], self.area))
        return;
    NSPoint p = [self pixel:e];
    self.pending = (Shape){self.tool, p.x, p.y, p.x, p.y};
    self.drawing = YES;
}
- (void)mouseDragged:(NSEvent *)e {
    if (!self.drawing)
        return;
    NSPoint p = [self pixel:e];
    Shape s = self.pending;
    s.u = p.x;
    s.v = p.y;
    self.pending = s;
    self.needsDisplay = YES;
}
- (void)mouseUp:(NSEvent *)e {
    if (!self.drawing)
        return;
    [self mouseDragged:e];
    self.drawing = NO;
    Shape s = self.pending;
    if (s.x != s.u || s.y != s.v)
        [self.marks appendBytes:&s length:sizeof s];
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)dirty {
    if (!self.image) {
        [@"Select a screenshot to edit"
               drawAtPoint:NSMakePoint(30, 40)
            withAttributes:@{NSForegroundColorAttributeName : NSColor.secondaryLabelColor}];
        return;
    }
    NSRect r = self.area;
    [self.image drawInRect:r
                  fromRect:NSZeroRect
                 operation:NSCompositingOperationSourceOver
                  fraction:1
            respectFlipped:YES
                     hints:nil];
    NSRectClip(r);
    CGFloat scale = r.size.width / self.image.size.width;
    NSAffineTransform *t = [NSAffineTransform transform];
    [t translateXBy:r.origin.x yBy:r.origin.y];
    [t scaleBy:scale];
    [t concat];
    [[NSColor colorWithSRGBRed:1 green:80. / 255 blue:24. / 255 alpha:1] setStroke];
    NSUInteger count = self.marks.length / sizeof(Shape);
    for (NSUInteger i = 0; i < count + self.drawing; i++) {
        Shape s = i == count ? self.pending : ((const Shape *)self.marks.bytes)[i];
        NSRect rect = NSMakeRect(MIN(s.x, s.u), MIN(s.y, s.v), abs(s.x - s.u), abs(s.y - s.v));
        NSBezierPath *p = [NSBezierPath bezierPath];
        if (s.kind == 0) {
            [p moveToPoint:NSMakePoint(s.x, s.y)];
            [p lineToPoint:NSMakePoint(s.u, s.v)];
            double angle = atan2(s.v - s.y, s.u - s.x);
            for (int side = -1; side <= 1; side += 2) {
                [p moveToPoint:NSMakePoint(s.u, s.v)];
                [p lineToPoint:NSMakePoint(s.u - 20 * cos(angle + side * .5),
                                           s.v - 20 * sin(angle + side * .5))];
            }
        } else if (s.kind == 1)
            [p appendBezierPathWithRect:rect];
        else
            [p appendBezierPathWithOvalInRect:rect];
        p.lineWidth = 4;
        [p stroke];
    }
}
@end

// Pictures only. The file name is available to assistive technology.
@interface GridItem : NSCollectionViewItem
@end
@implementation GridItem
- (void)loadView {
    NSView *box = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 160, 160)];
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
    [self highlight];
}
- (void)setSelected:(BOOL)selected {
    [super setSelected:selected];
    [self highlight];
}
- (void)highlight {
    self.view.layer.borderWidth = self.selected ? 3 : 0;
    self.view.layer.borderColor = NSColor.controlAccentColor.CGColor;
    self.view.layer.backgroundColor =
        [NSColor.labelColor colorWithAlphaComponent:self.selected ? .14 : .05].CGColor;
}
@end
@interface LibraryGrid : NSCollectionView
@property(copy) void (^onDelete)(void);
@end
@implementation LibraryGrid
- (void)keyDown:(NSEvent *)event {
    if (isDeleteKey(event))
        self.onDelete();
    else
        [super keyDown:event];
}
@end

@interface Studio
    : NSObject <NSApplicationDelegate, NSTableViewDelegate, NSTableViewDataSource, NSWindowDelegate,
                NSCollectionViewDataSource, NSCollectionViewDelegate>
@property NSWindow *window;
@property LibraryTable *table;
@property LibraryGrid *grid;
@property NSScrollView *sidebar, *gridScroll;
@property NSStackView *bar;
@property NSSegmentedControl *layout;
@property NSArray<NSView *> *editorViews;
@property Canvas *canvas;
@property NSURL *folder, *current;
@property NSArray<NSURL *> *files;
@property NSTextField *status;
@property NSButton *pinButton, *saveButton, *selectAll;
@property dispatch_source_t watcher;
@property BOOL refreshing;
@property NSDate *loaded, *noted;
// The annotations already written to the open file. Undo still works after saving.
@property NSData *saved;
// The fixture replaces these so it never opens a dialog or uses the real Trash.
@property(copy) NSModalResponse (^ask)(NSAlert *);
@property(copy) BOOL (^trash)(NSURL *, NSError **);
@property BOOL isPNG;
@end
@implementation Studio
- (void)note:(NSString *)text {
    self.status.stringValue = text;
    self.noted = NSDate.date;
}
- (BOOL)held {
    return self.canvas.marks.length || self.saved.length;
}
- (BOOL)dirty {
    return self.held && ![self.canvas.marks isEqual:self.saved ?: NSData.data];
}
- (void)refresh {
    NSError *error = nil;
    NSSet *chosen = [NSSet setWithArray:self.gridSelection];
    self.files = libraryFiles(self.folder, &error);
    self.refreshing = YES;
    [self.table reloadData];
    [self.grid reloadData];
    NSMutableSet *paths = [NSMutableSet set];
    [self.files enumerateObjectsUsingBlock:^(NSURL *url, NSUInteger i, BOOL *stop) {
      if ([chosen containsObject:url])
          [paths addObject:[NSIndexPath indexPathForItem:i inSection:0]];
    }];
    self.grid.selectionIndexPaths = paths;
    NSInteger row = self.current ? [self.files indexOfObject:self.current] : NSNotFound;
    if (row == NSNotFound && !self.held && self.files.count)
        row = 0;
    if (row != NSNotFound) {
        [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
        if (!self.held)
            [self load:self.files[row]];
    } else if (!self.held) {
        self.current = nil;
        self.pinButton.enabled = self.saveButton.enabled = NO;
        self.window.title = @"Silicon Studio";
        self.canvas.image = nil;
        self.canvas.needsDisplay = YES;
    }
    self.refreshing = NO;
    if (error)
        [self note:error.localizedDescription];
    else if (!self.noted || self.noted.timeIntervalSinceNow < -3)
        [self summarize];
}
- (void)summarize {
    NSUInteger picked = self.grid.selectionIndexPaths.count;
    self.status.stringValue =
        !self.gridScroll.hidden && picked
            ? [NSString stringWithFormat:@"%lu of %lu selected   •   Drag to share", picked,
                                         self.files.count]
            : [NSString stringWithFormat:@"%lu screenshots   •   Drag a thumbnail to share",
                                         self.files.count];
}
- (void)load:(NSURL *)url {
    BOOL png = NO;
    NSImage *image = nil;
    CGImageRef pixels = copyUpright(url, &png);
    if (pixels) {
        image = [[NSImage alloc] initWithCGImage:pixels size:NSZeroSize];
        CGImageRelease(pixels);
    }
    self.isPNG = png;
    self.saved = nil;
    self.saveButton.enabled = image && png;
    self.saveButton.toolTip = png ? @"Save your changes to this screenshot (⌘S)"
                                  : @"Photos keep their original. Use Save Copy.";
    self.canvas.image = image;
    self.canvas.marks = [NSMutableData data];
    self.canvas.drawing = NO;
    self.canvas.needsDisplay = YES;
    self.current = url;
    [self updatePin];
    self.loaded = [NSFileManager.defaultManager attributesOfItemAtPath:url.path error:nil]
                      .fileModificationDate;
    self.window.title = url.lastPathComponent;
    if (!image)
        [self note:@"Cannot open this image."];
}
- (NSInteger)numberOfRowsInTableView:(NSTableView *)t {
    return self.files.count;
}
- (NSView *)tableView:(NSTableView *)t
    viewForTableColumn:(NSTableColumn *)column
                   row:(NSInteger)row {
    ThumbnailView *v = [t makeViewWithIdentifier:@"thumb" owner:nil] ?: [ThumbnailView new];
    v.identifier = @"thumb";
    v.imageScaling = NSImageScaleProportionallyDown;
    showThumbnail(v, self.files[row]);
    v.toolTip = self.files[row].lastPathComponent;
    return v;
}
- (id<NSPasteboardWriting>)tableView:(NSTableView *)t pasteboardWriterForRow:(NSInteger)row {
    return self.files[row];
}
// Returns NO to stay on the current image.
- (BOOL)resolveEdits {
    if (!self.dirty)
        return YES;
    NSAlert *a = [NSAlert new];
    a.messageText =
        [NSString stringWithFormat:@"Save your changes to “%@”?", self.current.lastPathComponent];
    if (!self.isPNG)
        a.informativeText = @"The original photo stays as it is. Your edits go into a new copy.";
    [a addButtonWithTitle:self.isPNG ? @"Save" : @"Save Copy"];
    [a addButtonWithTitle:@"Cancel"];
    [a addButtonWithTitle:@"Don’t Save"];
    NSModalResponse answer = self.ask(a);
    if (answer == NSAlertFirstButtonReturn)
        return self.isPNG ? [self writeInPlace] : [self writeCopy] != nil;
    return answer == NSAlertThirdButtonReturn;
}
- (BOOL)windowShouldClose:(NSWindow *)w {
    return [self resolveEdits];
}
- (BOOL)tableView:(NSTableView *)t shouldSelectRow:(NSInteger)row {
    return self.refreshing || [self.current isEqual:self.files[row]] || [self resolveEdits];
}
- (void)tableViewSelectionDidChange:(NSNotification *)n {
    NSInteger row = self.table.selectedRow;
    if (!self.refreshing && row >= 0 && row < self.files.count &&
        ![self.current isEqual:self.files[row]])
        [self load:self.files[row]];
}
- (void)tool:(NSSegmentedControl *)s {
    self.canvas.tool = (int)s.selectedSegment;
}
- (void)undo:(id)sender {
    if (self.canvas.marks.length) {
        self.canvas.marks.length -= sizeof(Shape);
        self.canvas.needsDisplay = YES;
    }
}
- (BOOL)unchangedOnDisk {
    NSDate *date = [NSFileManager.defaultManager attributesOfItemAtPath:self.current.path error:nil]
                       .fileModificationDate;
    return date && [date isEqual:self.loaded];
}
- (NSData *)png {
    if (!self.canvas.image)
        return nil;
    // An untouched screenshot keeps its exact file contents.
    if (self.isPNG && !self.held && self.unchangedOnDisk)
        return [NSData dataWithContentsOfURL:self.current];
    render([self.canvas.image CGImageForProposedRect:NULL context:nil hints:nil],
           self.canvas.marks);
    NSData *result = output;
    output = nil;
    if (!result)
        [self note:@"Could not render this image."];
    return result;
}
- (void)copyImage:(id)sender {
    NSData *data = self.png;
    if (!data)
        return;
    NSPasteboard *p = NSPasteboard.generalPasteboard;
    [p clearContents];
    [self note:[p setData:data forType:NSPasteboardTypePNG] ? @"Copied PNG" : @"Copy failed"];
}
- (void)updatePin {
    CaptureMarker m;
    BOOL managed = readCapture(self.current, &m);
    self.pinButton.enabled = managed;
    self.pinButton.title = managed && m.pinned ? @"Unpin" : @"Pin";
    self.pinButton.toolTip = managed ? @"Keep a pinned capture out of automatic cleanup"
                                     : @"This file is excluded from automatic cleanup";
}
- (void)pin:(id)sender {
    CaptureMarker m;
    if (!readCapture(self.current, &m) || !pinCapture(self.current, !m.pinned))
        [self note:@"Could not update the pin."];
    else
        [self note:m.pinned ? @"Unpinned. Your cleanup setting applies."
                            : @"Pinned. Automatic cleanup will keep this screenshot."];
    [self updatePin];
}
- (BOOL)writeInPlace {
    if (!self.isPNG) {
        [self note:@"Photos keep their original. Use Save Copy."];
        return NO;
    }
    if (!self.dirty) {
        [self note:@"No changes to save."];
        return YES;
    }
    if (!self.unchangedOnDisk) {
        [self note:@"This file was moved or changed. Use Save Copy to keep your edits."];
        return NO;
    }
    NSData *data = self.png;
    if (!data)
        return NO;
    // Saving creates a new file on disk. Carry the capture marker and its pin across.
    CaptureMarker m;
    BOOL managed = readCapture(self.current, &m);
    NSError *error = nil;
    if (![data writeToURL:self.current options:NSDataWritingAtomic error:&error]) {
        [self note:error.localizedDescription];
        return NO;
    }
    NSURL *url = [NSURL fileURLWithPath:self.current.path];
    if (managed) {
        removexattr(url.fileSystemRepresentation, markerKey, XATTR_NOFOLLOW);
        if (!markCapture(url) || (m.pinned && !pinCapture(url, YES)))
            NSLog(@"Silicon could not keep the cleanup marker. The saved file will be kept.");
    }
    self.saved = [self.canvas.marks copy];
    self.loaded = [NSFileManager.defaultManager attributesOfItemAtPath:url.path error:nil]
                      .fileModificationDate;
    [self updatePin];
    [self note:@"Saved"];
    return YES;
}
- (void)save:(id)sender {
    if ([self writeInPlace])
        [self refresh];
}
- (NSURL *)writeCopy {
    NSData *data = self.png;
    if (!data)
        return nil;
    NSURL *url = freshFile(self.folder, NSDate.date);
    NSError *error = nil;
    if (![data writeToURL:url options:NSDataWritingWithoutOverwriting error:&error]) {
        [self note:error.localizedDescription];
        return nil;
    }
    return url;
}
- (void)saveCopy:(id)sender {
    NSURL *url = [self writeCopy];
    if (!url)
        return;
    [self load:url];
    [self note:@"Saved a copy"];
    [self refresh];
    [self.table scrollRowToVisible:self.table.selectedRow];
}
- (void)remove:(NSArray<NSURL *> *)urls {
    if (!urls.count)
        return;
    BOOL edited = self.dirty && [urls containsObject:self.current];
    if (urls.count > 1 || edited) {
        NSAlert *a = [NSAlert new];
        a.messageText = urls.count > 1
                            ? [NSString stringWithFormat:@"Move %lu images to Trash?", urls.count]
                            : @"Move this image to Trash?";
        a.informativeText = edited ? @"Your unsaved annotations will be lost."
                                   : @"You can restore them from Trash.";
        [a addButtonWithTitle:@"Move to Trash"];
        [a addButtonWithTitle:@"Cancel"];
        if (self.ask(a) != NSAlertFirstButtonReturn)
            return;
    }
    NSUInteger row = self.current ? [self.files indexOfObject:self.current] : NSNotFound;
    NSMutableSet *gone = [NSMutableSet set];
    NSError *error = nil;
    for (NSURL *url in urls)
        if (self.trash(url, &error))
            [gone addObject:url];
    if (self.current && [gone containsObject:self.current]) {
        // Continue with the nearest remaining image.
        NSURL *next = nil;
        for (NSUInteger i = row; row != NSNotFound && i < self.files.count && !next; i++)
            next = [gone containsObject:self.files[i]] ? nil : self.files[i];
        for (NSUInteger i = row; row != NSNotFound && i > 0 && !next; i--)
            next = [gone containsObject:self.files[i - 1]] ? nil : self.files[i - 1];
        self.canvas.marks = [NSMutableData data];
        self.saved = nil;
        self.current = next;
    }
    [self note:gone.count < urls.count
                   ? [NSString stringWithFormat:@"%lu could not be moved to Trash. %@",
                                                urls.count - gone.count,
                                                error.localizedDescription ?: @""]
               : gone.count > 1 ? [NSString stringWithFormat:@"Moved %lu to Trash", gone.count]
                                : @"Moved to Trash"];
    [self refresh];
}
- (NSArray<NSURL *> *)gridSelection {
    NSMutableIndexSet *rows = [NSMutableIndexSet indexSet];
    for (NSIndexPath *path in self.grid.selectionIndexPaths)
        if (path.item < self.files.count)
            [rows addIndex:path.item];
    return [self.files objectsAtIndexes:rows] ?: @[];
}
- (void)removeSelected:(id)sender {
    [self remove:!self.gridScroll.hidden ? self.gridSelection
                 : self.current          ? @[ self.current ]
                                         : @[]];
}
- (void)selectAll:(id)sender {
    [self.grid selectAll:sender];
    [self summarize];
}
- (void)showGrid:(BOOL)grid {
    self.layout.selectedSegment = grid;
    self.gridScroll.hidden = !grid;
    self.sidebar.hidden = self.canvas.hidden = grid;
    self.selectAll.hidden = !grid;
    for (NSView *view in self.editorViews)
        view.hidden = grid;
    CGFloat left = grid ? 20 : 210;
    NSRect bar = self.bar.frame, status = self.status.frame;
    bar.origin.x = status.origin.x = left;
    self.bar.frame = bar;
    self.status.frame = status;
    [self.window makeFirstResponder:grid ? self.grid : self.table];
    [self summarize];
}
- (void)switchLayout:(NSSegmentedControl *)control {
    [self showGrid:control.selectedSegment == 1];
    [NSUserDefaults.standardUserDefaults setBool:control.selectedSegment == 1 forKey:@"StudioGrid"];
}
- (NSInteger)collectionView:(NSCollectionView *)view numberOfItemsInSection:(NSInteger)section {
    return self.files.count;
}
- (NSCollectionViewItem *)collectionView:(NSCollectionView *)view
     itemForRepresentedObjectAtIndexPath:(NSIndexPath *)path {
    NSCollectionViewItem *item = [view makeItemWithIdentifier:@"picture" forIndexPath:path];
    NSURL *url = self.files[path.item];
    showThumbnail((ThumbnailView *)item.imageView, url);
    item.imageView.accessibilityLabel = url.lastPathComponent;
    return item;
}
- (void)collectionView:(NSCollectionView *)view
    didSelectItemsAtIndexPaths:(NSSet<NSIndexPath *> *)paths {
    [self summarize];
}
- (void)collectionView:(NSCollectionView *)view
    didDeselectItemsAtIndexPaths:(NSSet<NSIndexPath *> *)paths {
    [self summarize];
}
- (id<NSPasteboardWriting>)collectionView:(NSCollectionView *)view
           pasteboardWriterForItemAtIndexPath:(NSIndexPath *)path {
    return self.files[path.item];
}
- (void)openPicture:(NSGestureRecognizer *)click {
    NSIndexPath *path = [self.grid indexPathForItemAtPoint:[click locationInView:self.grid]];
    if (path)
        [self openFile:self.files[path.item].lastPathComponent];
}
- (void)openFile:(NSString *)name {
    if (NSApp.activationPolicy != NSApplicationActivationPolicyProhibited) {
        [self.window makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
    }
    [self refresh];
    // An empty name opens the library in the last view used.
    if (!name.length)
        return;
    [self showGrid:NO];
    NSInteger row =
        [self.files indexOfObjectPassingTest:^BOOL(NSURL *url, NSUInteger index, BOOL *stop) {
          return [url.lastPathComponent isEqual:name];
        }];
    if (row == NSNotFound) {
        [self note:@"That screenshot is no longer available."];
        return;
    }
    if (![self.current isEqual:self.files[row]]) {
        NSURL *target = self.files[row];
        if (![self resolveEdits])
            return;
        [self load:target];
        [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
    }
    [self.table scrollRowToVisible:row];
}
// Read only the private parent pipe. A NUL terminator also supports newlines in filenames.
- (void)listenForFiles {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
      char *buffer = NULL;
      size_t capacity = 0;
      while (getdelim(&buffer, &capacity, 0, stdin) > 0)
          @autoreleasepool {
              NSString *name = [NSString stringWithUTF8String:buffer];
              if (name)
                  dispatch_async(dispatch_get_main_queue(), ^{
                    [self openFile:name];
                  });
          }
      free(buffer);
    });
}
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    NSArray *args = NSProcessInfo.processInfo.arguments;
    if (args.count < 2) {
        [NSApp terminate:nil];
        return;
    }
    BOOL testing = [args[1] isEqual:@"--self-test"];
    self.ask = ^NSModalResponse(NSAlert *alert) {
      return [alert runModal];
    };
    self.trash = ^BOOL(NSURL *url, NSError **error) {
      return [NSFileManager.defaultManager trashItemAtURL:url resultingItemURL:nil error:error];
    };
    if (testing) {
        self.folder =
            [NSURL fileURLWithPath:[NSTemporaryDirectory()
                                       stringByAppendingPathComponent:NSUUID.UUID.UUIDString]
                       isDirectory:YES];
        if (![NSFileManager.defaultManager createDirectoryAtURL:self.folder
                                    withIntermediateDirectories:NO
                                                     attributes:nil
                                                          error:nil])
            exit(1);
        NSBitmapImageRep *bitmap =
            [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                    pixelsWide:180
                                                    pixelsHigh:120
                                                 bitsPerSample:8
                                               samplesPerPixel:4
                                                      hasAlpha:YES
                                                      isPlanar:NO
                                                colorSpaceName:NSDeviceRGBColorSpace
                                                   bytesPerRow:0
                                                  bitsPerPixel:32];
        memset(bitmap.bitmapData, 255, bitmap.bytesPerRow * 120);
        NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        [png writeToURL:[self.folder URLByAppendingPathComponent:@"Original.png"] atomically:YES];
    } else
        self.folder = [NSURL fileURLWithPath:args[1] isDirectory:YES];
    self.window = [[NSWindow alloc]
        initWithContentRect:NSMakeRect(0, 0, 960, 620)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                            NSWindowStyleMaskResizable | NSWindowStyleMaskMiniaturizable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    self.window.title = @"Silicon Studio";
    self.window.delegate = self;
    self.window.releasedWhenClosed = NO;
    self.window.minSize = NSMakeSize(960, 420);
    NSView *root = self.window.contentView;
    __weak Studio *owner = self;
    self.table = [LibraryTable new];
    self.table.onDelete = ^{
      [owner removeSelected:nil];
    };
    self.table.headerView = nil;
    self.table.rowHeight = 106;
    self.table.delegate = self;
    self.table.dataSource = self;
    self.table.allowsEmptySelection = NO;
    NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"History"];
    column.width = 174;
    [self.table addTableColumn:column];
    [self.table setDraggingSourceOperationMask:NSDragOperationCopy forLocal:NO];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 190, 620)];
    scroll.hasVerticalScroller = YES;
    scroll.documentView = self.table;
    scroll.autoresizingMask = NSViewHeightSizable;
    [root addSubview:scroll];
    self.sidebar = scroll;
    NSCollectionViewFlowLayout *flow = [NSCollectionViewFlowLayout new];
    flow.itemSize = NSMakeSize(160, 160);
    flow.minimumInteritemSpacing = flow.minimumLineSpacing = 12;
    flow.sectionInset = NSEdgeInsetsMake(8, 20, 20, 20);
    self.grid = [[LibraryGrid alloc] initWithFrame:NSMakeRect(0, 0, 960, 532)];
    self.grid.collectionViewLayout = flow;
    self.grid.dataSource = self;
    self.grid.delegate = self;
    self.grid.selectable = self.grid.allowsMultipleSelection = YES;
    self.grid.backgroundColors = @[ NSColor.windowBackgroundColor ];
    [self.grid registerClass:GridItem.class forItemWithIdentifier:@"picture"];
    [self.grid setDraggingSourceOperationMask:NSDragOperationCopy forLocal:NO];
    self.grid.onDelete = ^{
      [owner removeSelected:nil];
    };
    NSClickGestureRecognizer *twice =
        [[NSClickGestureRecognizer alloc] initWithTarget:self action:@selector(openPicture:)];
    twice.numberOfClicksRequired = 2;
    twice.delaysPrimaryMouseButtonEvents = NO;
    [self.grid addGestureRecognizer:twice];
    self.gridScroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 34, 960, 532)];
    self.gridScroll.hasVerticalScroller = YES;
    self.gridScroll.documentView = self.grid;
    self.gridScroll.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    self.gridScroll.hidden = YES;
    [root addSubview:self.gridScroll];
    self.canvas = [[Canvas alloc] initWithFrame:NSMakeRect(190, 34, 770, 532)];
    self.canvas.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [root addSubview:self.canvas];
    NSSegmentedControl *tools =
        [NSSegmentedControl segmentedControlWithLabels:@[ @"Arrow", @"Box", @"Circle" ]
                                          trackingMode:NSSegmentSwitchTrackingSelectOne
                                                target:self
                                                action:@selector(tool:)];
    tools.selectedSegment = 0;
    self.pinButton = [NSButton buttonWithTitle:@"Pin" target:self action:@selector(pin:)];
    self.pinButton.enabled = NO;
    self.layout = [NSSegmentedControl
        segmentedControlWithImages:@[
            [NSImage imageWithSystemSymbolName:@"sidebar.left" accessibilityDescription:@"Editor"],
            [NSImage imageWithSystemSymbolName:@"square.grid.2x2" accessibilityDescription:@"Grid"]
        ]
                      trackingMode:NSSegmentSwitchTrackingSelectOne
                            target:self
                            action:@selector(switchLayout:)];
    [self.layout setToolTip:@"Editor" forSegment:0];
    [self.layout setToolTip:@"Grid" forSegment:1];
    NSButton * (^button)(NSString *, SEL, NSString *, NSString *) =
        ^NSButton *(NSString *title, SEL action, NSString *key, NSString *tip) {
          NSButton *b = [NSButton buttonWithTitle:title target:self action:action];
          b.keyEquivalent = key;
          b.keyEquivalentModifierMask = NSEventModifierFlagCommand;
          b.toolTip = tip;
          return b;
        };
    self.saveButton = button(@"Save", @selector(save:), @"s", nil);
    self.saveButton.enabled = NO;
    self.selectAll = button(@"Select All", @selector(selectAll:), @"a", @"Select every image (⌘A)");
    NSButton *undo = button(@"Undo", @selector(undo:), @"z", @"Undo the last shape (⌘Z)");
    NSButton *copy = button(@"Copy", @selector(copyImage:), @"c", @"Copy the image (⌘C)");
    NSButton *saveCopy = button(@"Save Copy", @selector(saveCopy:), @"", @"Keep the original");
    NSButton *delete = button(@"Delete", @selector(removeSelected:), @"\b", @"Move to Trash (⌘⌫)");
    self.editorViews = @[ tools, self.pinButton, undo, copy, self.saveButton, saveCopy ];
    NSStackView *bar = [NSStackView stackViewWithViews:@[
        self.layout, tools, self.pinButton, undo, copy, self.saveButton, saveCopy, self.selectAll,
        delete
    ]];
    bar.frame = NSMakeRect(210, 573, 740, 34);
    bar.autoresizingMask = NSViewMinYMargin;
    self.bar = bar;
    [root addSubview:bar];
    self.status = [NSTextField labelWithString:@""];
    self.status.frame = NSMakeRect(210, 8, 700, 22);
    self.status.textColor = NSColor.secondaryLabelColor;
    self.status.autoresizingMask = NSViewWidthSizable;
    [root addSubview:self.status];
    int fd = open(self.folder.fileSystemRepresentation, O_EVTONLY);
    if (fd >= 0) {
        self.watcher = dispatch_source_create(DISPATCH_SOURCE_TYPE_VNODE, fd,
                                              DISPATCH_VNODE_WRITE | DISPATCH_VNODE_RENAME |
                                                  DISPATCH_VNODE_DELETE,
                                              dispatch_get_main_queue());
        __weak Studio *weak = self;
        dispatch_source_set_event_handler(self.watcher, ^{
          [weak refresh];
        });
        dispatch_source_set_cancel_handler(self.watcher, ^{
          close(fd);
        });
        dispatch_resume(self.watcher);
    }
    [self showGrid:!testing && [NSUserDefaults.standardUserDefaults boolForKey:@"StudioGrid"]];
    [self refresh];
    if (testing) {
        BOOL passed = [self exerciseStudio] && [self exercisePhotos] && [self exerciseLibrary];
        [NSFileManager.defaultManager removeItemAtURL:self.folder error:nil];
        puts(passed ? "Studio fixture passed" : "Studio fixture failed");
        exit(passed ? 0 : 1);
    }
    if (args.count >= 3) {
        [self openFile:args[2]];
        if (args.count >= 4 && [args[3] isEqual:@"--listen"])
            [self listenForFiles];
    }
    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}
- (BOOL)exerciseStudio {
    [self.window.contentView layoutSubtreeIfNeeded];
    if (self.files.count != 1 || !self.canvas.image || !thumbnail(self.current))
        return NO;
    NSURL *original = self.current;
    NSData *before = self.png;
    // Exercise the same coordinate transformation and event handlers as a live drag.
    NSRect area = self.canvas.area;
    NSEvent * (^event)(NSEventType, double, double) =
        ^NSEvent *(NSEventType type, double x, double y) {
          NSPoint point = NSMakePoint(area.origin.x + (x + .5) * area.size.width / 180,
                                      area.origin.y + (y + .5) * area.size.height / 120);
          return [NSEvent mouseEventWithType:type
                                    location:[self.canvas convertPoint:point toView:nil]
                               modifierFlags:0
                                   timestamp:0
                                windowNumber:self.window.windowNumber
                                     context:nil
                                 eventNumber:0
                                  clickCount:1
                                    pressure:1];
        };
    for (int i = 0; i < 4; i++) {
        self.canvas.tool = i % 3;
        [self.canvas mouseDown:event(NSEventTypeLeftMouseDown, 10, 10)];
        [self.canvas mouseDragged:event(NSEventTypeLeftMouseDragged, 40, 30)];
        [self.canvas mouseUp:event(NSEventTypeLeftMouseUp, 70, 60)];
    }
    [self undo:nil];
    if (self.canvas.marks.length != 3 * sizeof(Shape))
        return NO;
    [self saveCopy:nil];
    if (self.files.count != 2 || [self.current isEqual:original] ||
        ![before isEqual:[NSData dataWithContentsOfURL:original]])
        return NO;
    NSInteger row = [self.files indexOfObject:self.current];
    NSURL *drag = (NSURL *)[self tableView:self.table pasteboardWriterForRow:row];
    NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
    BOOL written = [board writeObjects:@[ drag ]];
    NSURL *received = [board readObjectsForClasses:@[ [NSURL class] ]
                                           options:@{NSPasteboardURLReadingFileURLsOnlyKey : @YES}]
                          .firstObject;
    [board releaseGlobally];
    if (!written || ![received isEqual:self.current])
        return NO;
    [self openFile:original.lastPathComponent];
    if (![self.current isEqual:original] ||
        self.table.selectedRow != [self.files indexOfObject:original])
        return NO;
    NSBitmapImageRep *edited =
        [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfURL:drag]];
    return drag.isFileURL && edited.pixelsWide == 180 && edited.pixelsHigh == 120 &&
           [edited colorAtX:40 y:10].greenComponent < 0.8;
}
// Sideways Display P3 photos: the file's left half is green, which is the top half upright.
- (BOOL)exercisePhotos {
    CGColorSpaceRef p3 = CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3);
    CGContextRef c = CGBitmapContextCreate(NULL, 180, 120, 8, 0, p3,
                                           (CGBitmapInfo)kCGImageAlphaNoneSkipLast);
    CGContextSetRGBFillColor(c, 1, 1, 1, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 180, 120));
    CGFloat parts[] = {.2, .6, .2, 1};
    CGColorRef green = CGColorCreate(p3, parts);
    CGContextSetFillColorWithColor(c, green);
    CGContextFillRect(c, CGRectMake(0, 0, 90, 120));
    NSColor *expected =
        [[NSColor colorWithCGColor:green] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    CGColorRelease(green);
    CGColorSpaceRelease(p3);
    CGImageRef image = CGBitmapContextCreateImage(c);
    CGContextRelease(c);
    BOOL passed = YES;
    NSDictionary *types = @{
        @"Photo.jpg" : @"public.jpeg",
        @"Photo.JPEG" : @"public.jpeg",
        @"Photo.heic" : @"public.heic",
        @"Mislabeled.png" : @"public.jpeg",
        @"Mislabeled.jpg" : @"public.png",
        @"Rotated.png" : @"public.png"
    };
    for (NSString *name in types) {
        NSURL *url = [self.folder URLByAppendingPathComponent:name];
        CGImageDestinationRef d = CGImageDestinationCreateWithURL(
            (__bridge CFURLRef)url, (__bridge CFStringRef)types[name], 1, NULL);
        if (d) {
            CGImageDestinationAddImage(d, image, (__bridge CFDictionaryRef) @{
                (id)kCGImagePropertyOrientation : @6,
                (id)kCGImageDestinationLossyCompressionQuality : @1
            });
            passed &= CGImageDestinationFinalize(d);
            CFRelease(d);
        }
        NSData *before = [NSData dataWithContentsOfURL:url];
        [self openFile:name];
        passed &= [self.current.lastPathComponent isEqual:name];
        url = self.current;
        NSImage *small = thumbnail(url);
        NSData *plain = self.png;
        NSBitmapImageRep *copied = plain ? [NSBitmapImageRep imageRepWithData:plain] : nil;
        NSColor *top = [copied colorAtX:60 y:40], *bottom = [copied colorAtX:60 y:140];
        passed &= before.length && !self.pinButton.enabled &&
                  small.size.width < small.size.height &&
                  NSEqualSizes(self.canvas.image.size, NSMakeSize(120, 180)) &&
                  plain.length > 8 && !memcmp(plain.bytes, "\x89PNG", 4) &&
                  copied.pixelsWide == 120 && copied.pixelsHigh == 180 &&
                  fabs(top.redComponent - expected.redComponent) < .03 &&
                  fabs(top.greenComponent - expected.greenComponent) < .03 &&
                  fabs(top.blueComponent - expected.blueComponent) < .03 &&
                  bottom.redComponent > .97 && bottom.blueComponent > .97;
        Shape box = {1, 20, 100, 100, 160};
        [self.canvas.marks appendBytes:&box length:sizeof box];
        passed &= !self.saveButton.enabled && ![self writeInPlace];
        [self saveCopy:nil];
        NSBitmapImageRep *edited =
            [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfURL:self.current]];
        NSInteger row = [self.files indexOfObject:url];
        passed &= ![self.current isEqual:url] && [self.current.pathExtension isEqual:@"png"] &&
                  edited.pixelsWide == 120 && edited.pixelsHigh == 180 &&
                  [edited colorAtX:60 y:100].blueComponent < .5 &&
                  [edited colorAtX:60 y:130].blueComponent > .97 && row != NSNotFound &&
                  [(NSURL *)[self tableView:self.table pasteboardWriterForRow:row] isEqual:url] &&
                  [before isEqual:[NSData dataWithContentsOfURL:url]];
        if (!passed) {
            printf("Photo check failed: %s\n", name.UTF8String);
            break;
        }
    }
    CGImageRelease(image);
    // A damaged file stays listed but cannot be exported.
    [@"not a photo" writeToURL:[self.folder URLByAppendingPathComponent:@"Broken.jpg"]
                    atomically:YES
                      encoding:NSUTF8StringEncoding
                         error:nil];
    [self openFile:@"Broken.jpg"];
    return passed && !self.canvas.image && !self.png &&
           [self.status.stringValue isEqual:@"Cannot open this image."];
}
// Save in place, closing prompts, Trash and the grid, using disposable files only.
- (BOOL)exerciseLibrary {
    NSFileManager *fm = NSFileManager.defaultManager;
    self.folder = [self.folder URLByAppendingPathComponent:@"Library" isDirectory:YES];
    NSURL *bin = [self.folder URLByAppendingPathComponent:@"Trash" isDirectory:YES];
    if (![fm createDirectoryAtURL:bin withIntermediateDirectories:YES attributes:nil error:nil])
        return NO;
    __block int asked = 0;
    __block NSModalResponse answer = NSAlertSecondButtonReturn;
    self.ask = ^NSModalResponse(NSAlert *alert) {
      asked++;
      return answer;
    };
    self.trash = ^BOOL(NSURL *url, NSError **error) {
      return [fm moveItemAtURL:url
                         toURL:[bin URLByAppendingPathComponent:url.lastPathComponent]
                         error:error];
    };
    // A wide color screenshot, as captured on a Mac display.
    CGColorSpaceRef p3 = CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3);
    CGContextRef c = CGBitmapContextCreate(NULL, 90, 60, 8, 0, p3,
                                           (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGFloat parts[] = {.2, .6, .2, 1};
    CGColorRef green = CGColorCreate(p3, parts);
    CGContextSetFillColorWithColor(c, green);
    CGContextFillRect(c, CGRectMake(0, 0, 90, 60));
    NSColor *expected =
        [[NSColor colorWithCGColor:green] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    NSBitmapImageRep *shot =
        [[NSBitmapImageRep alloc] initWithCGImage:(__bridge CGImageRef)CFBridgingRelease(
                                                      CGBitmapContextCreateImage(c))];
    CGColorRelease(green);
    CGColorSpaceRelease(p3);
    CGContextRelease(c);
    NSData *data = [shot representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    for (int i = 0; i < 6; i++)
        [data writeToURL:[self.folder URLByAppendingPathComponent:[NSString
                                                                      stringWithFormat:@"%d.png", i]]
              atomically:NO];
    self.canvas.marks = [NSMutableData data];
    self.saved = nil;
    [self openFile:@"0.png"];
    NSURL *file = self.current;
    CaptureMarker m;
    Shape box = {1, 20, 20, 60, 45};
    BOOL (^edited)(void) = ^BOOL {
      NSBitmapImageRep *r = [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfURL:file]];
      NSColor *plain = [r colorAtX:5 y:5];
      return r.pixelsWide == 90 && [r colorAtX:40 y:20].redComponent > .8 &&
             fabs(plain.redComponent - expected.redComponent) < .02 &&
             fabs(plain.greenComponent - expected.greenComponent) < .02 &&
             fabs(plain.blueComponent - expected.blueComponent) < .02;
    };
#define CHECK(x)                                                                                   \
    if (!(x)) {                                                                                    \
        printf("Library check failed: %s\n", #x);                                                  \
        return NO;                                                                                 \
    }
    CHECK([file.lastPathComponent isEqual:@"0.png"] && self.saveButton.enabled);
    CHECK([self.png isEqual:data]);
    CHECK(markCapture(file) && pinCapture(file, YES));
    // Save keeps one file, its pin and a working undo.
    [self.canvas.marks appendBytes:&box length:sizeof box];
    CHECK(self.dirty);
    [self save:nil];
    CHECK(!self.dirty && self.files.count == 6 && [self.current isEqual:file] && edited());
    CHECK(readCapture(file, &m) && m.pinned);
    CHECK([self resolveEdits] && !asked);
    [self undo:nil];
    CHECK(self.dirty && [self writeInPlace] && !edited());
    // Cancel stays, Don't Save leaves the file alone, Save writes it.
    [self.canvas.marks appendBytes:&box length:sizeof box];
    CHECK(![self resolveEdits] && asked == 1);
    answer = NSAlertThirdButtonReturn;
    CHECK([self resolveEdits] && !edited());
    answer = NSAlertFirstButtonReturn;
    CHECK([self resolveEdits] && edited());
    // Never overwrite a file that changed underneath, but still allow a copy.
    [self.canvas.marks appendBytes:&box length:sizeof box];
    [fm setAttributes:@{NSFileModificationDate : [NSDate dateWithTimeIntervalSince1970:1000000]}
         ofItemAtPath:file.path
                error:nil];
    NSData *before = [NSData dataWithContentsOfURL:file];
    CHECK(![self writeInPlace] && [before isEqual:[NSData dataWithContentsOfURL:file]]);
    NSURL *first = [self writeCopy], *second = [self writeCopy];
    CHECK(first && second && ![first isEqual:second]);
    // Deleting the open image with unsaved edits asks first.
    answer = NSAlertSecondButtonReturn;
    asked = 0;
    [self removeSelected:nil];
    CHECK(asked == 1 && [fm fileExistsAtPath:file.path]);
    answer = NSAlertFirstButtonReturn;
    [self removeSelected:nil];
    CHECK(asked == 2 && ![fm fileExistsAtPath:file.path] && self.files.count == 7);
    CHECK(self.current && self.canvas.image && !self.held);
    // One clean image goes straight to Trash.
    [self removeSelected:nil];
    CHECK(asked == 2 && self.files.count == 6);
    // Grid: pictures only, several selected, dragged and deleted together.
    [self showGrid:YES];
    [self.window.contentView layoutSubtreeIfNeeded];
    CHECK(self.canvas.hidden && !self.gridScroll.hidden && self.saveButton.hidden);
    CHECK([self.grid numberOfItemsInSection:0] == 6);
    [self removeSelected:nil];
    CHECK(asked == 2 && self.files.count == 6);
    NSSet *pair = [NSSet setWithObjects:[NSIndexPath indexPathForItem:1 inSection:0],
                                        [NSIndexPath indexPathForItem:3 inSection:0], nil];
    self.grid.selectionIndexPaths = pair;
    NSArray *urls = self.gridSelection;
    [self refresh];
    CHECK(urls.count == 2 && [self.gridSelection isEqual:urls]);
    for (NSIndexPath *path in pair)
        CHECK([urls containsObject:(NSURL *)[self collectionView:self.grid
                                       pasteboardWriterForItemAtIndexPath:path]]);
    [self removeSelected:nil];
    CHECK(asked == 3 && self.files.count == 4 && !self.gridSelection.count);
    for (NSURL *url in urls)
        CHECK([fm fileExistsAtPath:[bin URLByAppendingPathComponent:url.lastPathComponent].path]);
    // A failed move keeps the file and says so.
    self.trash = ^BOOL(NSURL *url, NSError **error) {
      return NO;
    };
    [self selectAll:nil];
    CHECK(self.gridSelection.count == 4);
    [self removeSelected:nil];
    CHECK(self.files.count == 4 && [self.status.stringValue containsString:@"could not be moved"]);
    [self openFile:self.files.firstObject.lastPathComponent];
    CHECK(self.gridScroll.hidden && !self.canvas.hidden);
#undef CHECK
    return YES;
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)app {
    return YES;
}
@end
void silicon_studio(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp
            setActivationPolicy:[NSProcessInfo.processInfo.arguments containsObject:@"--self-test"]
                                    ? NSApplicationActivationPolicyProhibited
                                    : NSApplicationActivationPolicyRegular];
        __attribute__((objc_precise_lifetime)) Studio *delegate = [Studio new];
        NSApp.delegate = delegate;
        [NSApp run];
    }
}
