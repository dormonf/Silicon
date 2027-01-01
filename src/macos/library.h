#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
static NSImage *thumbnail(NSURL *url) {
    CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    if (!src)
        return nil;
    NSDictionary *options = @{
        (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
        (id)kCGImageSourceThumbnailMaxPixelSize : @320
    };
    CGImageRef image =
        CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)options);
    CFRelease(src);
    if (!image)
        return nil;
    NSImage *result = [[NSImage alloc] initWithCGImage:image size:NSZeroSize];
    CGImageRelease(image);
    return result;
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
        if (![url.pathExtension.lowercaseString isEqual:@"png"])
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
