#import "retention.h"
#import <Cocoa/Cocoa.h>
#import <Accelerate/Accelerate.h>
#import <ImageIO/ImageIO.h>
enum { ArrowTool, BoxTool, CircleTool, BlurTool, RedactTool, TextTool, StepTool, SelectTool,
       LineTool, PenTool, HighlightTool, CropTool };
typedef struct {
    int kind, x, y, u, v;
    uint32_t color; // 0xRRGGBB. Blur and Redact ignore it.
    int size;       // Height of text and steps, or the thickness of a line, in image pixels.
    int text;       // A step's number, or where the canvas keeps the words or a pen's points.
} Shape;
// What a shape needs besides its numbers: a drawn label, or the points of a pen.
typedef struct {
    const unsigned char *pixels;
    int x, y;
    uint32_t width, height;
    const int *points;
    size_t count;
} Extra;
static BOOL isLabel(int kind) {
    return kind == TextTool || kind == StepTool;
}
static BOOL isStroke(int kind) {
    return kind == ArrowTool || kind == BoxTool || kind == CircleTool || kind == LineTool ||
           kind == PenTool;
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
static BOOL isStraight(int kind) {
    return kind == ArrowTool || kind == LineTool;
}
// Labels and pen strokes move as a whole. Arrows and lines have two ends, the rest four corners.
static int handleCount(int kind) {
    return isLabel(kind) || kind == PenTool ? 0 : isStraight(kind) ? 2 : 4;
}
static NSPoint handlePoint(Shape s, int handle) {
    return NSMakePoint(handle == 0 || handle == 3 ? s.x : s.u,
                       handle == 0 || handle == 2 ? s.y : s.v);
}
// The renderer's arrow: a filled head that grows with the line.
static double arrowHead(Shape s) {
    return MIN(s.size * 5 + 6, MAX(1, hypot(s.u - s.x, s.v - s.y)));
}
// Shift gives squares, circles and arrows in steps of 45 degrees.
static NSPoint constrain(NSPoint from, NSPoint to, BOOL straight) {
    double dx = to.x - from.x, dy = to.y - from.y, side = MIN(fabs(dx), fabs(dy));
    if (straight && fabs(dx) > 2.414 * fabs(dy))
        return NSMakePoint(to.x, from.y);
    if (straight && fabs(dy) > 2.414 * fabs(dx))
        return NSMakePoint(from.x, to.y);
    return NSMakePoint(from.x + copysign(side, dx), from.y + copysign(side, dy));
}
static double lineDistance(NSPoint p, NSPoint a, NSPoint b) {
    double x = b.x - a.x, y = b.y - a.y, length = x * x + y * y;
    double t = length ? MAX(0, MIN(1, ((p.x - a.x) * x + (p.y - a.y) * y) / length)) : 0;
    return hypot(p.x - a.x - t * x, p.y - a.y - t * y);
}
static BOOL insideOval(NSPoint p, NSRect r) {
    if (r.size.width <= 0 || r.size.height <= 0)
        return NO;
    return hypot((p.x - NSMidX(r)) / (r.size.width / 2), (p.y - NSMidY(r)) / (r.size.height / 2)) <= 1;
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
                                  const Extra *, size_t, void (*)(const unsigned char *, size_t));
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
static const int textSizes[] = {24, 36, 56, 88}, strokeSizes[] = {2, 4, 8, 14};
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
static void render(CGImageRef image, NSData *marks, NSArray<NSString *> *texts,
                   NSArray<NSData *> *paths) {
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
    NSMutableData *extras = [NSMutableData dataWithLength:count * sizeof(Extra)];
    NSMutableArray *drawn = [NSMutableArray array]; // Owns the pixels during the call.
    for (size_t i = 0; i < count; i++) {
        Shape s = ((const Shape *)marks.bytes)[i];
        Extra *extra = (Extra *)extras.mutableBytes + i;
        if (s.kind == PenTool) {
            NSData *path = paths[s.text];
            extra->points = path.bytes;
            extra->count = path.length / sizeof(int[2]);
        }
        if (!isLabel(s.kind))
            continue;
        NSString *text = labelText(s, texts);
        NSRect box = NSIntersectionRect(NSIntegralRect(labelBounds(s, text)),
                                        NSMakeRect(0, 0, w, h));
        NSData *data = labelPixels(s, text, box);
        if (!data)
            return;
        [drawn addObject:data];
        *extra = (Extra){data.bytes, box.origin.x, box.origin.y, box.size.width, box.size.height};
    }
    silicon_render_pixels(pixels.bytes, (uint32_t)w, (uint32_t)h, marks.bytes, extras.bytes, count,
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
// The points of pen strokes, measured from where each one starts so that moving one is cheap.
@property NSMutableArray<NSData *> *paths;
@property NSMutableData *stroke; // The one being drawn.
@property TextEditor *editor;
@property int size, weight;
@property int tool;
@property uint32_t color;
@property BOOL drawing;
@property Shape pending;
// Earlier and undone versions of marks.
@property NSMutableArray<NSData *> *past, *future;
// A run of small changes, such as arrow keys, is undone at once.
@property NSString *run;
// Positions in marks, or -1. The text being edited is hidden under its editor.
@property NSInteger selected, editing;
// A shape being moved (handle -1) or resized.
@property BOOL adjusting, moved;
@property int handle;
@property Shape origin;
// Where the press began, in the window and in image pixels.
@property NSPoint grab, grabPixel;
@property(copy) void (^onChange)(void);
@property(copy) BOOL (^onKey)(NSEvent *);
@end
@implementation Canvas
- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) {
        [self reset];
        [self addTrackingArea:[[NSTrackingArea alloc]
                                  initWithRect:NSZeroRect
                                       options:NSTrackingMouseMoved | NSTrackingCursorUpdate |
                                               NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect
                                         owner:self
                                      userInfo:nil]];
    }
    return self;
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
- (void)reset {
    self.editing = self.selected = -1;
    [self cancelText];
    self.marks = [NSMutableData data];
    self.texts = [NSMutableArray array];
    self.paths = [NSMutableArray array];
    self.past = [NSMutableArray array];
    self.future = [NSMutableArray array];
    self.run = nil;
    self.drawing = self.adjusting = NO;
    [self changed];
}
- (void)changed {
    self.needsDisplay = YES;
    if (self.onChange)
        self.onChange();
}
- (NSUInteger)count {
    return self.marks.length / sizeof(Shape);
}
- (Shape *)shapes {
    return self.marks.mutableBytes;
}
- (void)select:(NSInteger)index {
    self.selected = index;
    self.run = nil;
    [self changed];
}
// Call before changing marks.
- (void)remember:(NSString *)run {
    if (!run || ![run isEqual:self.run])
        [self.past addObject:[self.marks copy]];
    [self.future removeAllObjects];
    self.run = run;
}
- (void)travel:(BOOL)redo {
    NSMutableArray *from = redo ? self.future : self.past, *to = redo ? self.past : self.future;
    if (!from.count || self.drawing || self.adjusting)
        return;
    NSUInteger before = self.count;
    int kind = self.selected < 0 ? CropTool : self.shapes[self.selected].kind;
    [to addObject:[self.marks copy]];
    self.marks = [from.lastObject mutableCopy];
    [from removeLastObject];
    BOOL same = self.count == before && kind != CropTool && self.shapes[self.selected].kind == kind;
    [self select:same ? self.selected : -1];
}
- (void)add:(Shape)s {
    [self remember:nil];
    [self.marks appendBytes:&s length:sizeof s];
    [self select:self.count - 1];
}
- (void)replace:(Shape)s run:(NSString *)run {
    if (!memcmp(&s, &self.shapes[self.selected], sizeof s))
        return;
    [self remember:run];
    self.shapes[self.selected] = s;
    [self changed];
}
- (void)removeSelected:(id)sender {
    if (self.selected < 0 || self.adjusting)
        return;
    [self remember:nil];
    [self.marks replaceBytesInRange:NSMakeRange(self.selected * sizeof(Shape), sizeof(Shape))
                          withBytes:NULL
                             length:0];
    [self select:-1];
}
- (void)moveSelectedTo:(NSInteger)index {
    if (self.selected < 0 || self.selected == index || self.adjusting)
        return;
    [self remember:nil];
    Shape s = self.shapes[self.selected];
    [self.marks replaceBytesInRange:NSMakeRange(self.selected * sizeof s, sizeof s)
                          withBytes:NULL
                             length:0];
    [self.marks replaceBytesInRange:NSMakeRange(index * sizeof s, 0) withBytes:&s length:sizeof s];
    [self select:index];
}
- (void)bringToFront:(id)sender {
    [self moveSelectedTo:(NSInteger)self.count - 1];
}
- (void)sendToBack:(id)sender {
    [self moveSelectedTo:0];
}
- (void)duplicate:(id)sender {
    if (self.selected < 0 || self.adjusting)
        return;
    Shape from = self.shapes[self.selected], s = [self shift:from x:14 y:14];
    if (s.x == from.x && s.y == from.y)
        s = [self shift:from x:-14 y:-14];
    if (s.kind == StepTool)
        s.text = self.nextStep;
    [self add:s];
}
- (void)editSelected:(id)sender {
    if (self.selected >= 0 && !self.adjusting && self.shapes[self.selected].kind == TextTool)
        [self editText:self.selected];
}
- (void)recolor:(uint32_t)color run:(NSString *)run {
    if (self.selected < 0 || self.adjusting || isEffect(self.shapes[self.selected].kind))
        return;
    Shape s = self.shapes[self.selected];
    s.color = color;
    [self replace:s run:run];
}
- (void)resizeSelected:(NSInteger)index {
    if (self.selected < 0 || self.adjusting)
        return;
    Shape s = self.shapes[self.selected];
    if (!isLabel(s.kind) && !isStroke(s.kind))
        return;
    s.size = (isLabel(s.kind) ? textSizes : strokeSizes)[index];
    [self replace:s run:nil];
}
// Shapes stay on the image, and text keeps some of its first letters there.
- (Shape)shift:(Shape)s x:(double)dx y:(double)dy {
    NSRect c = self.crop;
    int margin = s.kind == TextTool ? s.size : 0;
    int left = NSMinX(c) - MIN(s.x, s.u), right = NSMaxX(c) - 1 - margin - MAX(s.x, s.u),
        up = NSMinY(c) - MIN(s.y, s.v), down = NSMaxY(c) - 1 - margin - MAX(s.y, s.v);
    // Something already past an edge may stay there.
    int x = MAX(MIN(0, left), MIN(MAX(0, right), lround(dx)));
    int y = MAX(MIN(0, up), MIN(MAX(0, down), lround(dy)));
    s.x += x, s.u += x, s.y += y, s.v += y;
    return s;
}
- (CGFloat)scale {
    return self.area.size.width / self.crop.size.width;
}
- (NSPoint)viewPoint:(NSPoint)pixel {
    NSRect r = self.area, c = self.crop;
    return NSMakePoint(r.origin.x + (pixel.x - c.origin.x) * self.scale,
                       r.origin.y + (pixel.y - c.origin.y) * self.scale);
}
// How strongly a shape claims a point: 0 misses it, 1 is the empty middle of an outline. Blurs and
// redactions are always drawn on top.
- (int)claim:(Shape)s at:(NSPoint)p {
    double pad = 6 / self.scale;
    if (s.kind == CropTool)
        return 0;
    // Like the middle of a box, so shapes under or over a highlight are easy to reach.
    if (s.kind == HighlightTool)
        return NSPointInRect(p, NSInsetRect([self covered:s], -pad, -pad));
    if (isEffect(s.kind))
        return NSPointInRect(p, NSInsetRect([self covered:s], -pad, -pad)) ? 3 + (s.kind == RedactTool)
                                                                           : 0;
    if (s.kind == TextTool) {
        NSSize size = textSize(labelText(s, self.texts), s.size);
        return NSPointInRect(p, NSInsetRect(NSMakeRect(s.x, s.y, size.width, size.height), -pad, -pad))
                   ? 2
                   : 0;
    }
    if (s.kind == StepTool)
        return hypot(p.x - s.x, p.y - s.y) <= stepRadius(s) + stepRing(s) + pad ? 2 : 0;
    pad += s.size / 2.;
    NSPoint from = NSMakePoint(s.x, s.y), to = NSMakePoint(s.u, s.v);
    if (isStraight(s.kind)) {
        if (lineDistance(p, from, to) <= pad)
            return 2;
        double head = arrowHead(s), length = hypot(to.x - from.x, to.y - from.y);
        NSPoint neck = NSMakePoint(to.x - (to.x - from.x) * head / MAX(1, length),
                                   to.y - (to.y - from.y) * head / MAX(1, length));
        return s.kind == ArrowTool && lineDistance(p, neck, to) <= head * .42 + 2 ? 2 : 0;
    }
    if (s.kind == PenTool) {
        NSData *path = [self pathOf:s];
        const int(*points)[2] = path.bytes;
        NSPoint last = from;
        for (NSUInteger i = 0; i < path.length / sizeof *points; i++) {
            NSPoint next = NSMakePoint(s.x + points[i][0], s.y + points[i][1]);
            if (lineDistance(p, last, next) <= pad)
                return 2;
            last = next;
        }
        return 0;
    }
    NSRect r = NSMakeRect(MIN(s.x, s.u), MIN(s.y, s.v), abs(s.x - s.u), abs(s.y - s.v));
    NSRect outer = NSInsetRect(r, -pad, -pad), inner = NSMakeRect(r.origin.x + pad, r.origin.y + pad,
                                                                  r.size.width - 2 * pad,
                                                                  r.size.height - 2 * pad);
    BOOL oval = s.kind == CircleTool;
    if (!(oval ? insideOval(p, outer) : NSPointInRect(p, outer)))
        return 0;
    BOOL hollow = inner.size.width > 0 && inner.size.height > 0 &&
                  (oval ? insideOval(p, inner) : NSPointInRect(p, inner));
    return hollow ? 1 : 2;
}
- (NSData *)pathOf:(Shape)s {
    return s.text < 0 ? self.stroke : self.paths[s.text];
}
- (NSRect)boundsOf:(Shape)s {
    NSRect r = [self covered:s];
    if (s.kind == PenTool) {
        NSData *path = [self pathOf:s];
        const int(*points)[2] = path.bytes;
        for (NSUInteger i = 0; i < path.length / sizeof *points; i++)
            r = NSUnionRect(r, NSMakeRect(s.x + points[i][0], s.y + points[i][1], 1, 1));
        r = NSInsetRect(r, -s.size / 2., -s.size / 2.);
    } else if (s.kind == TextTool)
        r.size = textSize(labelText(s, self.texts), s.size);
    else if (s.kind == StepTool)
        r = labelBounds(s, @"");
    return r;
}
- (NSInteger)shapeUnder:(NSPoint)p {
    NSInteger best = -1;
    int most = 0;
    for (NSInteger i = self.count - 1; i >= 0; i--) {
        int claim = [self claim:self.shapes[i] at:p];
        if (claim > most) {
            most = claim;
            best = i;
        }
    }
    return best;
}
// What a press would grab: a handle of the selection, or a shape to move. NO means draw.
- (BOOL)grabs:(NSEvent *)e handle:(int *)handle shape:(NSInteger *)shape {
    NSPoint at = [self convertPoint:e.locationInWindow fromView:nil];
    *handle = -1;
    *shape = -1;
    if (!self.image)
        return NO;
    if (self.selected >= 0) {
        Shape s = self.shapes[self.selected];
        double nearest = 9;
        for (int i = 0; i < handleCount(s.kind); i++) {
            NSPoint h = [self viewPoint:handlePoint(s, i)];
            double distance = hypot(at.x - h.x, at.y - h.y);
            if (distance < nearest) {
                nearest = distance;
                *handle = i;
                *shape = self.selected;
            }
        }
        if (*handle >= 0)
            return YES;
    }
    if (!NSPointInRect(at, self.area))
        return NO;
    NSPoint p = [self pixel:e];
    // The line of the selection can be dragged with any tool.
    if (self.selected >= 0 && [self claim:self.shapes[self.selected] at:p] == 2) {
        *shape = self.selected;
        return YES;
    }
    NSInteger under = [self shapeUnder:p];
    if (under < 0 || !(self.tool == SelectTool || e.modifierFlags & NSEventModifierFlagCommand ||
                       (isLabel(self.tool) && self.shapes[under].kind == self.tool)))
        return NO;
    *shape = under;
    return YES;
}
- (void)mouseMoved:(NSEvent *)e {
    int handle;
    NSInteger shape;
    if (self.editor && NSPointInRect([self convertPoint:e.locationInWindow fromView:nil],
                                     self.editor.frame))
        return;
    BOOL grabs = [self grabs:e handle:&handle shape:&shape];
    BOOL draws = self.tool != SelectTool && self.image &&
                 NSPointInRect([self convertPoint:e.locationInWindow fromView:nil], self.area);
    [grabs && handle < 0 ? NSCursor.openHandCursor
     : grabs || draws    ? NSCursor.crosshairCursor
                         : NSCursor.arrowCursor set];
}
- (void)cursorUpdate:(NSEvent *)e {
    [self mouseMoved:e];
}
- (void)keyDown:(NSEvent *)e {
    NSEventModifierFlags flags =
        e.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl |
                           NSEventModifierFlagOption | NSEventModifierFlagShift);
    unichar key = e.charactersIgnoringModifiers.length ? [e.charactersIgnoringModifiers characterAtIndex:0] : 0;
    BOOL some = self.selected >= 0;
    if (key == 27 && (self.drawing || self.adjusting || some)) {
        [self cancelDrag];
        return;
    }
    if (self.drawing || self.adjusting)
        return;
    if (some && flags == NSEventModifierFlagCommand && (key == 'd' || key == 'D')) {
        [self duplicate:nil];
        return;
    }
    if (flags & ~NSEventModifierFlagShift) {
        [super keyDown:e];
        return;
    }
    if (some && isDeleteKey(e)) {
        [self removeSelected:nil];
        return;
    }
    if (some && key == '\r' && self.shapes[self.selected].kind == TextTool) {
        [self editSelected:nil];
        return;
    }
    int x = (key == NSRightArrowFunctionKey) - (key == NSLeftArrowFunctionKey),
        y = (key == NSDownArrowFunctionKey) - (key == NSUpArrowFunctionKey),
        step = flags ? 10 : 1;
    if (some && (x || y)) {
        [self replace:[self shift:self.shapes[self.selected] x:x * step y:y * step] run:@"nudge"];
        return;
    }
    if (!self.onKey || !self.onKey(e))
        [super keyDown:e];
}
// Escape puts a shape back, drops one being drawn, or clears the selection.
- (void)cancelDrag {
    if (self.adjusting && self.moved) {
        self.shapes[self.selected] = self.origin;
        [self.past removeLastObject];
    } else if (!self.drawing)
        self.selected = -1;
    self.drawing = self.adjusting = NO;
    [self select:self.selected];
}
- (NSMenu *)menuForEvent:(NSEvent *)e {
    if (self.editor || self.drawing || self.adjusting || !self.image ||
        !NSPointInRect([self convertPoint:e.locationInWindow fromView:nil], self.area))
        return nil;
    [self select:[self shapeUnder:[self pixel:e]]];
    [self.window makeFirstResponder:self];
    NSMenu *menu = [NSMenu new];
    void (^item)(NSString *, SEL) = ^(NSString *title, SEL action) {
      [menu addItemWithTitle:title action:action keyEquivalent:@""].target = self;
    };
    if (self.selected < 0) {
        if (NSEqualSizes(self.crop.size, self.image.size))
            return nil;
        item(@"Reset Crop", @selector(resetCrop:));
        return menu;
    }
    int kind = self.shapes[self.selected].kind;
    if (kind == TextTool)
        item(@"Edit Text", @selector(editSelected:));
    item(@"Duplicate", @selector(duplicate:));
    if (!isEffect(kind)) {
        item(@"Bring to Front", @selector(bringToFront:));
        item(@"Send to Back", @selector(sendToBack:));
    }
    [menu addItem:NSMenuItem.separatorItem];
    item(@"Delete Shape", @selector(removeSelected:));
    return menu;
}
- (BOOL)isFlipped {
    return YES;
}
// The part of the image that is kept. Shapes stay in whole image coordinates.
- (NSRect)crop {
    for (NSUInteger i = 0; i < self.count; i++)
        if (self.shapes[i].kind == CropTool)
            return [self covered:self.shapes[i]];
    return NSMakeRect(0, 0, self.image.size.width, self.image.size.height);
}
- (void)removeCrop {
    for (NSInteger i = self.count - 1; i >= 0; i--)
        if (self.shapes[i].kind == CropTool)
            [self.marks replaceBytesInRange:NSMakeRange(i * sizeof(Shape), sizeof(Shape))
                                  withBytes:NULL
                                     length:0];
}
- (void)cropTo:(Shape)s {
    [self remember:nil];
    [self removeCrop];
    [self.marks appendBytes:&s length:sizeof s];
    [self select:-1];
}
- (void)resetCrop:(id)sender {
    [self remember:nil];
    [self removeCrop];
    [self select:-1];
}
- (NSRect)area {
    NSSize s = self.crop.size;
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
    NSRect c = self.crop;
    double x = (p.x - r.origin.x) * c.size.width / r.size.width,
           y = (p.y - r.origin.y) * c.size.height / r.size.height;
    return NSMakePoint(c.origin.x + MAX(0, MIN(c.size.width - 1, x)),
                       c.origin.y + MAX(0, MIN(c.size.height - 1, y)));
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
    [self openEditor:@""];
}
- (void)editText:(NSInteger)index {
    [self select:index]; // Also shows its color and size in the toolbar.
    self.pending = self.shapes[index];
    self.editing = index;
    [self openEditor:labelText(self.pending, self.texts)];
    [self.editor selectAll:nil];
}
- (void)openEditor:(NSString *)text {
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
    editor.string = text;
    self.editor = editor;
    [self addSubview:editor];
    [self styleText];
    [self.window makeFirstResponder:editor];
    [self changed];
}
// Follow the chosen color and size, the words so far and the window.
- (void)styleText {
    if (!self.editor)
        return;
    Shape s = self.pending;
    s.color = self.color;
    s.size = self.size;
    self.pending = s;
    CGFloat scale = self.scale;
    NSPoint corner = [self viewPoint:NSMakePoint(s.x, s.y)];
    NSDictionary *style = textStyle(s.color, s.size * scale);
    self.editor.font = style[NSFontAttributeName];
    self.editor.textColor = self.editor.insertionPointColor = style[NSForegroundColorAttributeName];
    self.editor.typingAttributes = style;
    NSSize size = textSize(self.editor.string.length ? self.editor.string : @" ", s.size * scale);
    // Leave room for the caret and for a new, still empty line.
    self.editor.frame = NSMakeRect(corner.x, corner.y, size.width + s.size * scale, size.height + s.size * scale * 1.3);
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
    self.editing = -1;
    if (!editor)
        return;
    editor.delegate = nil;
    if (self.window.firstResponder == editor)
        [self.window makeFirstResponder:self];
    [editor removeFromSuperview];
    [self changed];
}
- (void)finishText {
    if (!self.editor)
        return;
    if (self.editor.hasMarkedText)
        [self.editor unmarkText];
    NSString *text = [self.editor.string copy];
    Shape s = self.pending;
    NSInteger editing = self.editing;
    [self cancelText];
    if (![text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet]
             .length) {
        // Clearing the words of a placed text removes it.
        if (editing >= 0) {
            [self select:editing];
            [self removeSelected:nil];
        }
        return;
    }
    NSUInteger index = [self.texts indexOfObject:text];
    if (index == NSNotFound) {
        index = self.texts.count;
        [self.texts addObject:text];
    }
    s.u = s.x;
    s.v = s.y;
    s.text = (int)index;
    if (editing < 0) {
        [self add:s];
        return;
    }
    [self select:editing];
    [self replace:s run:nil];
}
- (void)mouseDown:(NSEvent *)e {
    if (self.editor) {
        // The first click away only finishes the text.
        BOOL typed = self.editor.string.length;
        [self finishText];
        if (typed)
            return;
    }
    [self.window makeFirstResponder:self];
    int handle;
    NSInteger shape;
    if ([self grabs:e handle:&handle shape:&shape]) {
        if (shape != self.selected)
            [self select:shape];
        if (handle < 0 && e.clickCount == 2 && self.shapes[shape].kind == TextTool) {
            [self editText:shape];
            return;
        }
        self.origin = self.shapes[shape];
        self.grab = e.locationInWindow;
        self.grabPixel = [self pixel:e];
        self.handle = handle;
        self.adjusting = YES;
        self.moved = NO;
        return;
    }
    [self select:-1];
    if (self.tool == SelectTool ||
        !NSPointInRect([self convertPoint:e.locationInWindow fromView:nil], self.area))
        return;
    NSPoint p = [self pixel:e];
    if (self.tool == TextTool) {
        [self startText:p];
        return;
    }
    self.pending = (Shape){self.tool, p.x, p.y, p.x, p.y, self.color,
                           isStroke(self.tool) ? self.weight : 0, self.tool == PenTool ? -1 : 0};
    self.stroke = [NSMutableData data];
    if (self.tool == StepTool) {
        Shape s = self.pending;
        s.size = self.size;
        s.text = self.nextStep;
        self.pending = s;
        self.needsDisplay = YES;
    }
    self.drawing = YES;
}
- (void)adjust:(NSEvent *)e {
    NSPoint at = e.locationInWindow, p = [self pixel:e];
    // A click that slips a little is still a click.
    if (!self.moved && hypot(at.x - self.grab.x, at.y - self.grab.y) < 3)
        return;
    Shape s = self.origin;
    if (self.handle < 0)
        s = [self shift:s x:p.x - self.grabPixel.x y:p.y - self.grabPixel.y];
    else {
        // The opposite end stays where it is.
        NSPoint fixed = handlePoint(s, self.handle ^ 1);
        if (e.modifierFlags & NSEventModifierFlagShift)
            p = constrain(fixed, p, isStraight(s.kind));
        if ((int)p.x == (int)fixed.x && (int)p.y == (int)fixed.y)
            return;
        *(self.handle == 0 || self.handle == 3 ? &s.x : &s.u) = p.x;
        *(self.handle == 0 || self.handle == 2 ? &s.y : &s.v) = p.y;
    }
    if (!self.moved)
        [self remember:nil];
    self.moved = YES;
    self.shapes[self.selected] = s;
    self.needsDisplay = YES;
}
- (void)mouseDragged:(NSEvent *)e {
    if (self.adjusting)
        [self adjust:e];
    if (!self.drawing)
        return;
    NSPoint p = [self pixel:e];
    Shape s = self.pending;
    if (e.modifierFlags & NSEventModifierFlagShift && s.kind != StepTool && s.kind != PenTool)
        p = constrain(NSMakePoint(s.x, s.y), p, isStraight(s.kind));
    if (s.kind == PenTool && ((int)p.x != s.u || (int)p.y != s.v)) {
        int point[] = {(int)p.x - s.x, (int)p.y - s.y};
        [self.stroke appendBytes:point length:sizeof point];
    }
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
    if (self.adjusting) {
        [self adjust:e];
        self.adjusting = NO;
        if (!self.moved && self.tool == TextTool && self.handle < 0 &&
            !(e.modifierFlags & NSEventModifierFlagCommand))
            [self editSelected:nil];
        else
            [self changed];
        return;
    }
    if (!self.drawing)
        return;
    [self mouseDragged:e];
    self.drawing = NO;
    Shape s = self.pending;
    if (s.kind == CropTool) {
        // A slip is not a crop.
        if (abs(s.x - s.u) >= 4 && abs(s.y - s.v) >= 4)
            [self cropTo:s];
    } else if (s.kind == PenTool) {
        if (self.stroke.length) {
            s.text = (int)self.paths.count;
            [self.paths addObject:self.stroke];
            [self add:s];
        }
    } else if (s.kind == StepTool || s.x != s.u || s.y != s.v)
        [self add:s];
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
        NSRect edge = [self viewRect:[self covered:self.pending]];
        [NSColor.controlAccentColor setStroke];
        [NSBezierPath strokeRect:NSInsetRect(edge, .5, .5)];
    }
    if (self.drawing && self.pending.kind == CropTool) {
        NSRect keep = [self viewRect:[self covered:self.pending]];
        NSBezierPath *shade = [NSBezierPath bezierPathWithRect:r];
        [shade appendBezierPathWithRect:keep];
        shade.windingRule = NSWindingRuleEvenOdd;
        [[NSColor.blackColor colorWithAlphaComponent:.55] setFill];
        [shade fill];
        [NSColor.whiteColor setStroke];
        [NSBezierPath strokeRect:NSInsetRect(keep, .5, .5)];
    }
    if (self.selected >= 0 && !self.editor)
        [self drawSelection];
}
- (NSRect)viewRect:(NSRect)pixels {
    NSPoint corner = [self viewPoint:pixels.origin];
    return NSMakeRect(corner.x, corner.y, pixels.size.width * self.scale,
                      pixels.size.height * self.scale);
}
// Only on screen. A white edge keeps it visible over any picture.
- (void)drawSelection {
    Shape s = self.shapes[self.selected];
    // Boxes, arrows and lines show their own color, so only the handles are added.
    if (!isStraight(s.kind) && s.kind != BoxTool) {
        NSRect r = [self viewRect:[self boundsOf:s]];
        NSBezierPath *edge =
            [NSBezierPath bezierPathWithRect:handleCount(s.kind) ? r : NSInsetRect(r, -3, -3)];
        edge.lineWidth = 3;
        [[NSColor.whiteColor colorWithAlphaComponent:.8] setStroke];
        [edge stroke];
        edge.lineWidth = 1;
        [NSColor.controlAccentColor setStroke];
        [edge stroke];
    }
    for (int i = 0; i < handleCount(s.kind); i++) {
        NSPoint p = [self viewPoint:handlePoint(s, i)];
        NSBezierPath *dot =
            [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(p.x - 4.5, p.y - 4.5, 9, 9)];
        dot.lineWidth = 2;
        [NSColor.whiteColor setFill];
        [dot fill];
        [NSColor.controlAccentColor setStroke];
        [dot stroke];
    }
}
- (void)drawImage:(NSRect)r {
    NSRect c = self.crop;
    c.origin.y = self.image.size.height - NSMaxY(c); // Images count from the bottom.
    [self.image drawInRect:r
                  fromRect:c
                 operation:NSCompositingOperationSourceOver
                  fraction:1
            respectFlipped:YES
                     hints:nil];
}
- (void)scaleTo:(NSRect)r {
    NSAffineTransform *t = [NSAffineTransform transform];
    [t translateXBy:r.origin.x yBy:r.origin.y];
    [t scaleBy:r.size.width / self.crop.size.width];
    [t translateXBy:-self.crop.origin.x yBy:-self.crop.origin.y];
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
    NSRect crop = self.crop;
    CGFloat scale = w / crop.size.width;
    for (NSUInteger i = 0; i < self.shapeCount; i++) {
        if ([self shapeAt:i].kind != BlurTool)
            continue;
        NSRect b = [self covered:[self shapeAt:i]];
        b = NSOffsetRect(b, -crop.origin.x, -crop.origin.y);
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
        if (isEffect(s.kind) || s.kind == CropTool || i == self.editing)
            continue;
        if (isLabel(s.kind)) {
            drawLabel(s, labelText(s, self.texts));
            continue;
        }
        NSRect rect = NSMakeRect(MIN(s.x, s.u), MIN(s.y, s.v), abs(s.x - s.u), abs(s.y - s.v));
        if (s.kind == HighlightTool) {
            [[shapeColor(s.color) colorWithAlphaComponent:98 / 255.] setFill];
            NSRectFillUsingOperation(rect, NSCompositingOperationSourceOver);
            continue;
        }
        NSBezierPath *p = [NSBezierPath bezierPath];
        p.lineWidth = s.size;
        p.lineCapStyle = NSLineCapStyleRound;
        p.lineJoinStyle = NSLineJoinStyleRound;
        [shapeColor(s.color) set];
        if (s.kind == ArrowTool) {
            double length = MAX(1, hypot(s.u - s.x, s.v - s.y)), head = arrowHead(s);
            double x = (s.u - s.x) / length, y = (s.v - s.y) / length;
            NSPoint (^behind)(double, double) = ^NSPoint(double depth, double side) {
              return NSMakePoint(s.u - x * depth - y * side, s.v - y * depth + x * side);
            };
            double wing = head * .42, back = head * .72 + wing * .67;
            NSBezierPath *tip = [NSBezierPath bezierPath];
            [tip moveToPoint:NSMakePoint(s.u, s.v)];
            [tip lineToPoint:behind(back, wing)];
            [tip lineToPoint:behind(head * .72, 0)];
            [tip lineToPoint:behind(back, -wing)];
            [tip closePath];
            [tip fill];
            [p moveToPoint:NSMakePoint(s.x, s.y)];
            [p lineToPoint:behind(head * .75, 0)];
        } else if (s.kind == LineTool) {
            [p moveToPoint:NSMakePoint(s.x, s.y)];
            [p lineToPoint:NSMakePoint(s.u, s.v)];
        } else if (s.kind == PenTool) {
            NSData *path = [self pathOf:s];
            const int(*points)[2] = path.bytes;
            [p moveToPoint:NSMakePoint(s.x, s.y)];
            for (NSUInteger k = 0; k < path.length / sizeof *points; k++)
                [p lineToPoint:NSMakePoint(s.x + points[k][0], s.y + points[k][1])];
        } else if (s.kind == BoxTool)
            [p appendBezierPathWithRect:rect];
        else
            [p appendBezierPathWithOvalInRect:rect];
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
@property NSSegmentedControl *tools;
@property NSButton *undoButton, *redoButton;
// What the next shape gets. Highlights keep their own color.
@property uint32_t ink, marker;
@property NSInteger textIndex, strokeIndex;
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
    return self.canvas.marks.length || self.saved.length || self.canvas.editor ||
           self.canvas.past.count || self.canvas.future.count;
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
    [self.canvas reset];
    self.canvas.image = image;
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
// The order and keys follow Windows.
static const struct {
    int tool;
    __unsafe_unretained NSString *name, *symbol, *tip;
    unichar key;
} toolbar[] = {
    {SelectTool, @"Select", @"cursorarrow", @"Move, resize or change a shape", 'v'},
    {ArrowTool, @"Arrow", @"arrow.up.right", @"Arrow", 'a'},
    {BoxTool, @"Box", @"rectangle", @"Box", 'r'},
    {CircleTool, @"Circle", @"circle", @"Circle", 'o'},
    {TextTool, @"Text", @"textformat", @"Text. Click the image and type", 't'},
    {StepTool, @"Step", @"1.circle", @"Step. Number a guide, one click each", 'n'},
    {LineTool, @"Line", @"line.diagonal", @"Line", 'l'},
    {PenTool, @"Pen", @"scribble", @"Pen. Draw freehand", 'p'},
    {HighlightTool, @"Highlight", @"highlighter", @"Highlight", 'h'},
    {BlurTool, @"Blur", @"drop.fill", @"Blur. Use Redact for private details", 'u'},
    {RedactTool, @"Redact", @"rectangle.fill", @"Redact. Cover private details with solid black", 'x'},
    {CropTool, @"Crop", @"crop", @"Crop. Drag over the part to keep", 'k'}};
enum { toolCount = sizeof toolbar / sizeof *toolbar };
- (void)tool:(NSSegmentedControl *)s {
    [self useTool:toolbar[s.selectedSegment].tool];
}
- (void)useTool:(int)tool {
    [self.canvas finishText];
    self.canvas.tool = tool;
    for (int i = 0; i < toolCount; i++)
        if (toolbar[i].tool == tool)
            self.tools.selectedSegment = i;
    if (tool == SelectTool)
        [self note:@"Drag a shape to move it. Double-click text to edit it."];
    else if (tool == TextTool)
        [self note:@"Click the image and type. Click away when you’re done."];
    else if (tool == StepTool)
        [self note:@"Click to place the next number."];
    else if (tool == CropTool)
        [self note:@"Drag over the part to keep. Undo brings the rest back."];
    [self.canvas select:-1];
}
// Keys the canvas or the list of pictures did not use.
- (BOOL)key:(NSEvent *)e {
    NSString *text = e.charactersIgnoringModifiers.lowercaseString;
    if (self.canvas.hidden || !self.canvas.image || !text.length ||
        e.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl |
                           NSEventModifierFlagOption))
        return NO;
    unichar key = [text characterAtIndex:0];
    for (int i = 0; i < toolCount; i++)
        if (toolbar[i].key == key) {
            [self useTool:toolbar[i].tool];
            return YES;
        }
    return NO;
}
// Show what the selection or the next shape uses.
- (void)syncControls {
    Canvas *canvas = self.canvas;
    int kind = canvas.tool;
    if (canvas.selected >= 0) {
        Shape s = canvas.shapes[canvas.selected];
        kind = s.kind;
        if (!canvas.editor && !isEffect(kind))
            [self showColor:s.color];
        for (int i = 0; i < 4 && !canvas.editor; i++)
            if ((isLabel(kind) ? textSizes : strokeSizes)[i] == s.size)
                [self.sizes selectItemAtIndex:i];
    } else if (!canvas.editor) {
        [self showColor:kind == HighlightTool ? self.marker : self.ink];
        [self.sizes selectItemAtIndex:isLabel(kind) ? self.textIndex : self.strokeIndex];
    }
    // Text being typed keeps its own size, and placed text brings its own when it opens.
    if (!canvas.editor)
        canvas.size = canvas.selected >= 0 && isLabel(kind) ? canvas.shapes[canvas.selected].size
                                                            : textSizes[self.textIndex];
    canvas.weight = strokeSizes[self.strokeIndex];
    self.sizes.enabled = isLabel(kind) || isStroke(kind);
    for (Swatch *swatch in self.swatches) {
        swatch.enabled = !isEffect(kind) && kind != CropTool;
        swatch.needsDisplay = YES;
    }
    self.well.enabled = !isEffect(kind) && kind != CropTool;
    self.undoButton.enabled = canvas.editor || canvas.past.count;
    self.redoButton.enabled = !canvas.editor && canvas.future.count;
}
- (void)showColor:(uint32_t)color {
    self.canvas.color = color;
    for (Swatch *swatch in self.swatches) {
        swatch.chosen = swatch.color == color;
        swatch.accessibilityValue = @(swatch.chosen);
        swatch.needsDisplay = YES;
    }
    if (shapeValue(self.well.color) != color)
        self.well.color = shapeColor(color);
}
// The selection decides what a control changes, and without one the tool does.
- (int)target {
    Canvas *canvas = self.canvas;
    return canvas.selected >= 0 ? canvas.shapes[canvas.selected].kind : canvas.tool;
}
- (void)keep:(NSInteger)value as:(NSString *)key {
    if (!self.testing)
        [NSUserDefaults.standardUserDefaults setInteger:value forKey:key];
}
// Applies to the text being typed or the selection, and to the next shape.
- (void)useColor:(uint32_t)color run:(NSString *)run {
    BOOL marker = self.target == HighlightTool;
    marker ? (self.marker = color) : (self.ink = color);
    [self keep:color as:marker ? @"HighlightColor" : @"ShapeColor"];
    [self showColor:color];
    if (self.canvas.editor)
        [self.canvas styleText];
    else
        [self.canvas recolor:color run:run];
}
- (void)useColor:(uint32_t)color {
    [self useColor:color run:nil];
}
- (void)useSize:(NSInteger)index {
    BOOL label = isLabel(self.target);
    label ? (self.textIndex = index) : (self.strokeIndex = index);
    [self keep:index as:label ? @"TextSize" : @"StrokeSize"];
    [self.sizes selectItemAtIndex:index];
    if (self.canvas.editor) {
        self.canvas.size = textSizes[index];
        [self.canvas styleText];
    } else
        [self.canvas resizeSelected:index];
    [self syncControls];
}
- (void)pickSize:(NSPopUpButton *)sizes {
    [self useSize:sizes.indexOfSelectedItem];
}
- (void)pickSwatch:(Swatch *)swatch {
    [self useColor:swatch.color];
}
// The color panel reports every step of a drag.
- (void)pickColor:(NSColorWell *)well {
    [self useColor:shapeValue(well.color) run:@"color"];
}
- (void)undo:(id)sender {
    if (self.canvas.editor)
        [self.canvas cancelText];
    else
        [self.canvas travel:NO];
}
- (void)redo:(id)sender {
    if (!self.canvas.editor)
        [self.canvas travel:YES];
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
    if (self.isPNG && !self.canvas.marks.length && !self.saved.length && self.unchangedOnDisk)
        return [NSData dataWithContentsOfURL:self.current];
    render([self.canvas.image CGImageForProposedRect:NULL context:nil hints:nil],
           self.canvas.marks, self.canvas.texts, self.canvas.paths);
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
        [self.canvas reset];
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
// The switch is in the menu app. Its saved setting arrives here while Studio is open.
- (void)observeValueForKeyPath:(NSString *)key
                      ofObject:(id)object
                        change:(NSDictionary *)change
                       context:(void *)context {
    dispatch_async(dispatch_get_main_queue(), ^{
      applyTheme();
    });
}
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
    } else {
        self.folder = [NSURL fileURLWithPath:args[1] isDirectory:YES];
        applyTheme();
        [NSUserDefaults.standardUserDefaults addObserver:self
                                              forKeyPath:themeKey
                                                 options:0
                                                 context:NULL];
    }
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
    self.canvas.onChange = ^{
      [owner syncControls];
    };
    self.canvas.onKey = ^BOOL(NSEvent *event) {
      unichar key = event.charactersIgnoringModifiers.length
                        ? [event.charactersIgnoringModifiers characterAtIndex:0]
                        : 0;
      // With nothing selected, the arrow keys go through the pictures.
      if (key == NSUpArrowFunctionKey || key == NSDownArrowFunctionKey) {
          [owner.table keyDown:event];
          return YES;
      }
      return [owner key:event];
    };
    self.table.onKey = ^BOOL(NSEvent *event) {
      return [owner key:event];
    };
    [root addSubview:self.canvas];
    NSMutableArray *symbols = [NSMutableArray array];
    for (int i = 0; i < toolCount; i++)
        [symbols addObject:[NSImage imageWithSystemSymbolName:toolbar[i].symbol
                                     accessibilityDescription:toolbar[i].name]];
    NSSegmentedControl *tools =
        [NSSegmentedControl segmentedControlWithImages:symbols
                                          trackingMode:NSSegmentSwitchTrackingSelectOne
                                                target:self
                                                action:@selector(tool:)];
    for (int i = 0; i < toolCount; i++) {
        NSString *key = [NSString stringWithCharacters:&toolbar[i].key length:1].uppercaseString;
        [tools setToolTip:[NSString stringWithFormat:@"%@ (%@)", toolbar[i].tip, key] forSegment:i];
        [tools setWidth:30 forSegment:i];
    }
    self.tools = tools;
    self.sizes = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [self.sizes addItemsWithTitles:@[ @"S", @"M", @"L", @"XL" ]];
    self.sizes.target = self;
    self.sizes.action = @selector(pickSize:);
    self.sizes.toolTip = self.sizes.accessibilityLabel = @"Line or text size";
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
    drawing.translatesAutoresizingMaskIntoConstraints = YES;
    drawing.autoresizingMask = NSViewMinYMargin;
    [root addSubview:drawing];
    NSInteger (^stored)(NSString *, NSInteger, NSInteger) =
        ^NSInteger(NSString *key, NSInteger limit, NSInteger fallback) {
          NSNumber *n = testing ? nil : [NSUserDefaults.standardUserDefaults objectForKey:key];
          return [n isKindOfClass:NSNumber.class] && n.integerValue >= 0 && n.integerValue <= limit
                     ? n.integerValue
                     : fallback;
        };
    self.ink = (uint32_t)stored(@"ShapeColor", 0xffffff, palette[0].color);
    self.marker = (uint32_t)stored(@"HighlightColor", 0xffffff, 0xffd82d);
    self.textIndex = stored(@"TextSize", 3, 1);
    self.strokeIndex = stored(@"StrokeSize", 3, 1);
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
    NSButton *undo = button(@"Undo", @selector(undo:), @"z", @"Undo (⌘Z)");
    NSButton *redo = button(@"Redo", @selector(redo:), @"Z", @"Redo (⇧⌘Z)");
    redo.keyEquivalentModifierMask |= NSEventModifierFlagShift;
    self.undoButton = undo;
    self.redoButton = redo;
    NSButton *copy = button(@"Copy", @selector(copyImage:), @"c", @"Copy the image (⌘C)");
    NSButton *saveCopy = button(@"Save Copy", @selector(saveCopy:), @"", @"Keep the original");
    NSButton *delete = button(@"Delete", @selector(removeSelected:), @"\b", @"Move to Trash (⌘⌫)");
    self.editorViews = @[ drawing, self.pinButton, undo, redo, copy, self.saveButton, saveCopy ];
    NSStackView *bar = [NSStackView stackViewWithViews:@[
        self.layout, self.pinButton, undo, redo, copy, self.saveButton, saveCopy, self.selectAll,
        delete
    ]];
    bar.frame = NSMakeRect(210, 575, 740, 34);
    bar.translatesAutoresizingMaskIntoConstraints = YES;
    bar.autoresizingMask = NSViewMinYMargin;
    self.bar = bar;
    [self useTool:ArrowTool];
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
                      [self exerciseText] && [self exerciseSelect] && [self exerciseLibrary];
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
    // The toolbars keep their place under the title when the window changes size.
    NSSize size = self.window.contentView.frame.size;
    for (int i = 0; i < 3; i++) {
        NSSize other = i == 0 ? NSMakeSize(960, 420) : i == 1 ? NSMakeSize(1400, 900) : size;
        [self.window setContentSize:other];
        [self.window.contentView layoutSubtreeIfNeeded];
        if (other.height - NSMaxY(self.bar.frame) > 20 || NSMaxY(self.bar.frame) > other.height ||
            NSMinY(self.editorViews[0].frame) < NSMaxY(self.canvas.frame) ||
            NSMaxY(self.editorViews[0].frame) > NSMinY(self.bar.frame)) {
            printf("Toolbar lost its place at %s\n", NSStringFromSize(other).UTF8String);
            return NO;
        }
    }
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
        [self useTool:i % 3];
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
        Shape box = {BoxTool, 20, 100, 100, 160, palette[0].color, 4};
        [self.canvas add:box];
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
    [self.canvas reset];
    [self openFile:@"Stripes.png"];
    [self useTool:BoxTool];
    [self.swatches[4] performClick:nil];
    BOOL passed = self.canvas.color == 0x2068de && self.swatches[4].chosen &&
                  !self.swatches[0].chosen && shapeValue(self.well.color) == 0x2068de;
    self.well.color = shapeColor(0x12ab34);
    [self pickColor:self.well];
    passed &= self.canvas.color == 0x12ab34 && !self.swatches[4].chosen;
    [self useTool:BlurTool];
    passed &= !self.swatches[0].enabled && !self.well.enabled;
    Shape shapes[] = {{BoxTool, 20, 20, 120, 100, 0x2068de, 4},
                      {BoxTool, 20, 130, 120, 220, 0x1b9d63, 4},
                      {BlurTool, 160, 20, 270, 220, 0},
                      {RedactTool, 399, 239, 300, 120, 0}};
    for (int i = 0; i < 4; i++)
        [self.canvas add:shapes[i]];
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
    [self.canvas reset];
    [self useTool:ArrowTool];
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
    [self useTool:TextTool];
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
    [self useTool:StepTool];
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
    [canvas add:cover];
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
    [self useTool:TextTool];
    NSUInteger before = count();
    click(300, 400);
    [canvas.editor insertText:@"Late" replacementRange:NSMakeRange(0, 0)];
    NEED([self writeInPlace] && count() == before + 1 && !self.dirty);
    [self openFile:@"Stripes.png"];
    NEED(!count() && !canvas.texts.count && !canvas.editor);
    [self useTool:ArrowTool];
    [self useColor:palette[0].color];
    [self useSize:1];
#undef NEED
    return YES;
}
// Moving, resizing, editing and removing placed shapes with real events, then the saved file.
- (BOOL)exerciseSelect {
#define NEED(ok)                                                                                   \
    if (!(ok)) {                                                                                   \
        printf("Select check failed: %s\n", #ok);                                                  \
        return NO;                                                                                 \
    }
    [self openFile:@"Blank.png"]; // 800 by 480
    Canvas *canvas = self.canvas;
    NSData *untouched = [NSData dataWithContentsOfURL:self.current];
    NSEvent * (^event)(NSEventType, double, double, int, NSEventModifierFlags) =
        ^NSEvent *(NSEventType type, double x, double y, int clicks, NSEventModifierFlags flags) {
          NSPoint p = [canvas viewPoint:NSMakePoint(x + .5, y + .5)];
          return [NSEvent mouseEventWithType:type
                                    location:[canvas convertPoint:p toView:nil]
                               modifierFlags:flags
                                   timestamp:0
                                windowNumber:self.window.windowNumber
                                     context:nil
                                 eventNumber:0
                                  clickCount:clicks
                                    pressure:1];
        };
    void (^drag)(double, double, double, double, NSEventModifierFlags) =
        ^(double x, double y, double u, double v, NSEventModifierFlags flags) {
          [canvas mouseDown:event(NSEventTypeLeftMouseDown, x, y, 1, flags)];
          [canvas mouseDragged:event(NSEventTypeLeftMouseDragged, (x + u) / 2, (y + v) / 2, 1, flags)];
          [canvas mouseUp:event(NSEventTypeLeftMouseUp, u, v, 1, flags)];
        };
    void (^click)(double, double, int) = ^(double x, double y, int clicks) {
      for (int i = 1; i <= clicks && !canvas.editor; i++) {
          [canvas mouseDown:event(NSEventTypeLeftMouseDown, x, y, i, 0)];
          if (!canvas.editor)
              [canvas mouseUp:event(NSEventTypeLeftMouseUp, x, y, i, 0)];
      }
    };
    void (^press)(unichar, NSEventModifierFlags) = ^(unichar key, NSEventModifierFlags flags) {
      NSString *text = [NSString stringWithCharacters:&key length:1];
      [canvas keyDown:[NSEvent keyEventWithType:NSEventTypeKeyDown
                                                  location:NSZeroPoint
                                             modifierFlags:flags
                                                 timestamp:0
                                              windowNumber:self.window.windowNumber
                                                   context:nil
                                                characters:text
                               charactersIgnoringModifiers:text
                                                 isARepeat:NO
                                                   keyCode:0]];
    };
    BOOL (^at)(NSUInteger, int, int, int, int) = ^BOOL(NSUInteger i, int x, int y, int u, int v) {
      Shape s = canvas.shapes[i];
      // Screen points round to the nearest image pixel.
      BOOL ok = abs(s.x - x) <= 1 && abs(s.y - y) <= 1 && abs(s.u - u) <= 1 && abs(s.v - v) <= 1;
      if (!ok)
          printf("Shape %lu is at %d,%d %d,%d\n", i, s.x, s.y, s.u, s.v);
      return ok;
    };
    NEED(canvas.count == 0 && !self.undoButton.enabled && !self.redoButton.enabled);
    // A shape is selected once drawn. Its corner resizes it with the drawing tool still chosen.
    [self useTool:BoxTool];
    drag(100, 100, 300, 200, 0);
    NEED(canvas.count == 1 && canvas.selected == 0 && at(0, 100, 100, 300, 200));
    drag(300, 200, 340, 240, 0);
    NEED(canvas.count == 1 && at(0, 100, 100, 340, 240));
    drag(340, 100, 320, 120, 0);
    NEED(canvas.count == 1 && at(0, 100, 120, 320, 240));
    // So does its line. The empty middle still draws.
    drag(200, 120, 220, 110, 0);
    NEED(canvas.count == 1 && at(0, 120, 110, 340, 230));
    drag(200, 150, 260, 200, 0);
    NEED(canvas.count == 2 && canvas.selected == 1);
    [self undo:nil];
    NEED(canvas.count == 1 && canvas.selected == -1);
    // Undo and redo cover each step.
    [self undo:nil];
    NEED(at(0, 100, 120, 320, 240));
    [self undo:nil];
    [self undo:nil];
    NEED(at(0, 100, 100, 300, 200) && self.undoButton.enabled);
    [self undo:nil];
    NEED(canvas.count == 0 && !self.undoButton.enabled && !self.dirty);
    NEED([self.png isEqual:untouched]);
    // A new screenshot refreshes the list. It must not cost the undone shapes.
    [self refresh];
    for (int i = 0; i < 4; i++)
        [self redo:nil];
    NEED(canvas.count == 1 && at(0, 120, 110, 340, 230));
    // Select moves a shape by its middle, and it stops at the edge of the image.
    [self useTool:SelectTool];
    click(200, 170, 1);
    NEED(canvas.selected == 0 && canvas.past.count == 4);
    drag(200, 170, 799, 479, 0);
    NEED(at(0, 579, 359, 799, 479) && self.png);
    drag(700, 420, 0, 0, 0);
    NEED(at(0, 0, 0, 220, 120));
    click(600, 400, 1);
    NEED(canvas.selected == -1 && canvas.count == 1);
    // A click that slips is not a move.
    NSUInteger steps = canvas.past.count;
    drag(100, 60, 101, 60, 0);
    NEED(canvas.selected == 0 && canvas.past.count == steps && at(0, 0, 0, 220, 120));
    // Shift draws a square and a level arrow.
    [self useTool:CircleTool];
    drag(400, 100, 500, 140, NSEventModifierFlagShift);
    NEED(at(1, 400, 100, 440, 140));
    [self useTool:ArrowTool];
    drag(400, 300, 600, 320, NSEventModifierFlagShift);
    NEED(at(2, 400, 300, 600, 300));
    // An arrow has two ends. Beside its line there is nothing to grab.
    drag(600, 300, 600, 400, 0);
    NEED(canvas.count == 3 && at(2, 400, 300, 600, 400));
    [self useTool:SelectTool];
    click(560, 310, 1);
    NEED(canvas.selected == -1);
    click(500, 350, 1);
    NEED(canvas.selected == 2);
    // Color follows the selection in both directions.
    [self useColor:0x1b9d63];
    NEED(canvas.shapes[2].color == 0x1b9d63 && canvas.shapes[0].color == palette[0].color);
    click(420, 100, 1);
    NEED(canvas.selected == 1 && canvas.color == palette[0].color && self.swatches[0].chosen);
    // Dragging through the color panel is one undo.
    steps = canvas.past.count;
    for (int i = 1; i <= 5; i++) {
        self.well.color = shapeColor(0x101010 * i);
        [self pickColor:self.well];
    }
    NEED(canvas.shapes[1].color == 0x505050 && canvas.past.count == steps + 1);
    [self undo:nil];
    NEED(canvas.shapes[1].color == palette[0].color);
    // Arrow keys nudge, once per undo. Delete removes the shape and never the file.
    click(420, 100, 1);
    for (int i = 0; i < 3; i++)
        press(NSRightArrowFunctionKey, 0);
    press(NSDownArrowFunctionKey, NSEventModifierFlagShift);
    NEED(at(1, 403, 110, 443, 150));
    [self undo:nil];
    NEED(at(1, 400, 100, 440, 140));
    press('d', NSEventModifierFlagCommand);
    NEED(canvas.count == 4 && at(3, 414, 114, 454, 154));
    NSUInteger files = self.files.count;
    press(0x7f, 0);
    press(0x7f, 0);
    NEED(canvas.count == 3 && canvas.selected == -1 && self.files.count == files && self.current);
    // Keys choose tools.
    press('r', 0);
    NEED(canvas.tool == BoxTool && toolbar[self.tools.selectedSegment].tool == BoxTool);
    press('v', 0);
    NEED(canvas.tool == SelectTool);
    // Move text, then change its words, color and size in place.
    [self useTool:TextTool];
    [self useSize:1];
    click(300, 200, 1);
    [canvas.editor insertText:@"Move me" replacementRange:NSMakeRange(0, 0)];
    click(700, 60, 1);
    [canvas finishText];
    NEED(canvas.count == 4 && canvas.selected == 3 && !canvas.editor);
    Shape text = canvas.shapes[3];
    drag(text.x + 20, text.y + 20, text.x + 120, text.y + 70, 0);
    NEED(canvas.count == 4 && at(3, text.x + 100, text.y + 50, text.x + 100, text.y + 50));
    text = canvas.shapes[3];
    [self useTool:SelectTool];
    click(text.x + 20, text.y + 20, 2);
    NEED(canvas.editor && [canvas.editor.string isEqual:@"Move me"] && canvas.editing == 3);
    canvas.editor.string = @"Changed";
    [self useColor:0x2068de];
    [self useSize:2];
    [canvas finishText];
    NEED(canvas.count == 4 && at(3, text.x, text.y, text.x, text.y) &&
         canvas.shapes[3].color == 0x2068de && canvas.shapes[3].size == 56);
    NEED([labelText(canvas.shapes[3], canvas.texts) isEqual:@"Changed"]);
    [self undo:nil];
    NEED([labelText(canvas.shapes[3], canvas.texts) isEqual:@"Move me"]);
    // Escape keeps the old words. Opening and closing text changes nothing.
    steps = canvas.past.count;
    [canvas editText:3];
    canvas.editor.string = @"Dropped";
    [canvas.editor cancelOperation:nil];
    [canvas editText:3];
    [canvas finishText];
    NEED(canvas.past.count == steps &&
         [labelText(canvas.shapes[3], canvas.texts) isEqual:@"Move me"]);
    // Text cannot be lost off the right or bottom edge.
    drag(text.x + 20, text.y + 20, 799, 479, 0);
    drag(canvas.shapes[3].x + 5, canvas.shapes[3].y + 5, 799, 479, 0);
    NEED(canvas.shapes[3].x <= 763 && canvas.shapes[3].y <= 443 && self.png);
    // Clearing the words removes it.
    [canvas editText:3];
    canvas.editor.string = @"";
    [canvas finishText];
    NEED(canvas.count == 3);
    // A redaction that moves uncovers the old place and covers the new one in the saved file.
    while (canvas.past.count)
        [self undo:nil];
    [self useTool:RedactTool];
    drag(50, 50, 150, 100, 0);
    [self useTool:SelectTool];
    drag(100, 75, 400, 275, 0);
    NEED(canvas.count == 1 && at(0, 350, 250, 450, 300) && [self writeInPlace] && !self.dirty);
    NSBitmapImageRep *saved =
        [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfURL:self.current]];
    NEED(shapeValue([saved colorAtX:400 y:275]) == 0 &&
         shapeValue([saved colorAtX:100 y:75]) == 0xffffff);
    // Escape during a drag puts the shape back.
    steps = canvas.past.count;
    [canvas mouseDown:event(NSEventTypeLeftMouseDown, 400, 275, 1, 0)];
    [canvas mouseDragged:event(NSEventTypeLeftMouseDragged, 200, 100, 1, 0)];
    NEED(self.dirty);
    [self undo:nil];
    press(27, 0);
    [canvas mouseUp:event(NSEventTypeLeftMouseUp, 200, 100, 1, 0)];
    NEED(!self.dirty && canvas.past.count == steps);
    [untouched writeToURL:self.current atomically:NO];
    [canvas reset];
    [self load:self.current];
    // Highlights are yellow without changing the color of other shapes.
    [self useTool:ArrowTool];
    [self useColor:0x2068de];
    [self useTool:HighlightTool];
    NEED(canvas.color == 0xffd82d && !self.sizes.enabled);
    drag(500, 50, 700, 120, 0);
    NEED(canvas.count == 1 && canvas.shapes[0].color == 0xffd82d);
    [self useTool:LineTool];
    NEED(canvas.color == 0x2068de && self.sizes.enabled);
    // Thickness applies to the selection, apart from the size of text.
    drag(500, 200, 700, 200, 0);
    NEED(canvas.shapes[1].size == 4);
    int letters = canvas.size;
    [self useSize:3];
    NEED(canvas.shapes[1].size == 14 && canvas.size == letters);
    [self useTool:ArrowTool];
    drag(60, 400, 300, 300, 0);
    NEED(canvas.shapes[2].size == 14);
    [self useSize:1];
    [self useTool:CircleTool];
    drag(60, 60, 200, 160, 0);
    // A pen stroke keeps its path and moves as a whole. A click alone leaves nothing.
    [self useTool:PenTool];
    click(450, 300, 1);
    NEED(canvas.count == 4);
    [canvas mouseDown:event(NSEventTypeLeftMouseDown, 400, 300, 1, 0)];
    for (int i = 0; i <= 20; i++)
        [canvas mouseDragged:event(NSEventTypeLeftMouseDragged, 400 + i * 10,
                                   300 + (i % 2 ? 40 : 0), 1, 0)];
    [canvas mouseUp:event(NSEventTypeLeftMouseUp, 600, 300, 1, 0)];
    NEED(canvas.count == 5 && at(4, 400, 300, 600, 300) &&
         canvas.paths[canvas.shapes[4].text].length >= 20 * sizeof(int[2]));
    [self useTool:SelectTool];
    click(700, 400, 1);
    drag(410, 340, 430, 400, 0);
    NEED(canvas.selected == 4 && at(4, 420, 360, 620, 360));
    // The canvas and the file agree for every kind of line, and after a crop.
    double (^difference)(int, int) = ^double(int w, int h) {
      NSBitmapImageRep *file = [NSBitmapImageRep imageRepWithData:self.png];
      CGImageRef preview = [canvas copyPreview];
      double total = file.pixelsWide == w && file.pixelsHigh == h ? 0 : 1e9;
      NSMutableData *a = [NSMutableData dataWithLength:w * h], *b = [a mutableCopy];
      for (int i = 0; i < 2; i++) {
          CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
          NSMutableData *full = [NSMutableData dataWithLength:w * h * 4];
          CGContextRef c = CGBitmapContextCreate(full.mutableBytes, w, h, 8, w * 4, srgb,
                                                 (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
          CGColorSpaceRelease(srgb);
          CGContextSetInterpolationQuality(c, kCGInterpolationHigh);
          CGContextDrawImage(c, CGRectMake(0, 0, w, h), i ? preview : file.CGImage);
          CGContextRelease(c);
          for (int k = 0; k < w * h; k++)
              ((unsigned char *)(i ? b : a).mutableBytes)[k] = ((unsigned char *)full.bytes)[k * 4];
      }
      CGImageRelease(preview);
      NSUInteger ink = 0;
      for (int k = 0; k < w * h; k++) {
          int x = ((unsigned char *)a.bytes)[k], y = ((unsigned char *)b.bytes)[k];
          total += abs(x - y);
          ink += x < 200;
      }
      // Compared with the amount drawn, or a mostly white picture would hide a missing shape.
      return total / 255 / MAX(1, ink);
    };
    double whole = difference(800, 480);
    [self useTool:CropTool];
    drag(300, 200, 301, 201, 0);
    steps = canvas.past.count;
    NEED(canvas.count == 5);
    drag(380, 40, 719, 439, 0);
    NEED(canvas.past.count == steps + 1 && NSEqualRects(NSIntegralRect(canvas.crop), canvas.crop));
    int wide = canvas.crop.size.width, high = canvas.crop.size.height;
    NEED(abs(wide - 340) <= 2 && abs(high - 400) <= 2 && canvas.selected == -1);
    double cropped = difference(wide, high);
    printf("Lines: file and canvas differ by %.2f of the ink, %.2f cropped\n", whole, cropped);
    NEED(whole < .1 && cropped < .1);
    // Shapes still land under the pointer, and a second crop goes further in.
    [self useTool:BoxTool];
    drag(450, 150, 550, 250, 0);
    NEED(at((NSUInteger)canvas.count - 1, 450, 150, 550, 250));
    [self useTool:CropTool];
    drag(440, 140, 560, 260, 0);
    NEED(abs((int)canvas.crop.size.width - 121) <= 2 && canvas.crop.origin.x >= 438);
    [self undo:nil];
    NEED(canvas.crop.size.width == wide);
    [canvas resetCrop:nil];
    NEED(canvas.crop.size.width == 800);
    [self undo:nil];
    // Undoing a change of order never leaves the crop itself selected, where Delete would reach it.
    [canvas select:0];
    [canvas bringToFront:nil];
    [canvas cropTo:(Shape){CropTool, 380, 40, 719, 439}];
    [canvas sendToBack:nil];
    [canvas select:0];
    [canvas bringToFront:nil];
    [self undo:nil];
    for (NSInteger i = canvas.count - 1; i >= 0; i--) {
        [canvas select:i];
        if (canvas.shapes[i].kind == CropTool)
            continue;
        [canvas bringToFront:nil];
        [self undo:nil];
        NEED(canvas.selected < 0 || canvas.shapes[canvas.selected].kind != CropTool);
    }
    wide = canvas.crop.size.width, high = canvas.crop.size.height;
    // Saving writes the cropped picture, and Undo can still bring the rest back.
    NEED([self writeInPlace]);
    saved = [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfURL:self.current]];
    NEED(saved.pixelsWide == wide && saved.pixelsHigh == high);
    while (canvas.past.count)
        [self undo:nil];
    NEED(self.dirty && [self writeInPlace]);
    saved = [NSBitmapImageRep imageRepWithData:[NSData dataWithContentsOfURL:self.current]];
    NEED(saved.pixelsWide == 800 && saved.pixelsHigh == 480);
    [untouched writeToURL:self.current atomically:NO];
    [canvas reset];
    self.saved = nil;
    [self useTool:ArrowTool];
    [self useColor:palette[0].color];
    [self useSize:1];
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
    [self.canvas reset];
    self.saved = nil;
    [self openFile:@"0.png"];
    NSURL *file = self.current;
    CaptureMarker m;
    Shape box = {BoxTool, 20, 20, 60, 45, palette[0].color, 4};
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
    [self.canvas add:box];
    CHECK(self.dirty);
    [self save:nil];
    CHECK(!self.dirty && self.files.count == 6 && [self.current isEqual:file] && edited());
    CHECK(readCapture(file, &m) && m.pinned);
    CHECK([self resolveEdits] && !asked);
    [self undo:nil];
    CHECK(self.dirty && [self writeInPlace] && !edited());
    // Cancel stays, Don't Save leaves the file alone, Save writes it.
    [self.canvas add:box];
    CHECK(![self resolveEdits] && asked == 1);
    answer = NSAlertThirdButtonReturn;
    CHECK([self resolveEdits] && !edited());
    answer = NSAlertFirstButtonReturn;
    CHECK([self resolveEdits] && edited());
    // Never overwrite a file that changed underneath, but still allow a copy.
    [self.canvas add:box];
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
