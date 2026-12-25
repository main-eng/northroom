// Shows the icon the person chose for Northroom in the Dock while the app is closed (ADR-0027).
// The Dock loads this from the app's bundle into a process of the system's, at login or when the
// app's tile comes into the Dock. It draws nothing itself: the app keeps the finished picture in
// a file and says when it is another (kit's platform/mac/dock.rs). Without the file the tile is
// the bundle's own icon.

#import <AppKit/AppKit.h>

static NSString *const Changed = @"com.northroom.app.icon";
static NSString *const File = @"Northroom Native/Dock icon.png";

@interface NorthroomDockTile : NSObject <NSDockTilePlugIn>
@property(nonatomic) NSDockTile *tile;
@end

@implementation NorthroomDockTile

- (void)setDockTile:(NSDockTile *)tile {
  NSDistributedNotificationCenter *center = NSDistributedNotificationCenter.defaultCenter;
  [center removeObserver:self];
  self.tile = tile;
  if (tile == nil) return;
  [center addObserver:self
             selector:@selector(changed:)
                 name:Changed
               object:nil
   suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
  [self show];
}

- (void)changed:(NSNotification *)notification {
  dispatch_async(dispatch_get_main_queue(), ^{ [self show]; });
}

- (void)show {
  NSURL *support = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
                                                        inDomains:NSUserDomainMask].firstObject;
  NSImage *icon =
      [[NSImage alloc] initWithContentsOfURL:[support URLByAppendingPathComponent:File]];
  NSImageView *view = icon ? [NSImageView imageViewWithImage:icon] : nil;
  view.imageScaling = NSImageScaleProportionallyUpOrDown;
  self.tile.contentView = view;
  [self.tile display];
}

- (void)dealloc {
  [NSDistributedNotificationCenter.defaultCenter removeObserver:self];
}

@end
