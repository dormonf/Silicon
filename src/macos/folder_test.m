// Run separately from the app. No real user defaults or dialogs.
#import "host.m"
#include <assert.h>
int silicon_capture(int mode, const char *path) { abort(); }

@interface TestMenu : SiliconMenu
@property NSMutableDictionary *store;
@property NSString *selection;
@property BOOL reject;
@end
@implementation TestMenu
- (NSUserDefaults *)preferences { return (NSUserDefaults *)self.store; }
- (NSString *)pickFolder { return self.selection; }
- (BOOL)prepareFolder:(NSString *)path { return !self.reject; }
@end

int main(void) {
    @autoreleasepool {
        TestMenu *menu = [TestMenu new];
        menu.store = [NSMutableDictionary dictionary];
        menu.folder = @"/Pictures/Silicon";
        assert([menu saveFolder:menu.folder]);
        assert([menu.store[@"CaptureFolder"] isEqual:menu.folder]);
        [menu choose:nil]; // Cancel.
        assert([menu.folder isEqual:@"/Pictures/Silicon"]);
        menu.selection = @"/Other Folder";
        menu.reject = YES;
        [menu choose:nil];
        assert([menu.store[@"CaptureFolder"] isEqual:@"/Pictures/Silicon"]);
        assert([menu.folder isEqual:@"/Pictures/Silicon"]);
        menu.reject = NO;
        [menu choose:nil];
        assert([menu.folder isEqual:menu.selection]);
        assert([menu.store[@"CaptureFolder"] isEqual:menu.selection]);
    }
}
