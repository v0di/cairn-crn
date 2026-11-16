#!/bin/sh
set -eu
project_root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)
if [ "$(uname -s)" != "Darwin" ]; then echo 'iOS compilation requires macOS and Xcode 26+.' >&2; exit 2; fi
mode=${1:-simulator}
cd "$project_root"
node apps/tools/build.mjs --mobile
node apps/mobile/tools/assets.mjs
(cd apps && node node_modules/@capacitor/cli/bin/capacitor sync ios)
node apps/mobile/tools/pin-ios.mjs
project="$project_root/apps/mobile/ios/App/App.xcodeproj"
output="$project_root/apps/release/mobile/0.3.1/ios"
mkdir -p "$output"
case "$mode" in
  simulator)
    xcodebuild -project "$project" -scheme App -configuration Debug -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' -derivedDataPath "$project_root/var/mobile-ios-derived" CODE_SIGNING_ALLOWED=NO build
    ;;
  archive|export)
    : "${CAIRN_APPLE_TEAM_ID:?Set your enrolled Apple organization team ID; no identity is fabricated}"
    xcodebuild -project "$project" -scheme App -configuration Release -destination 'generic/platform=iOS' -archivePath "$output/CairnWallet.xcarchive" DEVELOPMENT_TEAM="$CAIRN_APPLE_TEAM_ID" archive
    if [ "$mode" = export ]; then
      node apps/mobile/tools/ios-export-options.mjs "$output/ExportOptions.plist"
      xcodebuild -exportArchive -archivePath "$output/CairnWallet.xcarchive" -exportPath "$output/export" -exportOptionsPlist "$output/ExportOptions.plist"
    fi
    ;;
  *) echo 'Usage: build-ios.sh simulator|archive|export' >&2; exit 2 ;;
esac

