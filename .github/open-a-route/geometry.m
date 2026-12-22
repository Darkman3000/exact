// Loaded only in the geometry test. Each request comes from a named XCTest step.
#import <UIKit/UIKit.h>
#import <notify.h>

static NSArray *box(CGRect r) {
  return @[@(r.origin.x), @(r.origin.y), @(r.size.width), @(r.size.height)];
}

static NSArray *insets(UIEdgeInsets i) {
  return @[@(i.top), @(i.left), @(i.bottom), @(i.right)];
}

static NSDictionary *where(UIView *view) {
  return @{
    @"view": NSStringFromClass(view.class), @"tag": @(view.tag),
    @"alpha": @(view.alpha), @"hidden": @(view.hidden), @"clips": @(view.clipsToBounds),
    @"windowRect": box([view convertRect:view.bounds toView:nil]), @"safe": insets(view.safeAreaInsets),
    @"bounds": box(view.bounds), @"frame": box(view.frame)
  };
}

static NSArray *path(UIView *view) {
  NSMutableArray *a = NSMutableArray.new;
  for (; view; view = view.superview) [a addObject:where(view)];
  return a;
}

static void descendants(UIView *view, NSMutableArray *found) {
  [found addObject:view];
  for (UIView *child in view.subviews) descendants(child, found);
}

static CGFloat limit(UIScrollView *s) {
  return MAX(-s.adjustedContentInset.top,
             s.contentSize.height - s.bounds.size.height + s.adjustedContentInset.bottom);
}

static NSDictionary *probe(NSString *step) {
  double start = NSProcessInfo.processInfo.systemUptime;
  NSMutableArray *views = NSMutableArray.new;
  for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
    if ([scene isKindOfClass:UIWindowScene.class]) {
      for (UIWindow *w in ((UIWindowScene *)scene).windows) {
        if (!w.hidden) descendants(w, views);
      }
    }
  }

  NSMutableArray *sessions = NSMutableArray.new;
  NSMutableArray *scrolls = NSMutableArray.new;
  NSMutableArray *rows = NSMutableArray.new;
  NSMutableArray *longLists = NSMutableArray.new;
  UIView *session = nil;
  for (UIView *view in views) {
    if ([NSStringFromClass(view.class) hasSuffix:@".SessionView"]) {
      session = view;
      [sessions addObject:path(view)];
    }
    if ([view isKindOfClass:UIScrollView.class]) {
      UIScrollView *s = (UIScrollView *)view;
      if (limit(s) <= s.bounds.size.height) continue;
      [longLists addObject:s];
      NSMutableDictionary *result = [@{
        @"path": path(s), @"height": @(s.contentSize.height), @"limit": @(limit(s)),
        @"tracking": @(s.isTracking), @"dragging": @(s.isDragging),
        @"decelerating": @(s.isDecelerating), @"insets": insets(s.contentInset),
        @"adjusted": insets(s.adjustedContentInset)
      } mutableCopy];
      for (UIResponder *r = s.nextResponder; r; r = r.nextResponder) {
        if (![r isKindOfClass:UIViewController.class]) continue;
        UINavigationController *nav = ((UIViewController *)r).navigationController;
        if (nav.topViewController.viewIfLoaded.window) {
          result[@"page"] = where(nav.topViewController.viewIfLoaded);
          result[@"barHidden"] = @(nav.navigationBarHidden);
          if (nav.navigationBar.window) result[@"bar"] = where(nav.navigationBar);
          break;
        }
      }
      [scrolls addObject:result];
    }
    if ([view isKindOfClass:UILabel.class]) {
      NSString *text = ((UILabel *)view).text;
      if (text && [@[@"Row 1", @"Row 2", @"Row 300", @"Row 600"] containsObject:text]) {
        [rows addObject:@{@"label": text, @"path": path(view)}];
      }
    }
  }

  NSString *did = @"read";
  if ([step hasSuffix:@"jump"] && longLists.count == 1) {
    UIScrollView *s = longLists.firstObject;
    [s setContentOffset:CGPointMake(s.contentOffset.x, limit(s)) animated:NO];
    did = @"jump";
  }
  if ([step isEqual:@"layout"] && sessions.count == 1) {
    [session setNeedsLayout];
    [session layoutIfNeeded];
    did = @"layout";
  }
  return @{
    @"step": step, @"start": @(start), @"end": @(NSProcessInfo.processInfo.systemUptime),
    @"sessions": sessions, @"views": @(views.count), @"long": scrolls, @"rows": rows, @"did": did
  };
}

__attribute__((constructor)) static void listen(void) {
  dispatch_async(dispatch_get_main_queue(), ^{
    NSDictionary *env = NSProcessInfo.processInfo.environment;
    NSUUID *request = [[NSUUID alloc] initWithUUIDString:env[@"PRESS_PROBE"]];
    NSString *tag = env[@"PRESS_TAG"];
    if (!request || !([tag isEqual:@"3"] || [tag isEqual:@"6"])) return;
    NSURL *docs = [NSFileManager.defaultManager URLsForDirectory:NSDocumentDirectory
                                                       inDomains:NSUserDomainMask].firstObject;
    NSURL *file = [[docs URLByAppendingPathComponent:@"opens"] URLByAppendingPathComponent:tag];
    if (!file || [NSFileManager.defaultManager fileExistsAtPath:file.path]) return;
    NSMutableArray *readings = NSMutableArray.new;
    NSDictionary *log = @{@"request": request.UUIDString, @"readings": readings};
    for (NSString *step in @[@"jump", @"land", @"swiped", @"layout", @"next-jump", @"end"]) {
      NSString *name = [NSString stringWithFormat:@"org.example.press.%@.%@", request.UUIDString, step];
      NSString *done = [name stringByAppendingString:@".done"];
      int token;
      if (notify_register_dispatch(name.UTF8String, &token, dispatch_get_main_queue(), ^(int received) {
        [readings addObject:probe(step)];
        NSData *data = [NSJSONSerialization dataWithJSONObject:log options:0 error:NULL];
        if ([data writeToURL:file atomically:YES]) notify_post(done.UTF8String);
      }) != NOTIFY_STATUS_OK) return;
    }
  });
}
