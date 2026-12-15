#!/bin/sh
# Builds main.uni for the iOS simulator and wraps it in an app bundle by hand, until
# `uni build --app` packages for iOS (slice I5 of docs/proposals/apple-plan.md). The program
# draws with the UIKit host (slice I4), which takes the scene UIKit connects (no delegate).
#
#   sh make_ios_app.sh              # build-ios/List.app, for this Mac's simulator
#   UNI=/path/to/uni sh make_ios_app.sh
set -eu
cd "$(dirname "$0")"
uni="${UNI:-../../../../compiler/target/release/uni}"
case "$(uname -m)" in
  arm64) target=aarch64-apple-ios-sim ;;
  *) target=x86_64-apple-ios-sim ;;
esac
app=build-ios/List.app
rm -rf "$app"
mkdir -p "$app"
"$uni" build --release --target "$target" main.uni -o "$app/List"
cat > "$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Uni</string>
  <key>CFBundleExecutable</key><string>List</string>
  <key>CFBundleIdentifier</key><string>dev.uni.bench.uni</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>List</string>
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
  <key>UISupportedInterfaceOrientations</key>
  <array><string>UIInterfaceOrientationPortrait</string></array>
</dict>
</plist>
PLIST
printf 'APPL????' > "$app/PkgInfo"
codesign --force --sign - "$app"
echo "built $app ($target)"
