# Arithmetic and numeric boundaries

| Area | Representation and bound | Evidence |
| --- | --- | --- |
| Subsidy and supply | u64 grains with a 3,700,000,000,000,000-grain cap. Checked shift domain and integer epoch allotment | `tests/issuance.rs` compares every positive height with an independent u128 calculation, then checks termination and u32 maximum. |
| PoW, ASERT and work | Canonical 256-bit targets, signed time intermediates, integer ASERT and wide cumulative work | `tests/consensus.rs` genesis and target vectors and `tests/system.rs` shorter greater-work branch. |
| UTXO and fees | Amounts parsed as unsigned grains, aggregates bounded by the monetary cap, integer fee products or widened pre-rounding arithmetic | `src/ledger.rs`, `src/fees.rs`, independent `tests/model.rs`, and exact-grain wallet and coinbase fixtures. |
| Mempool and wallet balance | Disjoint accepted inputs and bounded byte budgets prevent aggregate overflow. Wallet review verifies value and input set before signing | `tests/mempool_stress.rs`, `tests/phone.rs`, `tests/wallet_workspace.rs`. |
| External history values | Signed canonical grain magnitudes, bounded page and cursor, unique transaction IDs | `rpc::history_response_tests::history_amounts_and_page_structure_are_bounded`. The formatter uses fixed-width integers. |
| Resource accounting | A bounded frame window, reserve for control traffic, and monotonic counter sampling | `wire::socket_tests::bulk_limit_leaves_control_capacity_without_increasing_ingress_allowance` and `src/traffic.rs` tests. |

The external node response boundary previously validated the top-level balance while passing history row amount strings through to the renderers. The Android formatter used unbounded `BigInteger` parsing for these strings. The shared client now validates both history entry points before rendering and rejects values outside the existing signed monetary units. Android rejects oversized input before parsing and formats the bounded magnitude with exact quotient and remainder. The subsidy and signature algorithm were not modified.

`tests/arithmetic.rs` uses an independently written `BigUint` division-and-remainder oracle. It checks seven rates across eight explicit sizes, including `usize::MAX` and values on either side of one kilobyte, then exercises 4,096 deterministic inputs. It checks parser failure and the effective rate's zero-byte and saturation behavior. `cargo test --locked --offline --test arithmetic` passed in debug, and the final release suite runs the same oracle alongside every-height issuance replay and the UTXO reference model.
