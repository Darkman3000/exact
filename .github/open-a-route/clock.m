#import <UIKit/UIKit.h>
#import <objc/runtime.h>
#import <pthread.h>
#import <time.h>
#include "clock-trace.h"

static CALayer *rail, *pulse;
static BOOL shouldPause;

static CALayer *band(CALayer *parent, UIColor *color, CGFloat x, CGFloat y, CGFloat w, CGFloat h) {
  CALayer *layer = [CALayer layer];
  layer.backgroundColor = color.CGColor;
  layer.frame = CGRectMake(x, y, w, h);
  [parent addSublayer:layer];
  return layer;
}

// The two bars share an origin in media time. The lower one identifies the
// two-second lap of the upper one, even in a movie with repeated timestamps.
static void clockHand(double zero, CGFloat y, double period) {
  CALayer *pin = band(rail, UIColor.blackColor, 7, y, 2, 3);
  CABasicAnimation *move = [CABasicAnimation animationWithKeyPath:@"position.x"];
  move.fromValue = @8;
  move.toValue = @(rail.bounds.size.width - 8);
  move.beginTime = [pin convertTime:zero fromLayer:nil];
  move.duration = period;
  move.repeatCount = HUGE_VALF;
  move.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionLinear];
  [pin addAnimation:move forKey:@"time"];
}

static void attachClock(UIWindow *window) {
  CGSize size = window.bounds.size;
  if (rail || !window.rootViewController || size.width < 40 || size.height < 60) return;
  PressStamp built = sampleTime();
  double zero = built.at;
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  rail = band(window.layer, UIColor.whiteColor, 8, size.height - 48, size.width - 16, 12);
  rail.zPosition = 65535;
  CGFloat width = rail.bounds.size.width;
  band(rail, UIColor.magentaColor, 0, 0, 5, 12);
  band(rail, UIColor.greenColor, width - 5, 0, 5, 12);
  band(rail, UIColor.blueColor, 10 + 6 * clockTrace->route, 4, 4, 4);
  clockHand(zero, 0, 2);
  clockHand(zero, 9, 128);
  pulse = band(rail, UIColor.redColor, width - 12, 4, 4, 4);
  pulse.opacity = 0;
  [CATransaction commit];
  writeSpan(PressRuler, built, width, rail.frame.origin.x, rail.frame.origin.y, window.traitCollection.displayScale);
}

// In the calibration launch only, the camera should see the dot appear
// and disappear while the main thread sleeps.
static void calibrate(void) {
  if (!shouldPause || !pulse) return;
  shouldPause = NO;
  PressStamp scheduled = sampleTime();
  double on = scheduled.at + 1.3, off = on + 0.23;
  CABasicAnimation *show = [CABasicAnimation animationWithKeyPath:@"opacity"];
  show.fromValue = @1;
  show.toValue = @1;
  show.beginTime = [pulse convertTime:on fromLayer:nil];
  show.duration = off - on;
  [pulse addAnimation:show forKey:@"pulse"];
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
    PressStamp before = sampleTime();
    [NSThread sleepForTimeInterval:0.8];
    writeSpan(PressPause, before, 0, 0, 0, 0);
  });
  writeSpan(PressPulse, scheduled, on, off, 0, 0);
}

static void (*sendEvent)(id, SEL, UIEvent *);
static void rememberLift(UIApplication *app, SEL cmd, UIEvent *event) {
  if (event.type == UIEventTypeTouches) {
    for (UITouch *t in event.allTouches) {
      if (t.phase != UITouchPhaseEnded) continue;
      PressStamp delivered = sampleTime();
      CGPoint point = [t locationInView:nil];
      writeSpan(PressLift, delivered, t.timestamp, point.x, point.y, 0);
      calibrate();
    }
  }
  sendEvent(app, cmd, event);
}

static void (*push)(id, SEL, UIViewController *, BOOL);
static void timedPush(id self, SEL cmd, UIViewController *page, BOOL animated) {
  PressStamp start = sampleTime();
  push(self, cmd, page, animated);
  writeSpan(PressPush, start, animated, 0, 0, 0);
}

static void (*setBar)(id, SEL, BOOL, BOOL);
static void timedBar(id self, SEL cmd, BOOL hidden, BOOL animated) {
  PressStamp start = sampleTime();
  setBar(self, cmd, hidden, animated);
  writeSpan(PressBar, start, hidden, animated, 0, 0);
}

static void (*present)(id, SEL, UIViewController *, BOOL, void (^)(void));
static void timedModal(id self, SEL cmd, UIViewController *page, BOOL animated, void (^done)(void)) {
  PressStamp start = sampleTime();
  present(self, cmd, page, animated, done);
  writeSpan(PressModal, start, animated, 0, 0, 0);
}

static IMP instrument(Class type, SEL selector, IMP replacement) {
  Method method = class_getInstanceMethod(type, selector);
  IMP original = method_getImplementation(method);
  class_replaceMethod(type, selector, replacement, method_getTypeEncoding(method));
  return original;
}

__attribute__((constructor)) static void startPressClock(void) {
  @autoreleasepool {
    if (![NSBundle.mainBundle.bundleIdentifier isEqualToString:@"org.example.presscost"]) return;
    NSDictionary *env = NSProcessInfo.processInfo.environment;
    NSString *mode = env[@"PRESS_MODE"];
    if (!mode || ![@[@"clock", @"phases", @"touch", @"calibration"] containsObject:mode]) return;
    const char *tag = getenv("PRESS_TAG");
    if (!tag || tag[0] < '0' || tag[0] > '9' || tag[1]) return;
    NSString *path = [NSHomeDirectory() stringByAppendingPathComponent:@"Documents/opens"];
    startClockTrace(path.fileSystemRepresentation, tag);
    if (!clockTrace) return;

    sendEvent = (__typeof__(sendEvent))instrument(UIApplication.class, @selector(sendEvent:), (IMP)rememberLift);
    if ([mode isEqualToString:@"phases"]) {
      Class nav = UINavigationController.class;
      push = (__typeof__(push))instrument(nav, @selector(pushViewController:animated:), (IMP)timedPush);
      setBar = (__typeof__(setBar))instrument(nav, @selector(setNavigationBarHidden:animated:), (IMP)timedBar);
      present = (__typeof__(present))instrument(UIViewController.class, @selector(presentViewController:animated:completion:), (IMP)timedModal);
    }
    if ([mode isEqualToString:@"touch"]) return;
    shouldPause = [mode isEqualToString:@"calibration"];
    [NSNotificationCenter.defaultCenter addObserverForName:UIWindowDidBecomeKeyNotification
        object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
      attachClock(note.object);
    }];
  }
}
