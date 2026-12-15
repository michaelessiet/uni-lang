#!/bin/sh
# Builds main.uni for this Mac's iOS simulator and wraps it in build/Balls.app by hand (as
# bench/compare/apple/uni/make_ios_app.sh does, until `uni build --app` packages for iOS).
set -eu
cd "$(dirname "$0")"
uni="${UNI:-../../compiler/target/release/uni}"
case "$(uname -m)" in arm64) target=aarch64-apple-ios-sim ;; *) target=x86_64-apple-ios-sim ;; esac
app=build/Balls.app
rm -rf "$app"
mkdir -p "$app"
"$uni" build --release --target "$target" main.uni -o "$app/Balls"
cat > "$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>Balls</string>
  <key>CFBundleIdentifier</key><string>dev.uni.bench.balls</string>
  <key>CFBundleName</key><string>Balls</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneSimulator</string></array>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>16.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIApplicationSceneManifest</key>
  <dict>
    <key>UIApplicationSupportsMultipleScenes</key><false/>
    <key>UISceneConfigurations</key>
    <dict>
      <key>UIWindowSceneSessionRoleApplication</key>
      <array><dict><key>UISceneConfigurationName</key><string>Default</string></dict></array>
    </dict>
  </dict>
</dict>
</plist>
PLIST
codesign --force --sign - --timestamp=none "$app"
echo "built $app ($target)"
