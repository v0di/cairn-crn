import fs from 'node:fs';
const file = process.argv[2],
  platform = process.argv[3];
if (!file || !['android', 'ios'].includes(platform)) {
  console.error(
    'Usage: node apps/mobile/tools/preflight.mjs <owner-release-config.json> android|ios',
  );
  process.exit(2);
}
const config = JSON.parse(fs.readFileSync(file)),
  missing = [];
for (const key of ['legalName', 'supportUrl', 'privacyPolicyUrl', 'reviewInstructions']) {
  if (typeof config[key] !== 'string' || config[key].trim().length < 3) {
    missing.push(key);
  }
}
for (const key of ['supportUrl', 'privacyPolicyUrl']) {
  try {
    const url = new URL(config[key]);
    if (
      url.protocol !== 'https:' ||
      url.username ||
      url.password ||
      /\b(example|localhost|invalid|test)\b/.test(url.hostname)
    ) {
      missing.push(key + ' must be an actual public HTTPS URL');
    }
  } catch {
    missing.push(key + ' URL');
  }
}
for (const key of [
  'identifierRegistered',
  'physicalDeviceTestsPassed',
  'privacyDeclarationsReviewed',
  'exportComplianceReviewed',
  'targetCountriesReviewed',
]) {
  if (config[key] !== true) {
    missing.push(key);
  }
}
if (config.applicationId !== 'org.cairn.wallet') {
  missing.push('applicationId must match all native project identifiers');
}
if (platform === 'ios' && config.appleOrganizationEnrollmentConfirmed !== true) {
  missing.push('appleOrganizationEnrollmentConfirmed');
}
if (platform === 'android' && config.playFinancialFeaturesDeclarationReviewed !== true) {
  missing.push('playFinancialFeaturesDeclarationReviewed');
}
console.log(
  JSON.stringify(
    {
      platform,
      ownerPreflightPassed: missing.length === 0,
      missing,
      note: 'Does not upload, certify legal compliance, validate account ownership or guarantee store approval.',
    },
    null,
    2,
  ),
);
if (missing.length) {
  process.exitCode = 2;
}
