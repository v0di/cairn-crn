# Changelog

## Production engineering audit

- Coordinate bounded block requests across peer sessions and keep transport alive when an individual block download stalls.
- Expose synchronization evidence in the CLI, Windows wallet, Android wallet and iOS source.
- Update Android connection and balance widgets in place during background refresh.
- Validate external wallet history structure and exact signed grain amounts before rendering.
- Carry Linux dependency findings into the release archive and evaluate the scoped RustSec match against an explicitly selected unaffected backend.
