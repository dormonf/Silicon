#import "retention.h"
#import <Cocoa/Cocoa.h>
#import <Accelerate/Accelerate.h>
#import <ImageIO/ImageIO.h>
enum { ArrowTool, BoxTool, CircleTool, BlurTool, RedactTool, TextTool, StepTool };
typedef struct {
    int kind, x, y, u, v;
    uint32_t color; // 0xRRGGBB. Blur and Redact ignore it.
    int size;       // Height of text and steps, in image pixels.
    int text;       // A step's number, or where the canvas keeps the words.
} Shape;
// A drawn label for the renderer.
typedef struct {
    const unsigned char *pixels;
    int x, y;
    uint32_t width, height;
} Label;
static BOOL isLabel(int kind) {
    return kind == TextTool || kind == StepTool;
}
static BOOL isEffect(int kind) {
    return kind == BlurTool || kind == RedactTool;
}
// The same palette as Silicon on Windows, after the Mac app's own orange.
static const struct {
    __unsafe_unretained NSString *name;
    uint32_t color;
} palette[] = {{@"Orange", 0xff5018}, {@"Red", 0xe1303a},    {@"Yellow", 0xffd82d},
               {@"Green", 0x1b9d63},  {@"Blue", 0x2068de},   {@"Purple", 0x854bd2},
               {@"Charcoal", 0x181b20}, {@"White", 0xffffff}};
enum { paletteCount = sizeof palette / sizeof *palette };
static NSColor *shapeColor(uint32_t c) {
    return [NSColor colorWithSRGBRed:(c >> 16 & 255) / 255.
                               green:(c >> 8 & 255) / 255.
                                blue:(c & 255) / 255.
                               alpha:1];
}
static uint32_t shapeValue(NSColor *color) {
    NSColor *c = [color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    uint32_t (^part)(CGFloat) = ^uint32_t(CGFloat v) {
      return (uint32_t)lround(MAX(0, MIN(1, v)) * 255);
    };
    return c ? part(c.redComponent) << 16 | part(c.greenComponent) << 8 | part(c.blueComponent)
             : palette[0].color;
}
// Blur one area like the renderer does: three box passes, reading only pixels inside it.
static void blurArea(CGContextRef c, CGRect area, double sigma) {
    size_t width = CGBitmapContextGetWidth(c), height = CGBitmapContextGetHeight(c),
           stride = CGBitmapContextGetBytesPerRow(c);
    area = CGRectIntersection(CGRectIntegral(area), CGRectMake(0, 0, width, height));
    if (CGRectIsEmpty(area))
        return;
    size_t w = area.size.width, h = area.size.height;
    unsigned char *pixels = CGBitmapContextGetData(c);
    // Bitmap rows run from the top. The context's origin is at the bottom.
    pixels += (height - (size_t)CGRectGetMaxY(area)) * stride + (size_t)area.origin.x * 4;
    vImage_Buffer view = {pixels, h, w, stride};
    NSMutableData *copy = [NSMutableData dataWithLength:w * h * 4];
    if (!copy)
        return;
    vImage_Buffer other = {copy.mutableBytes, h, w, w * 4};
    uint32_t box = (uint32_t)lround(sqrt(4 * sigma * sigma + 1)) | 1;
    for (int pass = 0; pass < 3; pass++) {
        vImageBoxConvolve_ARGB8888(&view, &other, NULL, 0, 0, box, box, NULL, kvImageEdgeExtend);
        vImageCopyBuffer(&other, &view, 4, kvImageNoFlags);
    }
}
extern void silicon_render_pixels(const unsigned char *, uint32_t, uint32_t, const Shape *,
                                  const Label *, size_t, void (*)(const unsigned char *, size_t));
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
static const int textSizes[] = {24, 36, 56, 88};
static NSDictionary *textStyle(uint32_t color, CGFloat size) {
    return @{
        NSFontAttributeName : [NSFont systemFontOfSize:size weight:NSFontWeightSemibold],
        NSForegroundColorAttributeName : shapeColor(color)
    };
}
static NSSize textSize(NSString *text, CGFloat size) {
    NSRect r = [text boundingRectWithSize:NSMakeSize(CGFLOAT_MAX, CGFLOAT_MAX)
                                  options:NSStringDrawingUsesLineFragmentOrigin
                               attributes:textStyle(0, size)];
    return NSMakeSize(ceil(NSMaxX(r)), ceil(NSMaxY(r)));
}
static CGFloat stepRadius(Shape s) {
    NSSize t = textSize(@(s.text).stringValue, s.size);
    return ceil(MAX(t.width, t.height) / 2 + s.size * .15);
}
static CGFloat stepRing(Shape s) {
    return MAX(2, s.size * .08);
}
// Everything a label covers, in image pixels. Glyphs such as an italic f can lean past their box.
static NSRect labelBounds(Shape s, NSString *text) {
    if (s.kind == StepTool) {
        CGFloat r = stepRadius(s) + stepRing(s) + 1;
        return NSMakeRect(s.x - r, s.y - r, r * 2, r * 2);
    }
    NSSize size = textSize(text, s.size);
    return NSInsetRect(NSMakeRect(s.x, s.y, size.width, size.height), -s.size / 4, -s.size / 4);
}
// The canvas and the exported file both use this, in a flipped context measured in image pixels.
static void drawLabel(Shape s, NSString *text) {
    if (s.kind == TextTool) {
        NSSize size = textSize(text, s.size);
        [text drawWithRect:NSMakeRect(s.x, s.y, size.width + 1, size.height + 1)
                   options:NSStringDrawingUsesLineFragmentOrigin
                attributes:textStyle(s.color, s.size)];
        return;
    }
    CGFloat r = stepRadius(s), ring = r + stepRing(s);
    [NSColor.whiteColor setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(s.x - ring, s.y - ring, ring * 2, ring * 2)]
        fill];
    [shapeColor(s.color) setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(s.x - r, s.y - r, r * 2, r * 2)] fill];
    // The same contrast rule as Windows.
    uint32_t c = s.color;
    BOOL light = 299 * (c >> 16 & 255) + 587 * (c >> 8 & 255) + 114 * (c & 255) > 155000;
    NSString *number = @(s.text).stringValue;
    NSSize size = textSize(number, s.size);
    [number drawAtPoint:NSMakePoint(s.x - size.width / 2, s.y - size.height / 2)
         withAttributes:textStyle(light ? 0x0f1216 : 0xffffff, s.size)];
}
static NSString *labelText(Shape s, NSArray<NSString *> *texts) {
    return s.kind == TextTool && s.text >= 0 && s.text < (int)texts.count ? texts[s.text] : @"";
}
static NSData *labelPixels(Shape s, NSString *text, NSRect box) {
    size_t w = box.size.width, h = box.size.height;
    NSMutableData *data = [NSMutableData dataWithLength:w * h * 4];
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(
        data.mutableBytes, w, h, 8, w * 4, space,
        (CGBitmapInfo)kCGImageAlphaPremultipliedLast | (CGBitmapInfo)kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!c)
        return nil;
    CGContextTranslateCTM(c, 0, h);
    CGContextScaleCTM(c, 1, -1);
    CGContextTranslateCTM(c, -box.origin.x, -box.origin.y);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:c
                                                                               flipped:YES];
    drawLabel(s, text);
    [NSGraphicsContext restoreGraphicsState];
    CGContextRelease(c);
    return data;
}
// The exported PNG carries no profile, so convert display and wide color to sRGB first.
static void render(CGImageRef image, NSData *marks, NSArray<NSString *> *texts) {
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
    size_t count = marks.length / sizeof(Shape);
    NSMutableData *labels = [NSMutableData dataWithLength:count * sizeof(Label)];
    NSMutableArray *drawn = [NSMutableArray array]; // Owns the pixels during the call.
    for (size_t i = 0; i < count; i++) {
        Shape s = ((const Shape *)marks.bytes)[i];
        if (!isLabel(s.kind))
            continue;
        NSString *text = labelText(s, texts);
        NSRect box = NSIntersectionRect(NSIntegralRect(labelBounds(s, text)),
                                        NSMakeRect(0, 0, w, h));
        NSData *data = labelPixels(s, text, box);
        if (!data)
            return;
        [drawn addObject:data];
        ((Label *)labels.mutableBytes)[i] =
            (Label){data.bytes, box.origin.x, box.origin.y, box.size.width, box.size.height};
    }
    silicon_render_pixels(pixels.bytes, (uint32_t)w, (uint32_t)h, marks.bytes, labels.bytes, count,
                          receive);
}
// Studio has no menu bar, so the usual editing keys are handled here. Without this, Command-C
// would reach the Copy button and Command-Delete the Trash.
@interface TextEditor : NSTextView
@property(copy) void (^finish)(BOOL keep);
@end
@implementation TextEditor
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask &
                                 ~NSEventModifierFlagCapsLock;
    BOOL shift = flags & NSEventModifierFlagShift;
    if (self.window.firstResponder != self ||
        (flags & ~NSEventModifierFlagShift) != NSEventModifierFlagCommand)
        return [super performKeyEquivalent:event];
    NSString *key = event.charactersIgnoringModifiers.lowercaseString;
    if ([key isEqual:@"z"])
        shift ? [self.undoManager redo] : [self.undoManager undo];
    else if (shift)
        return [super performKeyEquivalent:event];
    else if ([key isEqual:@"c"])
        [self copy:nil];
    else if ([key isEqual:@"x"])
        [self cut:nil];
    else if ([key isEqual:@"v"])
        [self pasteAsPlainText:nil];
    else if ([key isEqual:@"a"])
        [self selectAll:nil];
    else if ([key isEqual:@"\x7f"] || [key isEqual:@"\b"])
        [self deleteToBeginningOfLine:nil];
    else if ([key isEqual:@"\r"])
        self.finish(YES);
    else
        return [super performKeyEquivalent:event];
    return YES;
}
- (void)cancelOperation:(id)sender {
    self.finish(NO);
}
@end

@interface Canvas : NSView <NSTextViewDelegate>
@property NSImage *image;
@property NSMutableData *marks;
// Words used by text shapes. Undo can leave unused ones until the next image opens.
@property NSMutableArray<NSString *> *texts;
@property TextEditor *editor;
@property int size;
@property int tool;
@property uint32_t color;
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
- (int)nextStep {
    int last = 0;
    for (NSUInteger i = 0; i < self.marks.length / sizeof(Shape); i++) {
        Shape s = ((const Shape *)self.marks.bytes)[i];
        if (s.kind == StepTool)
            last = MAX(last, s.text);
    }
    return last + 1;
}
// Type directly on the image. The text lands exactly where it was typed.
- (void)startText:(NSPoint)p {
    self.pending = (Shape){TextTool, p.x, MAX(0, p.y - self.size * .6), p.x, 0, self.color, self.size};
    TextEditor *editor = [[TextEditor alloc] initWithFrame:NSMakeRect(0, 0, 10, 10)];
    editor.delegate = self;
    editor.richText = NO;
    editor.importsGraphics = NO;
    editor.allowsUndo = YES;
    editor.drawsBackground = NO;
    editor.automaticQuoteSubstitutionEnabled = NO;
    editor.automaticDashSubstitutionEnabled = NO;
    editor.textContainerInset = NSZeroSize;
    editor.textContainer.lineFragmentPadding = 0;
    editor.textContainer.widthTracksTextView = NO;
    editor.textContainer.containerSize = NSMakeSize(1e6, 1e6);
    editor.accessibilityLabel = @"Text on the image";
    __weak Canvas *weak = self;
    editor.finish = ^(BOOL keep) {
      keep ? [weak finishText] : [weak cancelText];
    };
    self.editor = editor;
    [self addSubview:editor];
    [self styleText];
    [self.window makeFirstResponder:editor];
}
// Follow the chosen color and size, the words so far and the window.
- (void)styleText {
    if (!self.editor)
        return;
    Shape s = self.pending;
    s.color = self.color;
    s.size = self.size;
    self.pending = s;
    NSRect r = self.area;
    CGFloat scale = r.size.width / self.image.size.width;
    NSDictionary *style = textStyle(s.color, s.size * scale);
    self.editor.font = style[NSFontAttributeName];
    self.editor.textColor = self.editor.insertionPointColor = style[NSForegroundColorAttributeName];
    self.editor.typingAttributes = style;
    NSSize size = textSize(self.editor.string.length ? self.editor.string : @" ", s.size * scale);
    // Leave room for the caret and for a new, still empty line.
    self.editor.frame = NSMakeRect(r.origin.x + s.x * scale, r.origin.y + s.y * scale,
                                   size.width + s.size * scale, size.height + s.size * scale * 1.3);
    self.needsDisplay = YES;
}
- (void)textDidChange:(NSNotification *)note {
    [self styleText];
}
- (void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];
    [self styleText];
}
- (void)cancelText {
    TextEditor *editor = self.editor;
    self.editor = nil;
    if (!editor)
        return;
    editor.delegate = nil;
    if (self.window.firstResponder == editor)
        [self.window makeFirstResponder:nil];
    [editor removeFromSuperview];
    self.needsDisplay = YES;
}
- (void)finishText {
    if (!self.editor)
        return;
    if (self.editor.hasMarkedText)
        [self.editor unmarkText];
    NSString *text = [self.editor.string copy];
    Shape s = self.pending;
    [self cancelText];
    if (![text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet]
             .length)
        return;
    NSUInteger index = [self.texts indexOfObject:text];
    if (index == NSNotFound) {
        index = self.texts.count;
        [self.texts addObject:text];
    }
    s.u = s.x;
    s.v = s.y;
    s.text = (int)index;
    [self.marks appendBytes:&s length:sizeof s];
}
- (void)mouseDown:(NSEvent *)e {
    if (self.editor) {
        // The first click away only finishes the text.
        BOOL typed = self.editor.string.length;
        [self finishText];
        if (typed)
            return;
    }
    if (!NSPointInRect([self convertPoint:e.locationInWindow fromView:nil], self.area))
        return;
    NSPoint p = [self pixel:e];
    if (self.tool == TextTool) {
        [self startText:p];
        return;
    }
    self.pending = (Shape){self.tool, p.x, p.y, p.x, p.y, self.color};
    if (self.tool == StepTool) {
        Shape s = self.pending;
        s.size = self.size;
        s.text = self.nextStep;
        self.pending = s;
        self.needsDisplay = YES;
    }
    self.drawing = YES;
}
- (void)mouseDragged:(NSEvent *)e {
    if (!self.drawing)
        return;
    NSPoint p = [self pixel:e];
    Shape s = self.pending;
    s.u = p.x;
    s.v = p.y;
    if (s.kind == StepTool) {
        s.x = s.u;
        s.y = s.v;
    }
    self.pending = s;
    self.needsDisplay = YES;
}
- (void)mouseUp:(NSEvent *)e {
    if (!self.drawing)
        return;
    [self mouseDragged:e];
    self.drawing = NO;
    Shape s = self.pending;
    if (s.kind == StepTool || s.x != s.u || s.y != s.v)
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
    CGImageRef preview = self.hasBlur ? [self copyPreview] : NULL;
    if (preview) {
        NSImage *image = [[NSImage alloc] initWithCGImage:preview size:r.size];
        CGImageRelease(preview);
        [image drawInRect:r
                 fromRect:NSZeroRect
                operation:NSCompositingOperationSourceOver
                 fraction:1
           respectFlipped:YES
                    hints:nil];
    } else {
        [self drawImage:r];
        [NSGraphicsContext saveGraphicsState];
        NSRectClip(r);
        [self scaleTo:r];
        [self drawMarks];
        [NSGraphicsContext restoreGraphicsState];
    }
    if (self.editor) {
        [NSColor.controlAccentColor setStroke];
        NSBezierPath *edge =
            [NSBezierPath bezierPathWithRect:NSInsetRect(self.editor.frame, -3.5, -3.5)];
        CGFloat dashes[] = {4, 3};
        [edge setLineDash:dashes count:2 phase:0];
        [edge stroke];
    }
    if (self.drawing && isEffect(self.pending.kind)) {
        // Show the selection, since a blur can be hard to see over a plain background.
        NSRect edge = [self covered:self.pending];
        CGFloat scale = r.size.width / self.image.size.width;
        edge = NSMakeRect(r.origin.x + edge.origin.x * scale, r.origin.y + edge.origin.y * scale,
                          edge.size.width * scale, edge.size.height * scale);
        [NSColor.controlAccentColor setStroke];
        [NSBezierPath strokeRect:NSInsetRect(edge, .5, .5)];
    }
}
- (void)drawImage:(NSRect)r {
    [self.image drawInRect:r
                  fromRect:NSZeroRect
                 operation:NSCompositingOperationSourceOver
                  fraction:1
            respectFlipped:YES
                     hints:nil];
}
- (void)scaleTo:(NSRect)r {
    NSAffineTransform *t = [NSAffineTransform transform];
    [t translateXBy:r.origin.x yBy:r.origin.y];
    [t scaleBy:r.size.width / self.image.size.width];
    [t concat];
}
// Saved shapes, then the one being drawn.
- (NSUInteger)shapeCount {
    return self.marks.length / sizeof(Shape) + self.drawing;
}
- (Shape)shapeAt:(NSUInteger)i {
    return i == self.marks.length / sizeof(Shape) ? self.pending
                                                  : ((const Shape *)self.marks.bytes)[i];
}
- (BOOL)hasBlur {
    for (NSUInteger i = 0; i < self.shapeCount; i++)
        if ([self shapeAt:i].kind == BlurTool)
            return YES;
    return NO;
}
// Effects include the pixels under both ends of the drag.
- (NSRect)covered:(Shape)s {
    return NSMakeRect(MIN(s.x, s.u), MIN(s.y, s.v), abs(s.x - s.u) + 1, abs(s.y - s.v) + 1);
}
- (void)drawRedactions {
    [NSColor.blackColor setFill];
    for (NSUInteger i = 0; i < self.shapeCount; i++)
        if ([self shapeAt:i].kind == RedactTool)
            NSRectFill([self covered:[self shapeAt:i]]);
}
// The renderer puts redactions under blurs and over everything, whatever the drawing order.
- (CGImageRef)copyPreview CF_RETURNS_RETAINED {
    NSRect r = self.area;
    CGFloat backing = self.window.backingScaleFactor ?: 1;
    size_t w = ceil(r.size.width * backing), h = ceil(r.size.height * backing);
    CGColorSpaceRef space =
        self.window.colorSpace.CGColorSpace ?: NSColorSpace.sRGBColorSpace.CGColorSpace;
    CGContextRef c = w && h ? CGBitmapContextCreate(NULL, w, h, 8, 0, space,
                                                    (CGBitmapInfo)kCGImageAlphaPremultipliedFirst |
                                                        kCGBitmapByteOrder32Host)
                            : NULL;
    if (!c)
        return NULL;
    CGContextTranslateCTM(c, 0, h);
    CGContextScaleCTM(c, 1, -1);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:c
                                                                               flipped:YES];
    NSRect all = NSMakeRect(0, 0, w, h);
    [self drawImage:all];
    [self scaleTo:all];
    [self drawRedactions];
    [self drawMarks];
    CGFloat scale = w / self.image.size.width;
    for (NSUInteger i = 0; i < self.shapeCount; i++) {
        if ([self shapeAt:i].kind != BlurTool)
            continue;
        NSRect b = [self covered:[self shapeAt:i]];
        // 16 image pixels, the strength studio.rs exports.
        blurArea(c,
                 CGRectMake(b.origin.x * scale, h - NSMaxY(b) * scale, b.size.width * scale,
                            b.size.height * scale),
                 16 * scale);
    }
    [self drawRedactions];
    [NSGraphicsContext restoreGraphicsState];
    CGImageRef image = CGBitmapContextCreateImage(c);
    CGContextRelease(c);
    return image;
}
- (void)drawMarks {
    for (NSUInteger i = 0; i < self.shapeCount; i++) {
        Shape s = [self shapeAt:i];
        if (isEffect(s.kind))
            continue;
        if (isLabel(s.kind)) {
            drawLabel(s, labelText(s, self.texts));
            continue;
        }
        NSRect rect = NSMakeRect(MIN(s.x, s.u), MIN(s.y, s.v), abs(s.x - s.u), abs(s.y - s.v));
        NSBezierPath *p = [NSBezierPath bezierPath];
        if (s.kind == ArrowTool) {
            [p moveToPoint:NSMakePoint(s.x, s.y)];
            [p lineToPoint:NSMakePoint(s.u, s.v)];
            double angle = atan2(s.v - s.y, s.u - s.x);
            for (int side = -1; side <= 1; side += 2) {
                [p moveToPoint:NSMakePoint(s.u, s.v)];
                [p lineToPoint:NSMakePoint(s.u - 20 * cos(angle + side * .5),
                                           s.v - 20 * sin(angle + side * .5))];
            }
        } else if (s.kind == BoxTool)
            [p appendBezierPathWithRect:rect];
        else
            [p appendBezierPathWithOvalInRect:rect];
        p.lineWidth = 4;
        [shapeColor(s.color) setStroke];
        [p stroke];
    }
    [self drawRedactions];
}
@end

// A round swatch. The ring marks the color in use.
@interface Swatch : NSButton
@property uint32_t color;
@property BOOL chosen;
@end
@implementation Swatch
- (NSSize)intrinsicContentSize {
    return NSMakeSize(24, 24);
}
- (void)drawRect:(NSRect)dirty {
    NSRect r = NSMakeRect(NSMidX(self.bounds) - 8, NSMidY(self.bounds) - 8, 16, 16);
    CGFloat strength = self.enabled ? 1 : .3;
    [[shapeColor(self.color) colorWithAlphaComponent:strength] setFill];
    NSBezierPath *dot = [NSBezierPath bezierPathWithOvalInRect:r];
    [dot fill];
    [[NSColor.labelColor colorWithAlphaComponent:.3 * strength] setStroke];
    [dot stroke];
    if (self.chosen && self.enabled) {
        NSBezierPath *ring = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(r, -3, -3)];
        ring.lineWidth = 2;
        [NSColor.labelColor setStroke];
        [ring stroke];
    }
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
@property NSArray<Swatch *> *swatches;
@property NSColorWell *well;
@property NSPopUpButton *sizes;
@property BOOL testing;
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
    return self.canvas.marks.length || self.saved.length || self.canvas.editor;
}
- (BOOL)dirty {
    return self.held && ![self.canvas.marks isEqual:self.saved ?: NSData.data];
}
- (void)refresh {
    NSError *error = nil;
    NSArray *chosen = self.gridSelection;
    self.files = libraryFiles(self.folder, &error);
    self.refreshing = YES;
    [self.table reloadData];
    reloadGrid(self.grid, self.files, chosen);
    [self.grid updateSelectionButton:self.selectAll];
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
    [self.grid updateSelectionButton:self.selectAll];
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
    [self.canvas cancelText];
    self.canvas.image = image;
    self.canvas.marks = [NSMutableData data];
    self.canvas.texts = [NSMutableArray array];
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
    [self.canvas finishText];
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
    [self.canvas finishText];
    self.canvas.tool = (int)s.selectedSegment;
    self.sizes.enabled = isLabel(self.canvas.tool);
    if (self.canvas.tool == TextTool)
        [self note:@"Click the image and type. Click away when you’re done."];
    else if (self.canvas.tool == StepTool)
        [self note:@"Click to place the next number."];
    for (Swatch *swatch in self.swatches) {
        swatch.enabled = !isEffect(self.canvas.tool);
        swatch.needsDisplay = YES;
    }
    self.well.enabled = !isEffect(self.canvas.tool);
}
// Applies to the next shape. Shapes already drawn keep theirs.
- (void)useColor:(uint32_t)color {
    self.canvas.color = color;
    [self.canvas styleText];
    for (Swatch *swatch in self.swatches) {
        swatch.chosen = swatch.color == color;
        swatch.accessibilityValue = @(swatch.chosen);
        swatch.needsDisplay = YES;
    }
    self.well.color = shapeColor(color);
    if (!self.testing)
        [NSUserDefaults.standardUserDefaults setInteger:color forKey:@"ShapeColor"];
}
- (void)useSize:(NSInteger)index {
    [self.sizes selectItemAtIndex:index];
    self.canvas.size = textSizes[index];
    [self.canvas styleText];
    if (!self.testing)
        [NSUserDefaults.standardUserDefaults setInteger:index forKey:@"TextSize"];
}
- (void)pickSize:(NSPopUpButton *)sizes {
    [self useSize:sizes.indexOfSelectedItem];
}
- (void)pickSwatch:(Swatch *)swatch {
    [self useColor:swatch.color];
}
- (void)pickColor:(NSColorWell *)well {
    [self useColor:shapeValue(well.color)];
}
- (void)undo:(id)sender {
    if (self.canvas.editor) {
        [self.canvas cancelText];
        return;
    }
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
    [self.canvas finishText];
    if (!self.canvas.image)
        return nil;
    // An untouched screenshot keeps its exact file contents.
    if (self.isPNG && !self.held && self.unchangedOnDisk)
        return [NSData dataWithContentsOfURL:self.current];
    render([self.canvas.image CGImageForProposedRect:NULL context:nil hints:nil],
           self.canvas.marks, self.canvas.texts);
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
    [self.canvas finishText];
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
    [self.canvas finishText];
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
    return chosenFiles(self.grid, self.files);
}
- (void)removeSelected:(id)sender {
    [self remove:!self.gridScroll.hidden ? self.gridSelection
                 : self.current          ? @[ self.current ]
                                         : @[]];
}
- (void)showGrid:(BOOL)grid {
    [self.canvas finishText];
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
    return gridItem(view, path, self.files[path.item]);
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
    self.testing = testing;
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
    self.grid = libraryGrid(self, @selector(openPicture:), 160, 24);
    self.grid.onSelect = ^{
      [owner summarize];
    };
    self.grid.onDelete = ^{
      [owner removeSelected:nil];
    };
    self.gridScroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 34, 960, 539)];
    self.gridScroll.hasVerticalScroller = YES;
    self.gridScroll.documentView = self.grid;
    self.gridScroll.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    self.gridScroll.hidden = YES;
    [root addSubview:self.gridScroll];
    self.canvas = [[Canvas alloc] initWithFrame:NSMakeRect(190, 34, 770, 500)];
    self.canvas.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [root addSubview:self.canvas];
    NSSegmentedControl *tools =
        [NSSegmentedControl segmentedControlWithLabels:@[ @"Arrow", @"Box", @"Circle", @"Blur", @"Redact", @"Text", @"Step" ]
                                          trackingMode:NSSegmentSwitchTrackingSelectOne
                                                target:self
                                                action:@selector(tool:)];
    tools.selectedSegment = 0;
    [tools setToolTip:@"Soften part of the image. Use Redact for private details." forSegment:BlurTool];
    [tools setToolTip:@"Cover private details with a solid black block" forSegment:RedactTool];
    [tools setToolTip:@"Click the image and type" forSegment:TextTool];
    [tools setToolTip:@"Number the steps of a guide, one click each" forSegment:StepTool];
    self.sizes = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [self.sizes addItemsWithTitles:@[ @"S", @"M", @"L", @"XL" ]];
    self.sizes.target = self;
    self.sizes.action = @selector(pickSize:);
    self.sizes.toolTip = self.sizes.accessibilityLabel = @"Text size";
    self.sizes.enabled = NO;
    NSMutableArray *swatches = [NSMutableArray array];
    for (int i = 0; i < paletteCount; i++) {
        Swatch *swatch = [Swatch buttonWithTitle:@"" target:self action:@selector(pickSwatch:)];
        swatch.color = palette[i].color;
        swatch.toolTip = swatch.accessibilityLabel = palette[i].name;
        [swatches addObject:swatch];
    }
    self.swatches = swatches;
    self.well = [NSColorWell new];
    self.well.target = self;
    self.well.action = @selector(pickColor:);
    self.well.toolTip = self.well.accessibilityLabel = @"Custom color";
    if (@available(macOS 13, *))
        self.well.colorWellStyle = NSColorWellStyleMinimal;
    [self.well.widthAnchor constraintEqualToConstant:38].active = YES;
    [self.well.heightAnchor constraintEqualToConstant:24].active = YES;
    NSStackView *colors = [NSStackView stackViewWithViews:swatches];
    colors.spacing = 2;
    [colors addArrangedSubview:self.well];
    [colors setCustomSpacing:8 afterView:swatches.lastObject];
    NSStackView *drawing = [NSStackView stackViewWithViews:@[ tools, colors, self.sizes ]];
    drawing.spacing = 12;
    drawing.frame = NSMakeRect(210, 537, drawing.fittingSize.width, 34);
    drawing.autoresizingMask = NSViewMinYMargin;
    [root addSubview:drawing];
    NSNumber *color = testing ? nil : [NSUserDefaults.standardUserDefaults objectForKey:@"ShapeColor"];
    BOOL known = [color isKindOfClass:NSNumber.class] && color.integerValue >= 0 &&
                 color.integerValue <= 0xffffff;
    [self useColor:known ? color.unsignedIntValue : palette[0].color];
    NSNumber *size = testing ? nil : [NSUserDefaults.standardUserDefaults objectForKey:@"TextSize"];
    known = [size isKindOfClass:NSNumber.class] && size.integerValue >= 0 && size.integerValue < 4;
    [self useSize:known ? size.integerValue : 1];
    self.pinButton = [NSButton buttonWithTitle:@"Pin" target:self action:@selector(pin:)];
    self.pinButton.enabled = NO;
    self.layout = layoutSwitch(self, @selector(switchLayout:), @"Editor", @"sidebar.left");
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
    self.selectAll = button(@"Select All", @selector(toggleSelection:), @"", nil);
    self.selectAll.target = self.grid;
    NSButton *undo = button(@"Undo", @selector(undo:), @"z", @"Undo the last shape (⌘Z)");
    NSButton *copy = button(@"Copy", @selector(copyImage:), @"c", @"Copy the image (⌘C)");
    NSButton *saveCopy = button(@"Save Copy", @selector(saveCopy:), @"", @"Keep the original");
    NSButton *delete = button(@"Delete", @selector(removeSelected:), @"\b", @"Move to Trash (⌘⌫)");
    self.editorViews = @[ drawing, self.pinButton, undo, copy, self.saveButton, saveCopy ];
    NSStackView *bar = [NSStackView stackViewWithViews:@[
        self.layout, self.pinButton, undo, copy, self.saveButton, saveCopy, self.selectAll,
        delete
    ]];
    bar.frame = NSMakeRect(210, 575, 740, 34);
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
        BOOL passed = [self exerciseStudio] && [self exercisePhotos] && [self exerciseEffects] &&
                      [self exerciseText] &&
                      [self exerciseLibrary];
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
        Shape box = {BoxTool, 20, 100, 100, 160, palette[0].color};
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
// Colors, Blur and Redact. What the canvas shows has to match the exported file.
- (BOOL)exerciseEffects {
    // Stripes stand in for text.
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(NULL, 400, 240, 8, 0, space,
                                           (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(space);
    CGContextSetRGBFillColor(c, 1, 1, 1, 1);
    CGContextFillRect(c, CGRectMake(0, 0, 400, 240));
    CGContextSetRGBFillColor(c, 0, 0, 0, 1);
    for (int x = 0; x < 400; x += 8)
        CGContextFillRect(c, CGRectMake(x, 0, 4, 240));
    NSBitmapImageRep *shot =
        [[NSBitmapImageRep alloc] initWithCGImage:(__bridge CGImageRef)CFBridgingRelease(
                                                      CGBitmapContextCreateImage(c))];
    CGContextRelease(c);
    [[shot representationUsingType:NSBitmapImageFileTypePNG properties:@{}]
        writeToURL:[self.folder URLByAppendingPathComponent:@"Stripes.png"]
        atomically:NO];
    self.canvas.marks = [NSMutableData data];
    [self openFile:@"Stripes.png"];
    NSSegmentedControl *tools = [NSSegmentedControl new];
    tools.segmentCount = 7;
    tools.selectedSegment = BoxTool;
    [self tool:tools];
    [self.swatches[4] performClick:nil];
    BOOL passed = self.canvas.color == 0x2068de && self.swatches[4].chosen &&
                  !self.swatches[0].chosen && shapeValue(self.well.color) == 0x2068de;
    self.well.color = shapeColor(0x12ab34);
    [self pickColor:self.well];
    passed &= self.canvas.color == 0x12ab34 && !self.swatches[4].chosen;
    tools.selectedSegment = BlurTool;
    [self tool:tools];
    passed &= !self.swatches[0].enabled && !self.well.enabled;
    Shape shapes[] = {{BoxTool, 20, 20, 120, 100, 0x2068de},
                      {BoxTool, 20, 130, 120, 220, 0x1b9d63},
                      {BlurTool, 160, 20, 270, 220, 0},
                      {RedactTool, 399, 239, 300, 120, 0}};
    [self.canvas.marks appendBytes:shapes length:sizeof shapes];
    // Read both as sRGB, whatever the display uses.
    NSData * (^pixels)(CGImageRef) = ^NSData *(CGImageRef image) {
      size_t w = CGImageGetWidth(image), h = CGImageGetHeight(image);
      NSMutableData *data = [NSMutableData dataWithLength:w * h * 4];
      CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
      CGContextRef context =
          CGBitmapContextCreate(data.mutableBytes, w, h, 8, w * 4, srgb,
                                (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
      CGColorSpaceRelease(srgb);
      CGContextDrawImage(context, CGRectMake(0, 0, w, h), image);
      CGContextRelease(context);
      return data;
    };
    NSData *file = pixels([NSBitmapImageRep imageRepWithData:self.png].CGImage);
    CGImageRef preview = [self.canvas copyPreview];
    size_t wide = CGImageGetWidth(preview);
    NSData *seen = pixels(preview);
    CGImageRelease(preview);
    double scale = wide / 400.;
    uint32_t (^at)(NSData *, double, double, double) =
        ^uint32_t(NSData *data, double x, double y, double s) {
          const unsigned char *b = data.bytes;
          b += ((size_t)((y + .5) * s) * (size_t)lround(400 * s) + (size_t)((x + .5) * s)) * 4;
          return (uint32_t)b[0] << 16 | (uint32_t)b[1] << 8 | b[2];
        };
    BOOL (^near)(uint32_t, uint32_t) = ^BOOL(uint32_t a, uint32_t b) {
      for (int shift = 0; shift < 24; shift += 8)
          if (abs((int)(a >> shift & 255) - (int)(b >> shift & 255)) > 14)
              return NO;
      return YES;
    };
    passed &= at(file, 20, 60, 1) == 0x2068de && at(file, 20, 180, 1) == 0x1b9d63;
    passed &= at(file, 399, 239, 1) == 0 && at(file, 350, 180, 1) == 0 &&
              at(file, 300, 120, 1) == 0 && at(file, 298, 180, 1) != at(file, 294, 180, 1);
    for (int x = 190; x <= 240; x += 3)
        passed &= near(at(file, x, 120, 1), 0x808080);
    const int points[][2] = {{20, 60},   {20, 180},  {200, 120}, {170, 40}, {262, 205},
                             {350, 180}, {397, 237}, {146, 60},  {150, 60}, {286, 40}};
    for (int i = 0; i < 10; i++)
        if (!near(at(file, points[i][0], points[i][1], 1),
                  at(seen, points[i][0], points[i][1], scale))) {
            printf("Preview differs at %d,%d: file %06x, canvas %06x\n", points[i][0],
                   points[i][1], at(file, points[i][0], points[i][1], 1),
                   at(seen, points[i][0], points[i][1], scale));
            passed = NO;
        }
    self.canvas.marks = [NSMutableData data];
    tools.selectedSegment = ArrowTool;
    [self tool:tools];
    [self useColor:palette[0].color];
    if (!passed)
        puts("Effects check failed");
    return passed;
}
// Typing, numbered steps, and a saved file that matches the canvas.
- (BOOL)exerciseText {
#define NEED(ok)                                                                                   \
    if (!(ok)) {                                                                                   \
        printf("Text check failed: %s\n", #ok);                                                    \
        return NO;                                                                                 \
    }
    NSBitmapImageRep *blank = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                     pixelsWide:800
                                                                     pixelsHigh:480
                                                                  bitsPerSample:8
                                                                samplesPerPixel:4
                                                                       hasAlpha:YES
                                                                       isPlanar:NO
                                                                 colorSpaceName:NSDeviceRGBColorSpace
                                                                    bytesPerRow:0
                                                                   bitsPerPixel:32];
    memset(blank.bitmapData, 255, blank.bytesPerRow * 480);
    [[blank representationUsingType:NSBitmapImageFileTypePNG properties:@{}]
        writeToURL:[self.folder URLByAppendingPathComponent:@"Blank.png"]
        atomically:NO];
    [self openFile:@"Blank.png"];
    Canvas *canvas = self.canvas;
    NSSegmentedControl *tools = [NSSegmentedControl new];
    tools.segmentCount = 7;
    tools.selectedSegment = TextTool;
    [self tool:tools];
    NEED(self.sizes.enabled && self.swatches[0].enabled && canvas.size == 36);
    void (^click)(double, double) = ^(double x, double y) {
      NSRect area = canvas.area;
      NSPoint p = NSMakePoint(area.origin.x + (x + .5) * area.size.width / 800,
                              area.origin.y + (y + .5) * area.size.height / 480);
      for (int type = 1; type <= 2; type++) {
          NSEvent *event = [NSEvent mouseEventWithType:(NSEventType)type
                                              location:[canvas convertPoint:p toView:nil]
                                         modifierFlags:0
                                             timestamp:0
                                          windowNumber:self.window.windowNumber
                                               context:nil
                                           eventNumber:0
                                            clickCount:1
                                              pressure:1];
          type == 1 ? [canvas mouseDown:event] : [canvas mouseUp:event];
      }
    };
    NSUInteger (^count)(void) = ^NSUInteger {
      return canvas.marks.length / sizeof(Shape);
    };
    Shape (^last)(void) = ^Shape {
      return ((const Shape *)canvas.marks.bytes)[count() - 1];
    };
    // Empty text, Escape and Undo leave nothing behind.
    click(60, 60);
    NEED(canvas.editor && self.window.firstResponder == canvas.editor && !count());
    click(70, 70);
    NEED(canvas.editor && !count());
    [canvas.editor insertText:@"gone" replacementRange:NSMakeRange(0, 0)];
    [canvas.editor cancelOperation:nil];
    NEED(!canvas.editor && !count() && !self.dirty);
    click(60, 60);
    [canvas.editor insertText:@"gone" replacementRange:NSMakeRange(0, 0)];
    // A new capture refreshes the folder while someone is typing.
    [self refresh];
    NEED([canvas.editor.string isEqual:@"gone"]);
    [self undo:nil];
    NEED(!canvas.editor && !count());
    // Finished text stays where it was typed, at every size. Only the letters are green.
    NSRect (^letters)(void) = ^NSRect {
      NSBitmapImageRep *view = [canvas bitmapImageRepForCachingDisplayInRect:canvas.bounds];
      [canvas cacheDisplayInRect:canvas.bounds toBitmapImageRep:view];
      NSInteger left = view.pixelsWide, top = view.pixelsHigh, right = -1, bottom = -1;
      const unsigned char *data = view.bitmapData;
      NSInteger step = view.bitsPerPixel / 8;
      for (NSInteger y = 0; y < view.pixelsHigh; y++)
          for (NSInteger x = 0; x < view.pixelsWide; x++) {
              const unsigned char *c = data + y * view.bytesPerRow + x * step;
              if (c[1] > c[0] + 60 && c[1] > c[2] + 30) {
                  left = MIN(left, x), right = MAX(right, x);
                  top = MIN(top, y), bottom = MAX(bottom, y);
              }
          }
      return NSMakeRect(left, top, right - left, bottom - top);
    };
    [self useColor:0x1b9d63];
    for (int i = 0; i < 4; i++) {
        [self useSize:i];
        click(200, 150);
        [canvas.editor insertText:i % 2 ? @"Hxg 你 😀\nline" : @"Hxg\nline"
                 replacementRange:NSMakeRange(0, 0)];
        canvas.editor.insertionPointColor = NSColor.clearColor;
        NSRect typed = letters();
        [canvas finishText];
        NSRect placed = letters();
        if (typed.size.width < 20 || fabs(NSMinX(typed) - NSMinX(placed)) > 2 ||
            fabs(NSMinY(typed) - NSMinY(placed)) > 2 || fabs(NSMaxX(typed) - NSMaxX(placed)) > 2 ||
            fabs(NSMaxY(typed) - NSMaxY(placed)) > 2) {
            printf("Text moved at size %d: typed %s, placed %s\n", textSizes[i],
                   NSStringFromRect(typed).UTF8String, NSStringFromRect(placed).UTF8String);
            return NO;
        }
        [self undo:nil];
    }
    [self useSize:1];
    // Color and size follow the text being typed. Clicking away finishes it.
    click(60, 100);
    [canvas.editor insertText:@"Héllo 你好 😀\nsecond" replacementRange:NSMakeRange(0, 0)];
    [self useColor:0x2068de];
    [self useSize:2];
    click(700, 400);
    NEED(!canvas.editor && count() == 1 && last().color == 0x2068de && last().size == 56);
    NEED([canvas.texts[last().text] isEqual:@"Héllo 你好 😀\nsecond"] && self.dirty);
    // Command keys belong to the text, not to Copy, Undo and Delete.
    click(60, 300);
    BOOL (^press)(NSString *) = ^BOOL(NSString *key) {
      return [canvas.editor
          performKeyEquivalent:[NSEvent keyEventWithType:NSEventTypeKeyDown
                                                location:NSZeroPoint
                                           modifierFlags:NSEventModifierFlagCommand
                                               timestamp:0
                                            windowNumber:self.window.windowNumber
                                                 context:nil
                                              characters:key
                             charactersIgnoringModifiers:key
                                               isARepeat:NO
                                                 keyCode:0]];
    };
    [canvas.editor insertText:@"wrong" replacementRange:NSMakeRange(0, 0)];
    NEED(press(@"a") && canvas.editor.selectedRange.length == 5 && press(@"z") && count() == 1);
    canvas.editor.string = @"wrong";
    NEED(press(@"\x7f") && !canvas.editor.string.length && self.current);
    [canvas.editor insertText:@"Kept" replacementRange:NSMakeRange(0, 0)];
    NEED(press(@"\r") && !canvas.editor && count() == 2);
    // Steps count up, and Undo gives the number back.
    tools.selectedSegment = StepTool;
    [self tool:tools];
    for (int i = 1; i <= 3; i++) {
        click(500 + 90 * i, 60);
        NEED(last().kind == StepTool && last().text == i);
    }
    [self undo:nil];
    click(770, 60);
    NEED(last().text == 3);
    // A step in the corner, and redaction over text.
    click(799, 479);
    Shape cover = {RedactTool, 60, 300, 120, 340, 0};
    [canvas.marks appendBytes:&cover length:sizeof cover];
    // Compare the file and the canvas at the file's size.
    NSData * (^pixels)(CGImageRef) = ^NSData *(CGImageRef image) {
      NSMutableData *data = [NSMutableData dataWithLength:200 * 120 * 4];
      CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
      CGContextRef c = CGBitmapContextCreate(data.mutableBytes, 200, 120, 8, 800, srgb,
                                             (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
      CGColorSpaceRelease(srgb);
      CGContextSetInterpolationQuality(c, kCGInterpolationHigh);
      CGContextDrawImage(c, CGRectMake(0, 0, 200, 120), image);
      CGContextRelease(c);
      return data;
    };
    NSBitmapImageRep *saved = [NSBitmapImageRep imageRepWithData:self.png];
    NEED(saved.pixelsWide == 800 && saved.pixelsHigh == 480);
    CGImageRef preview = [canvas copyPreview];
    NSData *file = pixels(saved.CGImage), *seen = pixels(preview);
    CGImageRelease(preview);
    const unsigned char *a = file.bytes, *b = seen.bytes;
    double difference = 0;
    NSUInteger ink = 0;
    for (NSUInteger i = 0; i < file.length; i++) {
        difference += abs(a[i] - b[i]);
        ink += a[i] < 128;
    }
    printf("Text: mean difference %.2f of 255, %lu dark samples\n", difference / file.length, ink);
    NEED(ink > 500 && difference / file.length < 1.5);
    NEED(shapeValue([saved colorAtX:90 y:320]) == 0);
    // Typing left open is saved too, and the next image starts clean.
    tools.selectedSegment = TextTool;
    [self tool:tools];
    NSUInteger before = count();
    click(300, 400);
    [canvas.editor insertText:@"Late" replacementRange:NSMakeRange(0, 0)];
    NEED([self writeInPlace] && count() == before + 1 && !self.dirty);
    [self openFile:@"Stripes.png"];
    NEED(!count() && !canvas.texts.count && !canvas.editor);
    tools.selectedSegment = ArrowTool;
    [self tool:tools];
    [self useColor:palette[0].color];
    [self useSize:1];
    NEED(!self.sizes.enabled);
#undef NEED
    return YES;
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
    Shape box = {BoxTool, 20, 20, 60, 45, palette[0].color};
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
    [self.selectAll performClick:nil];
    CHECK([self.selectAll.title isEqual:@"Deselect All"]);
    [self.grid selectAll:nil];
    CHECK(self.gridSelection.count == 4);
    [self.selectAll performClick:nil];
    CHECK(!self.gridSelection.count && [self.selectAll.title isEqual:@"Select All"]);
    [self.selectAll performClick:nil];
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
