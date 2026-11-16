import fs from 'node:fs';
import { createHash } from 'node:crypto';
import { sourceFiles } from './files.mjs';
const files = sourceFiles().filter(
  (f) => !['REVIEWED_FILES.json', 'SBOM.json', 'RUNTIME_SBOM.json'].includes(f),
);
const entries = files.map((file) => ({
  file,
  sha256: createHash('sha256').update(fs.readFileSync(file)).digest('hex'),
}));
if (process.argv.includes('--write')) {
  // Records the author review described in REVIEW.md. This command is not an audit.
  fs.writeFileSync(
    'REVIEWED_FILES.json',
    JSON.stringify(
      {
        reviewer: 'project author (AI), not independent',
        date: '2026-11-16',
        findings: 'REVIEW.md',
        files: entries,
      },
      null,
      2,
    ) + '\n',
  );
} else {
  const manifest = JSON.parse(fs.readFileSync('REVIEWED_FILES.json'));
  if (JSON.stringify(manifest.files) !== JSON.stringify(entries)) {
    throw new Error('review manifest stale: review changed files and regenerate explicitly');
  }
  console.log(
    JSON.stringify({ reviewedFiles: entries.length, hashesMatch: true, independentAudit: false }),
  );
}
