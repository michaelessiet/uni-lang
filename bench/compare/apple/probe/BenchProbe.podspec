# The probe as a local CocoaPod, for the apps whose iOS or macOS projects CocoaPods makes
# (React Native's, Flutter's runners): `pod 'BenchProbe', :path => '<this folder>'` in their
# Podfile, which rn/patch_ios.py and flutter/patch_runner.py add.
Pod::Spec.new do |s|
  s.name = 'BenchProbe'
  s.version = '1.0.0'
  s.summary = "bench/compare's probe: first frame, footprint, frame meter, scripted scrolls."
  s.homepage = 'https://example.invalid/bench-compare'
  s.license = { :type => 'MIT', :text => 'See the repository.' }
  s.author = 'bench/compare'
  s.source = { :git => '' }
  s.ios.deployment_target = '15.1'
  s.osx.deployment_target = '11.0'
  s.source_files = 'bench_probe.h', 'bench_probe.m'
  s.public_header_files = 'bench_probe.h'
  s.ios.frameworks = 'QuartzCore', 'Metal', 'UIKit'
  s.osx.frameworks = 'QuartzCore', 'Metal', 'AppKit'
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES' }
end
