// A booted iOS simulator's screen as the IOSurface it renders into, from CoreSimulator's private API, as idb and
// Simulator.app read it. Only the selectors are relied on; every one is checked before it is sent.

#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <dlfcn.h>
#include <objc/message.h>

typedef void (*zd_frame_fn)(void *ctx);

@interface ZDDisplay : NSObject
@property(strong) id descriptor;
@property(strong) NSUUID *uuid;
@property(assign) zd_frame_fn frame;
@property(assign) void *ctx;
@property(assign) BOOL closed;
@end

@implementation ZDDisplay
@end

static id send(id target, NSString *selector) {
    SEL sel = NSSelectorFromString(selector);
    if (!target || ![target respondsToSelector:sel]) return nil;
    return ((id (*)(id, SEL))objc_msgSend)(target, sel);
}

static BOOL load(NSString *developer) {
    static dispatch_once_t once;
    static BOOL ok;
    dispatch_once(&once, ^{
        ok = dlopen("/Library/Developer/PrivateFrameworks/CoreSimulator.framework/CoreSimulator", RTLD_NOW) != NULL;
        NSString *kit = [developer stringByAppendingPathComponent:@"../SharedFrameworks/SimulatorKit.framework/SimulatorKit"];
        dlopen(kit.fileSystemRepresentation, RTLD_NOW);
    });
    return ok;
}

static id device(NSString *developer, NSString *udid) {
    Class context = NSClassFromString(@"SimServiceContext");
    SEL shared = NSSelectorFromString(@"sharedServiceContextForDeveloperDir:error:");
    if (!context || ![context respondsToSelector:shared]) return nil;
    NSError *err = nil;
    id ctx = ((id (*)(id, SEL, NSString *, NSError **))objc_msgSend)(context, shared, developer, &err);
    SEL setSel = NSSelectorFromString(@"defaultDeviceSetWithError:");
    if (!ctx || ![ctx respondsToSelector:setSel]) return nil;
    id set = ((id (*)(id, SEL, NSError **))objc_msgSend)(ctx, setSel, &err);
    for (id d in (NSArray *)send(set, @"devices")) {
        if ([[(NSUUID *)send(d, @"UDID") UUIDString] caseInsensitiveCompare:udid] == NSOrderedSame) return d;
    }
    return nil;
}

// The main display's descriptor: the one with an IOSurface and display class 0.
static id mainDisplay(id device) {
    for (id port in (NSArray *)send(send(device, @"io"), @"ioPorts")) {
        id desc = send(port, @"descriptor");
        if (![desc respondsToSelector:NSSelectorFromString(@"framebufferSurface")]) continue;
        id state = send(desc, @"state");
        SEL cls = NSSelectorFromString(@"displayClass");
        if (state && [state respondsToSelector:cls] && ((unsigned short (*)(id, SEL))objc_msgSend)(state, cls) != 0) continue;
        return desc;
    }
    return nil;
}

void *zd_sim_display_open(const char *udid, const char *developer_dir, zd_frame_fn frame, void *ctx) {
    @autoreleasepool {
        NSString *developer = [NSString stringWithUTF8String:developer_dir];
        if (!load(developer)) return NULL;
        id desc = mainDisplay(device(developer, [NSString stringWithUTF8String:udid]));
        SEL damage = NSSelectorFromString(@"registerCallbackWithUUID:damageRectanglesCallback:");
        SEL surfaces = NSSelectorFromString(@"registerCallbackWithUUID:ioSurfacesChangeCallback:");
        if (!desc || ![desc respondsToSelector:damage] || ![desc respondsToSelector:surfaces]) return NULL;
        ZDDisplay *d = [ZDDisplay new];
        d.descriptor = desc;
        d.uuid = [NSUUID UUID];
        d.frame = frame;
        d.ctx = ctx;
        __weak ZDDisplay *weak = d;
        void (^drawn)(id) = ^(id _) {
            ZDDisplay *s = weak;
            if (!s) return;
            // Held while the frame callback runs, so close can't free its context under it.
            @synchronized(s) {
                if (!s.closed) s.frame(s.ctx);
            }
        };
        ((void (*)(id, SEL, NSUUID *, id))objc_msgSend)(desc, damage, d.uuid, drawn);
        ((void (*)(id, SEL, NSUUID *, id))objc_msgSend)(desc, surfaces, d.uuid, drawn);
        return (__bridge_retained void *)d;
    }
}

// The surface the screen is drawn into now, retained, or NULL.
IOSurfaceRef zd_sim_display_surface(void *display) {
    @autoreleasepool {
        ZDDisplay *d = (__bridge ZDDisplay *)display;
        id surface = send(d.descriptor, @"framebufferSurface");
        return surface ? (IOSurfaceRef)CFRetain((__bridge CFTypeRef)surface) : NULL;
    }
}

void zd_sim_display_close(void *display) {
    @autoreleasepool {
        ZDDisplay *d = (__bridge_transfer ZDDisplay *)display;
        @synchronized(d) {
            d.closed = YES;
        }
        for (NSString *name in @[@"unregisterDamageRectanglesCallbackWithUUID:", @"unregisterIOSurfacesChangeCallbackWithUUID:"]) {
            SEL sel = NSSelectorFromString(name);
            if ([d.descriptor respondsToSelector:sel]) ((void (*)(id, SEL, NSUUID *))objc_msgSend)(d.descriptor, sel, d.uuid);
        }
    }
}
