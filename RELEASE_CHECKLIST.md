# Cairn release checklist

- Build the active targets listed in [Build Cairn](BUILD.md) from the same Git revision.
- Verify the ledger, six-process network integration, storage recovery, CLI smoke test and native wallet tests on disposable profiles.
- Smoke-test the exact desktop and mobile packages. Record signing identities, platform, source revision, artifact hashes and application lifecycle evidence.
- Review locked dependency inventories and advisory results. Scan both the package and its extracted payloads for test wallets, private keys, personal paths and endpoints.
- Build repeatably with project, toolchain and registry paths remapped. Compare clean builds and report actual differences.
- Check the release envelope with a separately distributed trusted root and sequence floor. Obtain platform distribution signatures before publishing platform packages.
- See [the evidence and outstanding gates](VALIDATION_REPORT.md).
