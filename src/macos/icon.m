// Render the vector design from Icon.ps1 at each native Mac resolution.
#import <Cocoa/Cocoa.h>

static void polygon(CGContextRef ctx, const CGFloat *coords, size_t count) {
    CGContextMoveToPoint(ctx, coords[0], coords[1]);
    for (size_t i = 2; i < count; i += 2)
        CGContextAddLineToPoint(ctx, coords[i], coords[i + 1]);
    CGContextClosePath(ctx);
    CGContextFillPath(ctx);
}

static NSData *render(NSInteger size) {
    NSBitmapImageRep *bitmap =
        [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                pixelsWide:size
                                                pixelsHigh:size
                                             bitsPerSample:8
                                           samplesPerPixel:4
                                                  hasAlpha:YES
                                                  isPlanar:NO
                                            colorSpaceName:NSDeviceRGBColorSpace
                                               bytesPerRow:0
                                              bitsPerPixel:32];
    NSGraphicsContext *graphics = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    CGContextRef ctx = graphics.CGContext;
    CGContextTranslateCTM(ctx, 0, size);
    CGContextScaleCTM(ctx, size / 64., -size / 64.);
    CGContextSetRGBFillColor(ctx, 24. / 255, 27. / 255, 32. / 255, 1);
    polygon(ctx, (CGFloat[]){10, 1, 55, 1, 63, 9, 63, 54, 54, 63, 9, 63, 1, 55, 1, 10}, 16);
    CGContextSetRGBFillColor(ctx, 1, 1, 1, 1);
    polygon(ctx, (CGFloat[]){10, 14, 14, 10, 33, 10, 29, 18, 18, 18, 18, 30, 10, 30}, 14);
    polygon(ctx, (CGFloat[]){54, 50, 50, 54, 31, 54, 35, 46, 46, 46, 46, 34, 54, 34}, 14);
    CGContextSetRGBFillColor(ctx, 1, 100. / 255, 13. / 255, 1);
    polygon(ctx, (CGFloat[]){36, 10, 49, 10, 28, 54, 15, 54}, 8);
    if (size >= 40)
        polygon(ctx, (CGFloat[]){52, 10, 55, 10, 47, 27, 44, 27}, 8);
    return [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
}

int main(int argc, const char **argv) {
    if (argc != 2)
        return 1;
    @autoreleasepool {
        NSString *folder = [NSString stringWithUTF8String:argv[1]];
        for (NSNumber *n in @[ @16, @32, @128, @256, @512 ]) {
            for (int scale = 1; scale <= 2; scale++) {
                NSString *name = [NSString
                    stringWithFormat:@"icon_%@x%@%@.png", n, n, scale == 2 ? @"@2x" : @""];
                if (![render(n.integerValue * scale)
                        writeToFile:[folder stringByAppendingPathComponent:name]
                         atomically:YES])
                    return 1;
            }
        }
    }
    return 0;
}
