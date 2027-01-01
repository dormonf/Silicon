#import "library.h"

// Keep the picker out of NSMenu's modal tracking loop so global shortcuts still arrive.
@interface RecentTile : NSImageView <NSDraggingSource>
@property NSURL *file;
@property(copy) void (^edit)(NSURL *);
@property(copy) void (^finishDrag)(void);
@property NSPoint down;
@property BOOL dragging;
@end
@implementation RecentTile
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
- (void)resetCursorRects {
    [self addCursorRect:self.bounds cursor:NSCursor.openHandCursor];
}
- (void)mouseDown:(NSEvent *)event {
    self.down = event.locationInWindow;
    if (event.clickCount == 2)
        self.edit(self.file);
}
- (NSDraggingItem *)dragItem {
    if (!self.image || ![NSFileManager.defaultManager isReadableFileAtPath:self.file.path])
        return nil;
    NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:self.file];
    [item setDraggingFrame:self.bounds contents:self.image];
    return item;
}
- (void)mouseDragged:(NSEvent *)event {
    NSPoint p = event.locationInWindow;
    if (self.dragging || hypot(p.x - self.down.x, p.y - self.down.y) < 4)
        return;
    NSDraggingItem *item = [self dragItem];
    if (!item)
        return;
    self.dragging = YES;
    [self beginDraggingSessionWithItems:@[ item ] event:event source:self];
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

static NSTextField *caption(NSView *parent, NSString *title, NSRect frame, CGFloat size,
                            BOOL bold) {
    NSTextField *label = [NSTextField labelWithString:title];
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
