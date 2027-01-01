// Silicon's own region selector. Created for each capture and released afterwards.
#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>

// Core Graphics measures from the top of the main display. Each view is flipped to match.
static inline CGRect globalRect(NSRect selection, NSRect screen, CGFloat mainHeight) {
    return CGRectMake(screen.origin.x + selection.origin.x,
                      mainHeight - NSMaxY(screen) + selection.origin.y, selection.size.width,
                      selection.size.height);
}
// Whole points, kept inside the display where the drag began.
static inline NSRect dragRect(NSPoint a, NSPoint b, NSRect bounds) {
    CGFloat x = floor(MIN(a.x, b.x)), y = floor(MIN(a.y, b.y));
    return NSIntersectionRect(
        NSMakeRect(x, y, ceil(MAX(a.x, b.x)) - x, ceil(MAX(a.y, b.y)) - y), bounds);
}
static inline NSColor *siliconOrange(void) {
    return [NSColor colorWithSRGBRed:1 green:100 / 255. blue:13 / 255. alpha:1];
}

// Borderless windows refuse keyboard focus by default. Escape needs it.
@interface RegionWindow : NSPanel
@end
@implementation RegionWindow
- (BOOL)canBecomeKeyWindow {
    return YES;
}
@end

@interface RegionView : NSView
@property NSPoint start;
@property NSRect selection;
@property BOOL dragging;
@property CAShapeLayer *shade, *border, *corners, *guides;
@property CATextLayer *size;
@property CALayer *badge;
@property(copy) void (^finish)(RegionView *, NSRect);
@property(copy) void (^focus)(RegionView *);
@end
@implementation RegionView
- (instancetype)initWithFrame:(NSRect)frame {
    if (!(self = [super initWithFrame:frame]))
        return nil;
    self.wantsLayer = YES;
    self.accessibilityLabel = @"Select a region to capture. Press Escape to cancel.";
    CAShapeLayer * (^shape)(NSColor *, NSColor *, CGFloat) =
        ^CAShapeLayer *(NSColor *fill, NSColor *stroke, CGFloat width) {
          CAShapeLayer *l = [CAShapeLayer layer];
          l.fillColor = fill.CGColor;
          l.strokeColor = stroke.CGColor;
          l.lineWidth = width;
          [self.layer addSublayer:l];
          return l;
        };
    self.shade = shape([NSColor colorWithWhite:0 alpha:.38], nil, 0);
    self.shade.fillRule = kCAFillRuleEvenOdd;
    self.guides = shape(nil, [siliconOrange() colorWithAlphaComponent:.75], 1);
    self.border = shape(nil, siliconOrange(), 1.5);
    self.corners = shape(nil, siliconOrange(), 5);
    self.corners.lineCap = kCALineCapRound;
    self.corners.lineJoin = kCALineJoinRound;
    self.badge = [CALayer layer];
    self.badge.backgroundColor = siliconOrange().CGColor;
    self.badge.cornerRadius = 6;
    self.badge.hidden = YES;
    [self.layer addSublayer:self.badge];
    self.size = [CATextLayer layer];
    self.size.font = (__bridge CFTypeRef)[NSFont monospacedDigitSystemFontOfSize:12
                                                                          weight:NSFontWeightSemibold];
    self.size.fontSize = 12;
    self.size.alignmentMode = kCAAlignmentCenter;
    self.size.foregroundColor = NSColor.blackColor.CGColor;
    [self.badge addSublayer:self.size];
    [self addTrackingArea:[[NSTrackingArea alloc]
                              initWithRect:NSZeroRect
                                   options:NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited |
                                           NSTrackingCursorUpdate | NSTrackingActiveAlways |
                                           NSTrackingInVisibleRect
                                     owner:self
                                  userInfo:nil]];
    [self draw:NSMakePoint(-1, -1)];
    return self;
}
- (BOOL)isFlipped {
    return YES;
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
// A ring around an open cross, unlike the thin system crosshair.
+ (NSCursor *)cursor {
    static NSCursor *cursor;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      NSImage *image = [NSImage
           imageWithSize:NSMakeSize(32, 32)
                 flipped:NO
          drawingHandler:^BOOL(NSRect r) {
            NSBezierPath *p = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(8, 8, 16, 16)];
            for (int i = 0; i < 4; i++) {
                CGFloat c = cos(i * M_PI_2), s = sin(i * M_PI_2);
                [p moveToPoint:NSMakePoint(16 + 5 * c, 16 + 5 * s)];
                [p lineToPoint:NSMakePoint(16 + 13 * c, 16 + 13 * s)];
            }
            p.lineWidth = 4;
            [NSColor.whiteColor setStroke];
            [p stroke];
            p.lineWidth = 2;
            [siliconOrange() setStroke];
            [p stroke];
            return YES;
          }];
      cursor = [[NSCursor alloc] initWithImage:image hotSpot:NSMakePoint(16, 16)];
    });
    return cursor;
}
- (void)cursorUpdate:(NSEvent *)event {
    [RegionView.cursor set];
}
- (void)resetCursorRects {
    [self addCursorRect:self.bounds cursor:RegionView.cursor];
}
- (void)draw:(NSPoint)pointer {
    NSRect r = self.selection;
    BOOL chosen = self.dragging && !NSIsEmptyRect(r);
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    CGMutablePathRef shade = CGPathCreateMutable(), corners = CGPathCreateMutable(),
                     guides = CGPathCreateMutable();
    CGPathAddRect(shade, NULL, self.bounds);
    if (chosen) {
        CGPathAddRect(shade, NULL, r);
        CGFloat arm = MIN(16, MIN(NSWidth(r), NSHeight(r)) / 3);
        for (int i = 0; i < 4; i++) {
            CGFloat x = i & 1 ? NSMaxX(r) : NSMinX(r), y = i & 2 ? NSMaxY(r) : NSMinY(r);
            CGPathMoveToPoint(corners, NULL, x + (i & 1 ? -arm : arm), y);
            CGPathAddLineToPoint(corners, NULL, x, y);
            CGPathAddLineToPoint(corners, NULL, x, y + (i & 2 ? -arm : arm));
        }
    } else if (NSPointInRect(pointer, self.bounds)) {
        CGPathMoveToPoint(guides, NULL, 0, pointer.y);
        CGPathAddLineToPoint(guides, NULL, NSMaxX(self.bounds), pointer.y);
        CGPathMoveToPoint(guides, NULL, pointer.x, 0);
        CGPathAddLineToPoint(guides, NULL, pointer.x, NSMaxY(self.bounds));
    }
    self.shade.path = shade;
    self.corners.path = corners;
    self.guides.path = guides;
    CGPathRelease(shade);
    CGPathRelease(corners);
    CGPathRelease(guides);
    CGPathRef border = chosen ? CGPathCreateWithRect(r, NULL) : NULL;
    self.border.path = border;
    CGPathRelease(border);
    self.badge.hidden = !chosen;
    if (chosen) {
        CGFloat scale = self.window.backingScaleFactor ?: 1;
        self.size.contentsScale = scale;
        NSString *text = [NSString
            stringWithFormat:@"%.0f × %.0f", NSWidth(r) * scale, NSHeight(r) * scale];
        self.size.string = text;
        CGFloat width = 18 + 7.6 * text.length;
        // Below the selection, or inside it at the bottom of the display.
        CGFloat y = NSMaxY(r) + 10;
        if (y + 22 > NSMaxY(self.bounds))
            y = NSMaxY(r) - 32;
        CGFloat x = MAX(4, MIN(NSMidX(r) - width / 2, NSMaxX(self.bounds) - width - 4));
        self.badge.frame = CGRectMake(round(x), round(y), width, 22);
        self.size.frame = CGRectMake(0, 3, width, 17);
    }
    [CATransaction commit];
}
- (NSPoint)locate:(NSEvent *)event {
    return [self convertPoint:event.locationInWindow fromView:nil];
}
- (void)mouseEntered:(NSEvent *)event {
    self.focus(self);
}
- (void)mouseExited:(NSEvent *)event {
    if (!self.dragging)
        [self draw:NSMakePoint(-1, -1)];
}
- (void)mouseMoved:(NSEvent *)event {
    [RegionView.cursor set];
    [self draw:[self locate:event]];
}
- (void)mouseDown:(NSEvent *)event {
    self.start = [self locate:event];
    self.selection = NSZeroRect;
    self.dragging = YES;
}
- (void)mouseDragged:(NSEvent *)event {
    if (!self.dragging)
        return;
    self.selection = dragRect(self.start, [self locate:event], self.bounds);
    [self draw:[self locate:event]];
}
- (void)mouseUp:(NSEvent *)event {
    if (!self.dragging)
        return;
    [self mouseDragged:event];
    NSRect r = self.selection;
    self.dragging = NO;
    // A stray click is not a region. Keep waiting for a drag.
    if (NSWidth(r) < 4 || NSHeight(r) < 4)
        [self draw:[self locate:event]];
    else
        self.finish(self, r);
}
- (void)rightMouseDown:(NSEvent *)event {
    self.finish(self, NSZeroRect);
}
- (void)keyDown:(NSEvent *)event {
    if (event.keyCode == 53)
        self.finish(self, NSZeroRect);
}
- (void)cancelOperation:(id)sender {
    self.finish(self, NSZeroRect);
}
@end

// Calls back once with a rectangle for screencapture, or CGRectNull when canceled.
@interface RegionPicker : NSObject
@property NSArray<RegionWindow *> *windows;
@property(copy) void (^done)(CGRect);
@property id screens;
@end
@implementation RegionPicker
- (void)beginOn:(NSArray<NSScreen *> *)screens done:(void (^)(CGRect))done {
    self.done = done;
    CGFloat mainHeight = NSHeight(screens.firstObject.frame);
    NSMutableArray *windows = [NSMutableArray array];
    __weak RegionPicker *weak = self;
    for (NSScreen *screen in screens) {
        NSRect frame = screen.frame;
        RegionWindow *w = [[RegionWindow alloc]
            initWithContentRect:frame
                      styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                        backing:NSBackingStoreBuffered
                          defer:NO];
        w.releasedWhenClosed = NO;
        w.opaque = NO;
        w.hasShadow = NO;
        w.backgroundColor = NSColor.clearColor;
        w.level = NSScreenSaverWindowLevel;
        w.hidesOnDeactivate = NO;
        w.acceptsMouseMovedEvents = YES;
        w.animationBehavior = NSWindowAnimationBehaviorNone;
        w.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                               NSWindowCollectionBehaviorFullScreenAuxiliary |
                               NSWindowCollectionBehaviorStationary;
        RegionView *view =
            [[RegionView alloc] initWithFrame:NSMakeRect(0, 0, NSWidth(frame), NSHeight(frame))];
        view.finish = ^(RegionView *v, NSRect r) {
          [weak end:NSIsEmptyRect(r) ? CGRectNull : globalRect(r, frame, mainHeight)];
        };
        view.focus = ^(RegionView *v) {
          for (RegionWindow *other in weak.windows)
              if (((RegionView *)other.contentView).dragging)
                  return;
          [v.window makeKeyWindow];
        };
        w.contentView = view;
        [w setFrame:frame display:NO];
        [windows addObject:w];
    }
    self.windows = windows;
    // Displays that change mid-selection would make the rectangle wrong.
    self.screens = [NSNotificationCenter.defaultCenter
        addObserverForName:NSApplicationDidChangeScreenParametersNotification
                    object:nil
                     queue:NSOperationQueue.mainQueue
                usingBlock:^(NSNotification *note) {
                  [weak end:CGRectNull];
                }];
    [self present];
}
- (void)present {
    NSPoint mouse = NSEvent.mouseLocation;
    for (RegionWindow *w in self.windows) {
        [w orderFrontRegardless];
        if (NSMouseInRect(mouse, w.frame, NO)) {
            [w makeKeyWindow];
            [w makeFirstResponder:w.contentView];
            [(RegionView *)w.contentView
                draw:[w.contentView convertPoint:[w convertPointFromScreen:mouse] fromView:nil]];
            [RegionView.cursor set];
        }
    }
}
- (void)cancel {
    [self end:CGRectNull];
}
- (void)end:(CGRect)rect {
    if (!self.done)
        return;
    void (^done)(CGRect) = self.done;
    self.done = nil;
    [NSNotificationCenter.defaultCenter removeObserver:self.screens];
    NSMutableSet *numbers = [NSMutableSet set];
    for (RegionWindow *w in self.windows) {
        [numbers addObject:@(w.windowNumber)];
        [w orderOut:nil];
        [w close];
    }
    self.windows = nil;
    [NSCursor.arrowCursor set];
    [CATransaction flush];
    if (CGRectIsNull(rect))
        done(rect);
    else
        [self waitUntilGone:numbers attempts:50 then:^{
          done(rect);
        }];
}
// Capture only after the window server has removed the overlay, plus time to draw without it.
- (void)waitUntilGone:(NSSet *)numbers attempts:(int)attempts then:(void (^)(void))then {
    NSArray *visible = CFBridgingRelease(
        CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
    BOOL gone = YES;
    for (NSDictionary *info in visible)
        gone &= ![numbers containsObject:info[(id)kCGWindowNumber]];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (gone ? 50 : 10) * NSEC_PER_MSEC),
                   dispatch_get_main_queue(), ^{
                     if (gone || attempts <= 0)
                         then();
                     else
                         [self waitUntilGone:numbers attempts:attempts - 1 then:then];
                   });
}
@end

// A small picture of each style, used in the welcome guide and Settings.
static inline NSImage *stylePreview(BOOL silicon) {
    return [NSImage
         imageWithSize:NSMakeSize(148, 76)
               flipped:NO
        drawingHandler:^BOOL(NSRect bounds) {
          [[NSBezierPath bezierPathWithRoundedRect:bounds xRadius:6 yRadius:6] addClip];
          [[[NSGradient alloc]
              initWithStartingColor:[NSColor colorWithSRGBRed:.36 green:.5 blue:.72 alpha:1]
                        endingColor:[NSColor colorWithSRGBRed:.62 green:.72 blue:.86 alpha:1]]
              drawInRect:bounds
                   angle:60];
          NSRect r = NSMakeRect(34, 20, 80, 40);
          NSBezierPath *outside = [NSBezierPath bezierPathWithRect:bounds];
          [outside appendBezierPathWithRect:r];
          outside.windingRule = NSWindingRuleEvenOdd;
          if (!silicon) {
              [[NSColor colorWithWhite:.5 alpha:.35] setFill];
              [NSBezierPath fillRect:r];
              [[NSColor colorWithWhite:1 alpha:.9] setStroke];
              [NSBezierPath strokeRect:NSInsetRect(r, .5, .5)];
              NSBezierPath *cross = [NSBezierPath bezierPath];
              [cross moveToPoint:NSMakePoint(106, 20)];
              [cross lineToPoint:NSMakePoint(122, 20)];
              [cross moveToPoint:NSMakePoint(114, 12)];
              [cross lineToPoint:NSMakePoint(114, 28)];
              [NSColor.blackColor setStroke];
              [cross stroke];
              return YES;
          }
          [[NSColor colorWithWhite:0 alpha:.5] setFill];
          [outside fill];
          [siliconOrange() setStroke];
          [NSBezierPath strokeRect:r];
          NSBezierPath *corners = [NSBezierPath bezierPath];
          for (int i = 0; i < 4; i++) {
              CGFloat x = i & 1 ? NSMaxX(r) : NSMinX(r), y = i & 2 ? NSMaxY(r) : NSMinY(r);
              [corners moveToPoint:NSMakePoint(x + (i & 1 ? -9 : 9), y)];
              [corners lineToPoint:NSMakePoint(x, y)];
              [corners lineToPoint:NSMakePoint(x, y + (i & 2 ? -9 : 9))];
          }
          corners.lineWidth = 3;
          [corners stroke];
          [siliconOrange() setFill];
          [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(49, 4, 50, 12)
                                           xRadius:3
                                           yRadius:3] fill];
          [@"160 × 80" drawAtPoint:NSMakePoint(56, 4.5)
                    withAttributes:@{
                        NSFontAttributeName : [NSFont systemFontOfSize:8
                                                                weight:NSFontWeightSemibold],
                        NSForegroundColorAttributeName : NSColor.blackColor
                    }];
          return YES;
        }];
}
@interface StyleCard : NSButton
@end
@implementation StyleCard
- (BOOL)allowsVibrancy {
    return NO;
}
- (void)setState:(NSControlStateValue)state {
    [super setState:state];
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)dirty {
    BOOL on = self.state == NSControlStateValueOn;
    NSRect picture = NSMakeRect(3, self.isFlipped ? 3 : 23, 148, 76);
    [self.image drawInRect:picture
                  fromRect:NSZeroRect
                 operation:NSCompositingOperationSourceOver
                  fraction:1
            respectFlipped:YES
                     hints:nil];
    if (on) {
        NSBezierPath *ring = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(picture, -1.5, -1.5)
                                                             xRadius:7.5
                                                             yRadius:7.5];
        ring.lineWidth = 3;
        [NSColor.controlAccentColor setStroke];
        [ring stroke];
    }
    NSDictionary *style = @{
        NSFontAttributeName : [NSFont systemFontOfSize:13
                                                weight:on ? NSFontWeightSemibold
                                                          : NSFontWeightRegular],
        NSForegroundColorAttributeName : NSColor.labelColor
    };
    NSSize size = [self.title sizeWithAttributes:style];
    [self.title drawAtPoint:NSMakePoint(round(77 - size.width / 2), self.isFlipped ? 83 : 1)
             withAttributes:style];
}
@end
