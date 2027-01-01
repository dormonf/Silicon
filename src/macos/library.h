#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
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
    CGImageRef image = CGImageSourceCreateThumbnailAtIndex(
        src, CGImageSourceGetPrimaryImageIndex(src), (__bridge CFDictionaryRef)options);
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
      cache.totalCostLimit = 12 << 20;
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
static BOOL supportedImage(NSURL *url) {
    return [@[ @"png", @"jpg", @"jpeg", @"heic" ] containsObject:url.pathExtension.lowercaseString];
}
static NSArray<NSURL *> *libraryFiles(NSURL *folder, NSError **error) {
    NSArray *contents = [NSFileManager.defaultManager
          contentsOfDirectoryAtURL:folder
        includingPropertiesForKeys:@[
            NSURLContentModificationDateKey, NSURLIsRegularFileKey, NSURLIsSymbolicLinkKey
        ]
                           options:NSDirectoryEnumerationSkipsHiddenFiles
                             error:error];
    NSMutableArray *files = [NSMutableArray array];
    for (NSURL *url in contents) {
        if (!supportedImage(url))
            continue;
        NSNumber *file = nil, *link = nil;
        [url getResourceValue:&file forKey:NSURLIsRegularFileKey error:nil];
        [url getResourceValue:&link forKey:NSURLIsSymbolicLinkKey error:nil];
        if (file.boolValue && !link.boolValue)
            [files addObject:url];
    }
    return [files sortedArrayUsingComparator:^NSComparisonResult(NSURL *a, NSURL *b) {
      NSDate *x = nil, *y = nil;
      [a getResourceValue:&x forKey:NSURLContentModificationDateKey error:nil];
      [b getResourceValue:&y forKey:NSURLContentModificationDateKey error:nil];
      NSComparisonResult order = [(y ?: NSDate.distantPast) compare:(x ?: NSDate.distantPast)];
      return order == NSOrderedSame ? [a.lastPathComponent compare:b.lastPathComponent] : order;
    }];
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
@end
@implementation LibraryTable
- (void)keyDown:(NSEvent *)event {
    if (self.onDelete && isDeleteKey(event))
        self.onDelete();
    else
        [super keyDown:event];
}
@end
