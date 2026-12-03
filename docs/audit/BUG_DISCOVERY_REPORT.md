# Confirmed defect register

| ID | Severity | Root cause and reproduction | Correction and regression |
| --- | --- | --- | --- |
| NET-01 | High reliability | An offered block body held beyond the batch deadline closed a responsive TCP stream. | Separate body progress from transport liveness. `slow_block_delivery_keeps_transport_and_recovers_without_reconnect` delays a genuine block while sending normal control messages on an isolated stream. |
| NET-02 | Medium | Two equivalent local sources each provided the same block prefix. The before-change run read almost twice as many payload bytes. | Reserve ordered prefixes across active sessions and increase the bounded request window. `tools/measure-sync.ps1` uses the same archive and verified tip for comparison. |
| APP-01 | Medium | A routine Android Network status response replaced the complete view tree even for identical status. | Update existing fields and selected card in place, preserve scoped lifecycle, and reuse Home recent rows. JVM and package checks are separate from physical frame profiling. |
| RPC-01 | Medium | History values from a selected endpoint bypassed the monetary and collection limits used for balances. An Android client could spend disproportionate UI time parsing an oversized signed value. | Validate canonical integer grains, page shape and IDs at the shared client boundary. Test exact cap, one extra grain, signed zero, invalid cursor, duplicate rows, and oversized input. |
| SYNC-01 | Medium usability | The node reported local height without telling clients whether it was waiting on peers or requesting bodies. | Share per-session synchronization evidence through local and wallet status. Leave network-wide progress unknown. |
| APP-02 | Low | The narrow Desktop Network fixture showed a historical peer count and next-block work as current when the endpoint was offline. | Mark the count as last-known and hide offline work estimates. Rebuild and recapture the narrow light and dark fixtures. |

These findings came from transport lifecycle tracing, profiling repeatable workloads, tracing refresh callbacks into the view system, and comparing the validation paths for balance and history. Additional results and open measurements are linked in [the audit](AUDIT_REPORT.md).
