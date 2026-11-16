# Public-operation qualification: M15

Date: 2026-11-16. Active engineering qualification, not permission to publish or launch. The delivered M14 candidate remains the baseline at 13699d085e68c33874e8da6b1fd0cb75732d1284. No consensus/network identity change is planned.

## Measurable local work

1. Observe actual Android dependency resolution during a complete debug/release/unit/lint/instrumentation-build run, including auxiliary/detached configurations. Record success/failure and exact selected coordinates. Do not treat a retained checksum entry as proof that a library runs in the current build.
2. Query current primary OSV data with strict response validation and pagination. Retain all historical advisory records; classify current runtime/build/test/lint/auxiliary exposure using observed resolution. Unknown/incomplete coverage stays a blocker. Findings are not suppressed to obtain a green audit.
3. Run a bounded transaction-heavy five-process workload for at least 600 seconds with independently tracked issuance, outpoints and owner balances, transaction relay, node churn/crash/restart, fresh-genesis sync and final replay. Targets: no admission/state errors, convergence within15 seconds, per-node RSS below256MiB and bounded queues/disk. Report actual failures rather than weakening targets.
4. Re-review changed tools/configuration/tests and hash-bind them; run strict source checks, focused regressions, full core/app checks appropriate to changes and clean-source verification. Preserve M14 artifacts; new qualification evidence is supplemental unless runtime code changes require rebuilding them.

## External and later gates

Independent professional consensus/wallet/native/build review; Linux/macOS execution and iOS compilation/device QA; independent-host builds and toolchain/native assessment; multi-day rich-history/Internet attack testing; owner-controlled production signing and update provenance; independent operators/miners/bootstrap; monitoring/incident/backup drills; coordinated reviewed genesis/history and launch policy. These are incomplete, not inferred from local tests.

All runs use new var/m15-* or var/test-* directories and excluded evidence/m15. Personal wallet, phone, node/gateway, OS trust, firewall/router and public networking remain untouched. No purchase, publication, store upload or public mining is authorised. No independent audit or global readiness claim.

## Findings, fixes and current evidence

M15-01 (high availability, fixed locally): the first rich run stalled after33 payments. Per-transaction inventory and unnecessary per-transaction chain sync caused honest peers to exceed their own128-frame/10-second limit and be cooled down. Transaction announcements now coalesce into32-ID batches. Outbound delivery uses monotonic sliding96-frame/3MiB per10-second budgets, bounded64-frame/4MiB application-plus-socket queues and drain backpressure. Incoming128-frame/4MiB limits are retained and receive epochs reset on data, avoiding late maintenance-tick false positives. Requested object bodies are loaded lazily from at most64 queued identifiers; local block windows are4 versus32 transaction requests. Block requests allow45s for bounded byte pacing; tx/sync/partial deadlines stay15s. A shortened focused run and the unchanged side-fork/wallet assertions pass. The permanent five-process relay regression passed1/1 in37.880s. The initial sync and mock-socket regressions were repaired, not removed.

M15-02 (native build security, remediated in the current observed build): historical checksum records were insufficient to classify exposure. The first full observation captured53 configurations/245 selected components and revealed11 current matches: detached auxiliary Guava/Compress/HttpClient/Bouncy Castle dependencies and a JSON-java unit-test dependency. Exact public Gradle component metadata rules update existing auxiliary edges; ordinary test/lint resolution rules update direct test dependencies. No vendor code is edited or library injected into wallet runtime. The first incoming-constraint approach failed on read-only AGP collections; its failed build is retained. Supported metadata rules then passed241/241 tasks in2m36s, strict verification and release lint. A complete paginated OSV re-query of633 current-plus-checksum components found0 matches among233 currently selected modules and102 matches on retained historical-only coordinates. All58 advisory records and historical matches remain visible; the unfiltered audit deliberately exits1. Shaded libraries/SDK/JDK/OS/iOS/native safety remain incomplete assessment scopes.

Full core70/70 passed50.208s; app24/24 passed33.726s after the runtime repair. The final600-second rich run is still in progress until its recorded status says passed; intermediate600-second attempt reached the transfer target but failed the old fixed15s initial-sync harness deadline. Fresh-sync budget now scales with height and enforced transfer rate; ordinary20-block partition/round convergence keeps its15s target. Final qualification hashes the runtime source and harness at start/end and fails if they change. After the frozen run passed, brace-only harness lint corrections and unique evidence filenames were applied; core runtime bytes stayed unchanged. Intermediate evidence is not counted as final qualification.

Commands from the root with pinned Node26.13.1:

    node --test test/*.test.mjs
    node --test apps/test/*.test.mjs
    node tools/rich-soak.mjs --seconds 600 --width 16
    node tools/fuzz.mjs --seconds 60
    node apps/mobile/tools/native-sbom.mjs --full-observation
    node apps/mobile/tools/native-exposure.mjs

For a fresh native inventory, set the documented JDK/SDK environment and run from apps/mobile/android:

    gradlew.bat --no-daemon --no-configuration-cache --max-workers=2 --rerun-tasks -I ../tools/full-inventory.gradle :app:assembleDebug :app:bundleRelease :app:testDebugUnitTest :app:lintRelease :app:assembleDebugAndroidTest

Raw build, advisory, failure, fuzz and soak evidence remains under excluded evidence/m15 and var/m15-*. Production signatures/device installs/public deployment are not part of these runs.

## Completed local qualification

The final frozen-source run passed: 285 blocks, 4481 signed transfers, 4 forced node crashes/restarts, 14 malformed connections and 4780 independently modelled live outputs. Workload ran at least600s; total including startup, sync and replay was690.114s. Max measured nodeRSS170479616 bytes; queued bytes8145; fresh-genesis sync25.338s; six stopped-node restart/full-replay/oracle comparisons35.659s. Independently expected supply1425000000000 grains; every owner balance/outpoint matched on all6 nodes. Source remained unchanged throughout the run (SHAb52c37a0f944460bc356e584d3d4e7df89b53890316d2015eb45438358d068cb). This is a ten-minute single-host Regtest qualification, not multi-day Internet/public operation.

Fuzz60.012s/1136350 executions/0 findings, no sanitizer/coverage guidance. Repeated real CLI demo passed shorter height9/work163 over height13/work126 in3.552s, fresh sync1.092s,500CRN supply, restored/rescanned wallet agreement. Separate unsigned Windows candidate125-file/current-source/hash/launch/RPC and generic Android signature/AAB/UI/permissions checks pass. Android APK/AAB bytes match M14 because changes are to build/test tooling rather than app runtime. New Windows directory/ZIP uses m15-qualification; native copies are under apps/release/mobile/0.3.1-m15-qualification.

Core source is now0.1.0-rc.3, wallet0.3.1 qualification revision; consensus version/genesis/network identities are unchanged. Final strict checks, reviewed checkpoint, clean-source reproduction and source/artifact checksums are recorded in dist/M15_RELEASE.json. Current app/module release dependency graphs are unchanged; packaged runtime61 modules,129 selected buildscript modules and233 total observed selected modules are separately scoped. The public native exposure summary is apps/mobile/NATIVE_EXPOSURE.json.

External gates remain: independent security/native/build review; unexecuted Linux/macOS/iOS/device/hardware and independently rebuilt toolchains; multi-day/Internet/rich-history assessment; controlled signing/update infrastructure, real independent operators/miners/bootstrap/monitoring, and a reviewed coordinated genesis/history/public-launch decision. The local fixes and measurements do not satisfy those gates.
