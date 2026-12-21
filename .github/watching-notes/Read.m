#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <ImageIO/ImageIO.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <Vision/Vision.h>
#include <unistd.h>
#include <math.h>

#define CHECK(ok) do { if (!(ok)) { fprintf(stderr, "Could not read the cover at line %d\n", __LINE__); exit(1); } } while (0)

static NSArray *rect(CGRect r) {
  return @[@(r.origin.x), @(r.origin.y), @(r.size.width), @(r.size.height)];
}

static void persist(CGImageRef image, NSString *path) {
  CHECK(![NSFileManager.defaultManager fileExistsAtPath:path]);
  CGImageDestinationRef file = CGImageDestinationCreateWithURL(
    (__bridge CFURLRef)[NSURL fileURLWithPath:path], CFSTR("public.png"), 1, NULL);
  CHECK(file);
  CGImageDestinationAddImage(file, image, NULL);
  CHECK(CGImageDestinationFinalize(file));
  CFRelease(file);
}

static BOOL words(NSString *s, NSRange part) {
  NSCharacterSet *letters = NSCharacterSet.alphanumericCharacterSet;
  return (!part.location || ![letters characterIsMember:[s characterAtIndex:part.location - 1]]) &&
    (NSMaxRange(part) == s.length || ![letters characterIsMember:[s characterAtIndex:NSMaxRange(part)]]);
}

// Vision works from the bottom left of the selected image. A click uses
// desktop points from the top left of the main display.
static NSDictionary *labels(CGImageRef image, CGRect window, NSString *target) {
  VNRecognizeTextRequest *ocr = [VNRecognizeTextRequest new];
  ocr.recognitionLanguages = @[@"en-US"];
  ocr.minimumTextHeight = 0;
  ocr.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
  VNImageRequestHandler *read = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
  CHECK([read performRequests:@[ocr] error:NULL]);
  NSMutableArray *lines = [NSMutableArray new], *hits = [NSMutableArray new];
  for (VNRecognizedTextObservation *line in ocr.results) {
    VNRecognizedText *text = [line topCandidates:1].firstObject;
    CHECK(text.string);
    [lines addObject:@{@"line": text.string, @"box": rect(line.boundingBox), @"confidence": @(text.confidence)}];
    if (target.length) {
      NSUInteger start = 0;
      while (start < text.string.length) {
        NSRange rest = NSMakeRange(start, text.string.length - start);
        NSRange range = [text.string rangeOfString:target options:NSCaseInsensitiveSearch range:rest];
        if (range.location == NSNotFound) break;
        start = NSMaxRange(range);
        if (!words(text.string, range)) continue;
        VNRectangleObservation *part = [text boundingBoxForRange:range error:NULL];
        CHECK(part);
        CGRect box = part.boundingBox;
        double x = CGRectGetMinX(window) + CGRectGetMidX(box) * CGRectGetWidth(window);
        double y = CGRectGetMinY(window) + (1 - CGRectGetMidY(box)) * CGRectGetHeight(window);
        [hits addObject:@{@"line":text.string, @"box":rect(box), @"point":@[@(x), @(y)]}];
      }
    }
  }
  return @{@"lines": lines, @"hits": hits};
}

static void tap(SCWindow *window, CGPoint at) {
  CHECK(CGPreflightPostEventAccess());
  CHECK(CGRectContainsPoint(window.frame, at));
  pid_t pid = window.owningApplication.processID;
  CHECK(NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid);
  // Refuse to act if any other window now covers the words we just saw.
  NSPoint point = NSMakePoint(at.x, CGDisplayBounds(CGMainDisplayID()).size.height - at.y);
  CHECK([NSWindow windowNumberAtPoint:point belowWindowWithWindowNumber:0] == window.windowID);
  for (NSNumber *type in @[@(kCGEventLeftMouseDown), @(kCGEventLeftMouseUp)]) {
    CGEventRef event = CGEventCreateMouseEvent(NULL, type.unsignedIntValue, at, kCGMouseButtonLeft);
    CHECK(event);
    CGEventPost(kCGHIDEventTap, event);
    CFRelease(event);
    usleep(70000);
  }
}

static void see(SCWindow *w, NSString *path, NSString *word) {
  SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:w];
  CHECK(fabs(filter.contentRect.size.width - w.frame.size.width) <= 1);
  CHECK(fabs(filter.contentRect.size.height - w.frame.size.height) <= 1);
  SCStreamConfiguration *options = [SCStreamConfiguration new];
  options.ignoreShadowsSingleWindow = YES;
  options.showsCursor = NO;
  options.width = lround(w.frame.size.width * filter.pointPixelScale);
  options.height = lround(w.frame.size.height * filter.pointPixelScale);
  CHECK(options.width > 0 && options.height > 0);
  double start = NSProcessInfo.processInfo.systemUptime;
  [SCScreenshotManager captureImageWithFilter:filter configuration:options
                           completionHandler:^(CGImageRef image, NSError *error) {
    double received = NSProcessInfo.processInfo.systemUptime;
    CHECK(image && !error);
    CHECK(CGImageGetWidth(image) == options.width && CGImageGetHeight(image) == options.height);
    persist(image, path);
    NSMutableDictionary *result = [labels(image, w.frame, word) mutableCopy];
    result[@"start"] = @(start);
    result[@"at"] = @(received);
    result[@"window"] = @(w.windowID);
    result[@"name"] = w.title;
    result[@"frame"] = rect(w.frame);
    result[@"pixels"] = @[@(options.width), @(options.height)];
    result[@"requested"] = word;
    dispatch_async(dispatch_get_main_queue(), ^{
      NSArray *hits = result[@"hits"];
      if (word.length && hits.count == 1) {
        NSArray<NSNumber *> *p = hits.firstObject[@"point"];
        result[@"beforeTap"] = @(NSProcessInfo.processInfo.systemUptime);
        tap(w, CGPointMake(p[0].doubleValue, p[1].doubleValue));
        result[@"afterTap"] = @(NSProcessInfo.processInfo.systemUptime);
      }
      NSData *json = [NSJSONSerialization dataWithJSONObject:result options:0 error:NULL];
      CHECK(json && fwrite(json.bytes, 1, json.length, stdout) == json.length);
      exit(0);
    });
  }];
}

int main(int argc, const char *argv[]) {
  @autoreleasepool {
    CHECK(argc == 5);
    NSString *device = @(argv[1]), *bundle = @(argv[2]), *path = @(argv[3]), *word = @(argv[4]);
    CHECK(device.length && bundle.length && path.length && CGPreflightScreenCaptureAccess());
    NSApplication *app = NSApplication.sharedApplication;
    [app setActivationPolicy:NSApplicationActivationPolicyProhibited];
    [app finishLaunching];
    [NSRunLoop.mainRunLoop addPort:[NSMachPort port] forMode:NSDefaultRunLoopMode];
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
      completionHandler:^(SCShareableContent *content, NSError *error) {
      CHECK(content && !error);
      NSMutableArray *matches = [NSMutableArray new];
      for (SCWindow *w in content.windows) {
        if ([w.owningApplication.bundleIdentifier isEqualToString:bundle] && [w.title containsString:device])
          [matches addObject:w];
      }
      CHECK(matches.count == 1);
      see(matches.firstObject, path, word);
    }];
    CFRunLoopRun();
    return 1;
  }
}
