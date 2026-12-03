# Controlled performance measurements

Use `tools/measure-sync.ps1 -Exe BINARY -Archive FIXTURE -Blocks 96 -CreateFixture` for the first run. Preserve the archive and omit `-CreateFixture` in subsequent runs. Pass `-Sources 2` to test duplicate or competing service pressure with two equivalent archival copies. The timer stops when the follower selects the exact fixture tip. Replay is checked separately. TCP counts cover data returned through Cairn's socket wrapper and exclude packet headers and retransmissions. Status call times include subprocess startup on Windows.

The baseline was the sealed Windows node from the `f3cbf64` distribution. The workstation uses Windows 11 x64 with an Intel Core i5-8265U, eight logical CPUs and about 19.89 GiB of RAM. The fixture has 96 empty Regtest blocks and identical archive contents in each case. Background load can affect timing, so compare byte counts and convergence separately.

| Baseline check | Observed result |
| --- | --- |
| One source, initial synchronization | 2,956 ms, 32.48 validated blocks/s, 74,253 received bytes, 33,858 sent bytes |
| Two equivalent sources | 2,568 ms, 37.39 validated blocks/s, 148,475 received bytes, 67,716 sent bytes |
| Five nodes, 24 payments | 74.29 s, restored 24 CRN, all five chains replayed |
| Peer uptime | 108 of 108 samples connected, 120.28 s, 108 ms recovery after deliberate restart |

## Initial candidate runs

The initial eight-block candidate reduced bytes received from two equivalent sources by 49.8% to 74,489 bytes. Under concurrent build load the one-source and two-source sync runs took 11.38 s and 3.84 s. Repeated one-source samples also took more than 10 s. The final implementation requests the complete 16-ID locator window and retains the bounded egress policy. Use the final-package runs to evaluate the chosen implementation.

The initial candidate kept both peers connected in all 72 samples over 121.03 s. Restarting one peer took 189 ms to recover. A separate 30.79 s mixed-version run kept both peers in all 11 samples. The connection churn run completed 1,500 short connections after opening 40 stalled connections. It had zero connection timeouts, returned to two threads and 104 handles, and replayed an unchanged chain. The five-node synthetic workload restored 24 CRN and replayed all five profiles. Its 233.16 s elapsed time and 44,478,464-byte aggregate working-set peak were recorded under concurrent builds.

`cargo run --release --locked --offline --example measure_wallet -- NEW-DIR` ran 100 samples per mode with 64 UTXOs and a 50-row result. The combined wallet view returned in 22.335 ms median and 55.937 ms at the 95th percentile. Three separate RPC calls took 69.433 ms median and 128.052 ms at the 95th percentile. This compares the two available query strategies in the same working tree. It measures local RPC and server calculation.

`cargo run --release --locked --offline --example measure -- NEW-DIR 512` produced and durably committed 512 empty Regtest blocks at 13.43 blocks/s under build load. The resulting database used 1,118,208 bytes for 97,916 raw body bytes, and the reopened integrity digest matched after a 54.99 ms reopen. The timer includes nonce search and block assembly. All workloads were isolated and local.

## Final Windows node comparison

These are paired measurements of the sealed baseline and the final 16-ID Windows node on the same archive. All four followers replayed successfully and selected the same tip. The timing includes node launch and polling. Other builds were active on the host.

| Sources and build | Elapsed | Downloaded | Uploaded | Follower CPU | Sampled peak working set |
| --- | ---: | ---: | ---: | ---: | ---: |
| One source, baseline | 5,434 ms | 80,276 B | 37,125 B | 343.75 ms | 8,605,696 B |
| One source, final | 3,283 ms | 55,881 B | 13,905 B | 375.00 ms | 8,691,712 B |
| Two sources, baseline | 4,133 ms | 150,660 B | 70,058 B | 375.00 ms | 8,847,360 B |
| Two sources, final | 3,952 ms | 58,461 B | 14,258 B | 390.63 ms | 8,798,208 B |

The paired two-source run used 61.2% fewer inbound bytes. The one-source run completed 39.6% sooner. All four followers used a 561,152-byte database. The measurements cover a short empty-block loopback archive. WAN performance, public node uptime, and full Android render latency remain unmeasured.

The local authenticated wallet watch test delivered the pending update in 0.673 ms from the start of admission. The subsequent wallet view took 9.300 ms, and locally mining the confirmation and reading the new balance took 46.820 ms. These are individual samples through the service boundary.

The final 24-payment Windows workload restored 24 CRN and replayed all five profiles in 192.99 s under concurrent builds. Its 45,088,768-byte peak aggregate working set and 1,413,120-byte final database total are close to the initial baseline's 44,650,496 bytes and 1,413,120 bytes. End-to-end wall time increased in that run. The sync comparison above uses the paired, smaller fixture to separate background load and software effects.

A back-to-back rerun of the five-node workload with 12 payments took 37.26 s on the baseline and 37.08 s on the final build. Both restored exactly 12 CRN and replayed all five profiles. This comparison captured similar overall wall time for the two builds. See [measurement records](evidence/measurements.json) for the underlying relay, convergence, memory and disk samples.

During the 900.66 s final peer run, both target peers were present in all 702 samples. Recovery after the deliberate restart took 99 ms. The follower's sampled private memory changed from 2,678,784 to 2,433,024 bytes and handles from 228 to 227. The log includes one generic I/O classification during connection establishment. Its exact cause remains unresolved. The long-lived session survived until intentional shutdown. A 15-minute loopback check leaves longer soaks and Internet-path behavior unmeasured.
