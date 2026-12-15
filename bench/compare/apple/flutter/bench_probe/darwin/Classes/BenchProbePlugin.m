#import "BenchProbePlugin.h"

// The probe itself, compiled here: bench/compare/apple/probe is on the header search path
// (bench_probe.podspec), so that the one source serves every app.
#include "bench_probe.m"

@implementation BenchProbePlugin

+ (void)registerWithRegistrar:(NSObject<FlutterPluginRegistrar> *)registrar {
    FlutterMethodChannel *channel = [FlutterMethodChannel methodChannelWithName:@"bench"
                                                                binaryMessenger:[registrar messenger]];
    [channel setMethodCallHandler:^(FlutterMethodCall *call, FlutterResult result) {
        if ([call.method isEqualToString:@"command"] && [call.arguments isKindOfClass:[NSString class]]) {
            bench_command([(NSString *)call.arguments UTF8String]);
            result(nil);
        } else if ([call.method isEqualToString:@"mode"]) {
            result([NSString stringWithUTF8String:bench_mode()]);
        } else if ([call.method isEqualToString:@"env"] && [call.arguments isKindOfClass:[NSArray class]]) {
            NSArray *a = (NSArray *)call.arguments;
            result(@(bench_env([(NSString *)a[0] UTF8String], [(NSNumber *)a[1] doubleValue])));
        } else if ([call.method isEqualToString:@"width"]) {
            result(@(bench_screen_width()));
        } else {
            result(FlutterMethodNotImplemented);
        }
    }];
}

@end
