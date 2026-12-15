#import <TargetConditionals.h>
#if TARGET_OS_OSX
#import <FlutterMacOS/FlutterMacOS.h>
#else
#import <Flutter/Flutter.h>
#endif

/// The method channel "bench": command(line) runs bench_command(line); mode() is bench_mode();
/// env([name, fallback]) is bench_env.
@interface BenchProbePlugin : NSObject <FlutterPlugin>
@end
