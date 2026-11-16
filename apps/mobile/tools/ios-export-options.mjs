import fs from 'node:fs';
const team = process.env.CAIRN_APPLE_TEAM_ID;
if (!team || !/^[A-Z0-9]{10}$/.test(team)) {
  throw new Error('Set your actual ten-character Apple organization team ID');
}
const file = process.argv[2];
if (!file) {
  throw new Error('Pass an output plist path');
}
fs.writeFileSync(
  file,
  `<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>method</key><string>app-store-connect</string><key>teamID</key><string>${team}</string><key>signingStyle</key><string>automatic</string><key>uploadSymbols</key><true/><key>manageAppVersionAndBuildNumber</key><false/></dict></plist>\n`,
);
