#import "library.h"

// A nonactivating panel must track the pointer even while another app has focus.
static void trackHover(NSView *view) {
    NSTrackingAreaOptions options = NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways |
                                    NSTrackingInVisibleRect | NSTrackingEnabledDuringMouseDrag;
    [view addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
                                                       options:options
                                                         owner:view
                                                      userInfo:nil]];
}

@interface PanelAction : NSButton
@property BOOL hovered;
@property(copy) NSString *shortcut;
@property NSColor *normalTint;
@end
@implementation PanelAction
- (BOOL)allowsVibrancy {
    return NO;
}
- (void)mouseEntered:(NSEvent *)event {
    self.hovered = YES;
    self.contentTintColor = NSColor.selectedMenuItemTextColor;
    self.needsDisplay = YES;
}
- (void)mouseExited:(NSEvent *)event {
    self.hovered = NO;
    self.contentTintColor = self.normalTint;
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)dirty {
    if (self.hovered) {
        [NSColor.controlAccentColor setFill];
        [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:8 yRadius:8] fill];
    }
    [self.cell drawInteriorWithFrame:NSInsetRect(self.bounds, 9, 0) inView:self];
    if (self.shortcut) {
        NSDictionary *style = @{
            NSFontAttributeName : [NSFont systemFontOfSize:13],
            NSForegroundColorAttributeName : self.hovered ? NSColor.selectedMenuItemTextColor
                                                          : NSColor.secondaryLabelColor
        };
        NSSize size = [self.shortcut sizeWithAttributes:style];
        [self.shortcut drawAtPoint:NSMakePoint(NSWidth(self.bounds) - size.width - 11,
                                               floor((NSHeight(self.bounds) - size.height) / 2))
                    withAttributes:style];
    }
}
@end

// Keep the picker out of NSMenu's modal tracking loop so global shortcuts still arrive.
@interface RecentTile : NSImageView <NSDraggingSource>
@property NSURL *file;
@property(copy) void (^edit)(NSURL *);
@property(copy) void (^finishDrag)(void);
@property NSPoint down;
@property BOOL dragging, hovered, picked;
@end
@implementation RecentTile
- (void)mouseEntered:(NSEvent *)event {
    self.hovered = YES;
    self.needsDisplay = YES;
}
- (void)mouseExited:(NSEvent *)event {
    self.hovered = NO;
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)dirty {
    [super drawRect:dirty];
    if (self.picked) {
        [[NSColor.controlAccentColor colorWithAlphaComponent:.3] setFill];
        NSRectFillUsingOperation(self.bounds, NSCompositingOperationSourceOver);
    }
    if (self.hovered || self.picked) {
        NSBezierPath *ring =
            [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds, 1.5, 1.5)
                                            xRadius:5.5
                                            yRadius:5.5];
        ring.lineWidth = 3;
        [NSColor.controlAccentColor setStroke];
        [ring stroke];
    }
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
- (void)resetCursorRects {
    [self addCursorRect:self.bounds cursor:NSCursor.openHandCursor];
}
- (void)mouseDown:(NSEvent *)event {
    self.down = event.locationInWindow;
    if (event.modifierFlags & NSEventModifierFlagCommand) {
        self.picked = !self.picked;
        self.accessibilitySelected = self.picked;
        self.needsDisplay = YES;
    } else if (event.clickCount == 2)
        self.edit(self.file);
}
- (NSDraggingItem *)dragItem {
    if (!self.image || ![NSFileManager.defaultManager isReadableFileAtPath:self.file.path])
        return nil;
    NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:self.file];
    [item setDraggingFrame:self.bounds contents:self.image];
    return item;
}
// Command-click picks several shots. Dragging a picked one brings the others along.
- (NSArray<NSDraggingItem *> *)dragItems {
    NSMutableArray *items = [NSMutableArray array];
    for (RecentTile *tile in self.picked ? self.superview.subviews : @[ self ]) {
        if (![tile isKindOfClass:RecentTile.class] || (self.picked && !tile.picked))
            continue;
        NSDraggingItem *item = [tile dragItem];
        if (!item)
            continue;
        item.draggingFrame = [self convertRect:tile.bounds fromView:tile];
        [items addObject:item];
    }
    return items;
}
- (void)mouseDragged:(NSEvent *)event {
    NSPoint p = event.locationInWindow;
    if (self.dragging || hypot(p.x - self.down.x, p.y - self.down.y) < 4)
        return;
    NSArray *items = [self dragItems];
    if (!items.count)
        return;
    self.dragging = YES;
    [self beginDraggingSessionWithItems:items event:event source:self];
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return NSDragOperationCopy;
}
- (void)draggingSession:(NSDraggingSession *)session
           endedAtPoint:(NSPoint)point
              operation:(NSDragOperation)op {
    self.dragging = NO;
    if (op != NSDragOperationNone)
        self.finishDrag();
}
@end

@interface PanelHint : NSTextField
@end
@implementation PanelHint
- (BOOL)allowsVibrancy {
    return NO;
}
@end

static NSTextField *caption(NSView *parent, NSString *title, NSRect frame, CGFloat size,
                            BOOL bold) {
    NSTextField *label = [PanelHint labelWithString:title];
    label.frame = frame;
    label.font = [NSFont systemFontOfSize:size
                                   weight:bold ? NSFontWeightSemibold : NSFontWeightRegular];
    label.textColor = bold ? NSColor.labelColor : NSColor.secondaryLabelColor;
    label.lineBreakMode = NSLineBreakByTruncatingMiddle;
    [parent addSubview:label];
    return label;
}
static NSButton *actionButton(NSView *parent, NSString *title, NSRect frame, id target,
                              SEL action) {
    NSButton *button = [NSButton buttonWithTitle:title target:target action:action];
    button.frame = frame;
    [parent addSubview:button];
    return button;
}
static NSButton *rowButton(NSView *parent, NSString *title, NSString *symbol, NSRect frame,
                           id target, SEL action) {
    NSButton *button = actionButton(parent, title, frame, target, action);
    button.bordered = NO;
    button.alignment = NSTextAlignmentLeft;
    button.font = [NSFont systemFontOfSize:14 weight:NSFontWeightMedium];
    button.image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil];
    button.imagePosition = NSImageLeft;
    button.contentTintColor = NSColor.labelColor;
    return button;
}

static PanelAction *panelAction(NSView *parent, NSString *title, NSString *symbol, NSRect frame,
                                id target, SEL action) {
    PanelAction *button = [[PanelAction alloc] initWithFrame:frame];
    button.title = title;
    button.target = target;
    button.action = action;
    button.bordered = NO;
    button.normalTint = symbol ? NSColor.labelColor : NSColor.secondaryLabelColor;
    button.contentTintColor = button.normalTint;
    button.font = [NSFont systemFontOfSize:symbol ? 14 : 13 weight:NSFontWeightMedium];
    if (symbol) {
        button.alignment = NSTextAlignmentLeft;
        button.image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil];
        button.imagePosition = NSImageLeft;
    }
    trackHover(button);
    [parent addSubview:button];
    return button;
}
