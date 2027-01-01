// A separate marker for each capture. Never infer ownership from a file name.
// Fail closed on copies, replacements, changed files and unsupported volumes.
#import <Foundation/Foundation.h>
#include <sys/stat.h>
#include <sys/xattr.h>

static const char *markerKey = "com.github.gunter1235.silicon.capture-v1";
typedef struct {
    uint64_t inode, size, seconds, nanos, birth, birthNanos, pinned;
} CaptureMarker;

static inline BOOL snapshot(NSURL *url, CaptureMarker *m) {
    struct stat s;
    if (!url || ![url.pathExtension.lowercaseString isEqual:@"png"] ||
        lstat(url.fileSystemRepresentation, &s) || !S_ISREG(s.st_mode) || s.st_nlink != 1)
        return NO;
    *m = (CaptureMarker){s.st_ino,
                         s.st_size,
                         s.st_mtimespec.tv_sec,
                         s.st_mtimespec.tv_nsec,
                         s.st_birthtimespec.tv_sec,
                         s.st_birthtimespec.tv_nsec,
                         0};
    return YES;
}
static inline BOOL markCapture(NSURL *url) {
    CaptureMarker m;
    return snapshot(url, &m) && !setxattr(url.fileSystemRepresentation, markerKey, &m, sizeof m, 0,
                                          XATTR_NOFOLLOW | XATTR_CREATE);
}
static inline BOOL readCapture(NSURL *url, CaptureMarker *stored) {
    CaptureMarker current;
    if (!snapshot(url, &current) ||
        getxattr(url.fileSystemRepresentation, markerKey, stored, sizeof *stored, 0,
                 XATTR_NOFOLLOW) != sizeof *stored ||
        stored->pinned > 1)
        return NO;
    current.pinned = stored->pinned;
    return !memcmp(&current, stored, sizeof current);
}
static inline BOOL pinCapture(NSURL *url, BOOL pinned) {
    CaptureMarker m;
    if (!readCapture(url, &m))
        return NO;
    m.pinned = pinned;
    return !setxattr(url.fileSystemRepresentation, markerKey, &m, sizeof m, 0,
                     XATTR_NOFOLLOW | XATTR_REPLACE);
}
