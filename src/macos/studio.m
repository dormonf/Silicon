#import "retention.h"
#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
typedef struct {
    int kind, x, y, u, v;
} Shape;
extern void silicon_render(const char *, const Shape *, size_t,
                           void (*)(const unsigned char *, size_t));
extern void silicon_render_pixels(const unsigned char *, uint32_t, uint32_t, const Shape *, size_t,
                                  void (*)(const unsigned char *, size_t));
// Synchronous callback on the main thread.
static NSData *output;
static void receive(const unsigned char *bytes, size_t count) {
    output = [NSData dataWithBytes:bytes length:count];
}
#import "library.h"

// Decode photos upright at full size. Studio draws and exports these same pixels, so annotations
// stay aligned. Returns NULL for an ordinary PNG, which the Rust renderer reads from disk. It picks
// a decoder by file extension and ignores orientation, so other PNGs are decoded here too.
static CGImageRef copyPhoto(NSURL *url, BOOL *png) CF_RETURNS_RETAINED {
    CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    CGImageRef image = NULL;
    size_t index = src ? CGImageSourceGetPrimaryImageIndex(src) : 0;
    NSDictionary *info =
        src ? CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, index, NULL)) : nil;
    *png = src && CFEqual(CGImageSourceGetType(src) ?: CFSTR(""), CFSTR("public.png")) &&
           [url.pathExtension.lowercaseString isEqual:@"png"] &&
           [info[(id)kCGImagePropertyOrientation] intValue] <= 1;
    if (src && !*png) {
        long long w = [info[(id)kCGImagePropertyPixelWidth] longLongValue],
                  h = [info[(id)kCGImagePropertyPixelHeight] longLongValue];
        // Match the renderer's limits before allocating.
        if (w > 0 && h > 0 && w <= 65535 && h <= 65535 && w * h <= 100000000)
            image = CGImageSourceCreateThumbnailAtIndex(src, index, (__bridge CFDictionaryRef) @{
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
// The exported PNG carries no profile, so convert wide color to sRGB first.
static void renderPhoto(CGImageRef image, NSData *marks) {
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

@interface Studio
    : NSObject <NSApplicationDelegate, NSTableViewDelegate, NSTableViewDataSource, NSWindowDelegate>
@property NSWindow *window;
@property NSTableView *table;
@property Canvas *canvas;
@property NSURL *folder, *current;
@property NSArray<NSURL *> *files;
@property NSTextField *status;
@property NSButton *pinButton;
@property dispatch_source_t watcher;
@property BOOL refreshing;
@property NSDate *loaded;
@property BOOL isPNG;
@end
@implementation Studio
- (void)refresh {
    NSError *error = nil;
    self.files = libraryFiles(self.folder, &error);
    self.refreshing = YES;
    [self.table reloadData];
    NSInteger row = self.current ? [self.files indexOfObject:self.current] : NSNotFound;
    if (row == NSNotFound && !self.canvas.marks.length && self.files.count)
        row = 0;
    if (row != NSNotFound) {
        [self.table selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
        if (!self.canvas.marks.length)
            [self load:self.files[row]];
    } else if (!self.canvas.marks.length) {
        self.current = nil;
        self.pinButton.enabled = NO;
        self.canvas.image = nil;
        self.canvas.needsDisplay = YES;
    }
    self.refreshing = NO;
    self.status.stringValue =
        error.localizedDescription
            ?: [NSString stringWithFormat:@"%lu screenshots   •   Drag a thumbnail to share",
                                          self.files.count];
}
- (void)load:(NSURL *)url {
    BOOL png = NO;
    NSImage *image = nil;
    CGImageRef photo = copyPhoto(url, &png);
    if (photo) {
        image = [[NSImage alloc] initWithCGImage:photo size:NSZeroSize];
        CGImageRelease(photo);
    } else if (png) {
        image = [[NSImage alloc] initWithContentsOfURL:url];
        NSImageRep *rep = image.representations.firstObject;
        image.size = NSMakeSize(rep.pixelsWide, rep.pixelsHigh);
    }
    self.isPNG = png;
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
        self.status.stringValue = @"Cannot open this image.";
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
- (BOOL)discard {
    if (!self.canvas.marks.length)
        return YES;
    NSAlert *a = [NSAlert new];
    a.messageText = @"Discard unsaved annotations?";
    [a addButtonWithTitle:@"Keep Editing"];
    [a addButtonWithTitle:@"Discard"];
    return [a runModal] == NSAlertSecondButtonReturn;
}
- (BOOL)windowShouldClose:(NSWindow *)w {
    return [self discard];
}
- (BOOL)tableView:(NSTableView *)t shouldSelectRow:(NSInteger)row {
    return self.refreshing || [self.current isEqual:self.files[row]] || [self discard];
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
- (NSData *)png {
    if (!self.canvas.image)
        return nil;
    NSDate *date = [NSFileManager.defaultManager attributesOfItemAtPath:self.current.path error:nil]
                       .fileModificationDate;
    if (![date isEqual:self.loaded]) {
        self.status.stringValue = @"Source changed. Reopen it before exporting.";
        return nil;
    }
    if (!self.isPNG)
        renderPhoto([self.canvas.image CGImageForProposedRect:NULL context:nil hints:nil],
                    self.canvas.marks);
    else if (!self.canvas.marks.length)
        return [NSData dataWithContentsOfURL:self.current];
    else
        silicon_render(self.current.fileSystemRepresentation, self.canvas.marks.bytes,
                       self.canvas.marks.length / sizeof(Shape), receive);
    NSData *result = output;
    output = nil;
    if (!result)
        self.status.stringValue = @"Could not render this image.";
    return result;
}
- (void)copyImage:(id)sender {
    NSData *data = self.png;
    if (!data)
        return;
    NSPasteboard *p = NSPasteboard.generalPasteboard;
    [p clearContents];
    self.status.stringValue =
        [p setData:data forType:NSPasteboardTypePNG] ? @"Copied PNG" : @"Copy failed";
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
        self.status.stringValue = @"Could not update the pin.";
    else
        self.status.stringValue = m.pinned
                                      ? @"Unpinned. Your cleanup setting applies."
                                      : @"Pinned. Automatic cleanup will keep this screenshot.";
    [self updatePin];
}
- (void)save:(id)sender {
    NSData *data = self.png;
    if (!data)
        return;
    NSURL *url = [self.folder
        URLByAppendingPathComponent:[NSString
                                        stringWithFormat:@"Edit %@.png", NSUUID.UUID.UUIDString]];
    NSError *error = nil;
    if (![data writeToURL:url options:NSDataWritingWithoutOverwriting error:&error]) {
        self.status.stringValue = error.localizedDescription;
        return;
    }
    [self load:url];
    [self refresh];
    [self.table scrollRowToVisible:self.table.selectedRow];
}
- (void)openFile:(NSString *)name {
    if (NSApp.activationPolicy != NSApplicationActivationPolicyProhibited) {
        [self.window makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
    }
    [self refresh];
    NSInteger row =
        [self.files indexOfObjectPassingTest:^BOOL(NSURL *url, NSUInteger index, BOOL *stop) {
          return [url.lastPathComponent isEqual:name];
        }];
    if (row == NSNotFound) {
        self.status.stringValue = @"That screenshot is no longer available.";
        return;
    }
    if (![self.current isEqual:self.files[row]]) {
        if (![self discard])
            return;
        [self load:self.files[row]];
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
    self.window.minSize = NSMakeSize(790, 420);
    NSView *root = self.window.contentView;
    self.table = [NSTableView new];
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
    NSStackView *bar = [NSStackView stackViewWithViews:@[
        tools, self.pinButton,
        [NSButton buttonWithTitle:@"Undo" target:self action:@selector(undo:)],
        [NSButton buttonWithTitle:@"Copy" target:self action:@selector(copyImage:)],
        [NSButton buttonWithTitle:@"Save Copy" target:self action:@selector(save:)]
    ]];
    bar.frame = NSMakeRect(210, 573, 555, 34);
    bar.autoresizingMask = NSViewMinYMargin;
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
    [self refresh];
    if (testing) {
        BOOL passed = [self exerciseStudio] && [self exercisePhotos];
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
    [self save:nil];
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
        [self save:nil];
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
