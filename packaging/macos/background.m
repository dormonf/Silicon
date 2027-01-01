// Standard and Retina artwork for the Finder disk image. Finder supplies both icons and labels.
#import <Cocoa/Cocoa.h>

static NSColor *rgb(unsigned c) {
    return [NSColor colorWithSRGBRed:(c >> 16) / 255.
                               green:((c >> 8) & 255) / 255.
                                blue:(c & 255) / 255.
                               alpha:1];
}
static void center(NSString *text, CGFloat y, CGFloat size, CGFloat weight, NSColor *ink) {
    NSDictionary *style = @{
        NSFontAttributeName : [NSFont systemFontOfSize:size weight:weight],
        NSForegroundColorAttributeName : ink
    };
    [text drawAtPoint:NSMakePoint(round(320 - [text sizeWithAttributes:style].width / 2), y)
        withAttributes:style];
}
static void artwork(void) {
    NSGradient *wash = [[NSGradient alloc] initWithStartingColor:rgb(0xfff1e4)
                                                     endingColor:rgb(0xf8f9fb)];
    [wash drawInRect:NSMakeRect(0, 0, 640, 390) angle:70];
    // Crop marks echo Silicon's app icon.
    for (int x = 0; x < 2; x++)
        for (int y = 0; y < 2; y++) {
            NSPoint p = NSMakePoint(x ? 614 : 26, y ? 364 : 26);
            NSBezierPath *corner = [NSBezierPath bezierPath];
            [corner moveToPoint:NSMakePoint(p.x, p.y + (y ? -15 : 15))];
            [corner lineToPoint:p];
            [corner lineToPoint:NSMakePoint(p.x + (x ? -15 : 15), p.y)];
            corner.lineWidth = 2;
            [rgb(0xff640d) setStroke];
            [corner stroke];
        }
    center(@"Install Silicon", 298, 32, NSFontWeightBold, rgb(0x181b20));
    center(@"Drag Silicon to Applications", 264, 17, NSFontWeightMedium, rgb(0x555964));
    NSBezierPath *arrow = [NSBezierPath bezierPath];
    [arrow moveToPoint:NSMakePoint(285, 181)];
    [arrow lineToPoint:NSMakePoint(354, 181)];
    [arrow moveToPoint:NSMakePoint(339, 196)];
    [arrow lineToPoint:NSMakePoint(354, 181)];
    [arrow lineToPoint:NSMakePoint(339, 166)];
    arrow.lineWidth = 5;
    arrow.lineCapStyle = NSLineCapStyleRound;
    arrow.lineJoinStyle = NSLineJoinStyleRound;
    [rgb(0xf46113) setStroke];
    [arrow stroke];
    center(@"Open Silicon from Applications and look for the camera in your menu bar.", 41, 14,
           NSFontWeightRegular, rgb(0x555964));
}
int main(int argc, const char **argv) {
    if (argc != 2)
        return 1;
    @autoreleasepool {
        for (int scale = 1; scale <= 2; scale++) {
            NSBitmapImageRep *image =
                [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                        pixelsWide:640 * scale
                                                        pixelsHigh:390 * scale
                                                     bitsPerSample:8
                                                   samplesPerPixel:4
                                                          hasAlpha:YES
                                                          isPlanar:NO
                                                    colorSpaceName:NSDeviceRGBColorSpace
                                                       bytesPerRow:0
                                                      bitsPerPixel:32];
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext =
                [NSGraphicsContext graphicsContextWithBitmapImageRep:image];
            CGContextScaleCTM(NSGraphicsContext.currentContext.CGContext, scale, scale);
            artwork();
            [NSGraphicsContext restoreGraphicsState];
            NSString *out = [[NSString stringWithUTF8String:argv[1]]
                stringByAppendingPathComponent:scale == 1 ? @"background.png"
                                                          : @"background@2x.png"];
            if (![[image representationUsingType:NSBitmapImageFileTypePNG
                                      properties:@{}] writeToFile:out atomically:YES])
                return 1;
        }
    }
    return 0;
}
