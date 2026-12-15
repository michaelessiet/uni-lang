# The plugin's native side: Classes/BenchProbePlugin.m, which compiles the probe itself
# (bench/compare/apple/probe/bench_probe.m, found through HEADER_SEARCH_PATHS). Flutter reaches
# this file through a symbolic link (ios/.symlinks/plugins/...): the probe's folder is found
# from the real path.
probe = File.expand_path('../../../probe', File.dirname(File.realpath(__FILE__)))

Pod::Spec.new do |s|
  s.name = 'bench_probe'
  s.version = '1.0.0'
  s.summary = "bench/compare's probe for Flutter's iOS and macOS runners."
  s.homepage = 'https://example.invalid/bench-compare'
  s.license = { :type => 'MIT', :text => 'See the repository.' }
  s.author = 'bench/compare'
  s.source = { :path => '.' }
  s.source_files = 'Classes/**/*'
  s.public_header_files = 'Classes/BenchProbePlugin.h'
  s.ios.dependency 'Flutter'
  s.osx.dependency 'FlutterMacOS'
  s.ios.deployment_target = '13.0'
  s.osx.deployment_target = '10.15'
  s.ios.frameworks = 'QuartzCore', 'Metal', 'UIKit'
  s.osx.frameworks = 'QuartzCore', 'Metal', 'AppKit'
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES', 'HEADER_SEARCH_PATHS' => "\"#{probe}\"" }
end
