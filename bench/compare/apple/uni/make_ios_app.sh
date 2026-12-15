#!/bin/sh
# Builds main.uni for iOS and wraps it in an app bundle by hand, until `uni build --app`
# packages for iOS (slice I5 of docs/proposals/apple-plan.md).
#
#   sh make_ios_app.sh                  # build-ios/Bench.app, for this Mac's simulator
#   sh make_ios_app.sh device           # build-ios-device/Bench.app, for an iPhone or iPad:
#       TEAM=<team id> IDENTITY="Apple Development: ..." PROFILE=<a .mobileprovision covering
#       dev.uni.bench.uni or a wildcard> sh make_ios_app.sh device
#   UNI=/path/to/uni sh make_ios_app.sh
set -eu
cd "$(dirname "$0")"
uni="${UNI:-../../../../compiler/target/release/uni}"
if [ "${1:-}" = device ]; then
  target=aarch64-apple-ios
  app=build-ios-device/Bench.app
  platform=iPhoneOS
else
  case "$(uname -m)" in
    arm64) target=aarch64-apple-ios-sim ;;
    *) target=x86_64-apple-ios-sim ;;
  esac
  app=build-ios/Bench.app
  platform=iPhoneSimulator
fi
rm -rf "$app"
mkdir -p "$app"
"$uni" build --release --target "$target" main.uni -o "$app/Bench"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Uni</string>
  <key>CFBundleExecutable</key><string>Bench</string>
  <key>CFBundleIdentifier</key><string>dev.uni.bench.uni</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Bench</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>17.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>CADisableMinimumFrameDurationOnPhone</key><true/>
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
  <key>UISupportedInterfaceOrientations~ipad</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationPortraitUpsideDown</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
</dict>
</plist>
PLIST
printf 'APPL????' > "$app/PkgInfo"
if [ "$platform" = iPhoneOS ]; then
  : "${TEAM:?TEAM=<team id> is needed to sign for a device}"
  : "${IDENTITY:?IDENTITY=<signing identity, from security find-identity -p codesigning> is needed}"
  : "${PROFILE:?PROFILE=<a provisioning profile covering dev.uni.bench.uni> is needed}"
  cp "$PROFILE" "$app/embedded.mobileprovision"
  cat > build-ios-device/entitlements.plist <<ENT
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>application-identifier</key><string>$TEAM.dev.uni.bench.uni</string>
  <key>com.apple.developer.team-identifier</key><string>$TEAM</string>
  <key>get-task-allow</key><true/>
</dict>
</plist>
ENT
  codesign --force --sign "$IDENTITY" --entitlements build-ios-device/entitlements.plist "$app"
else
  codesign --force --sign - "$app"
fi
echo "built $app ($target)"
