# Native projection fixture

`solana-mainnet-350000026.pb.gz` is the unchanged complete Firehose protobuf block
already committed in public [PR #225](https://github.com/pinax-network/substreams-svm/pull/225)
at `3de4050e4bd6febfeca526281181d1ec3e23307c`, copied for a self-contained test on
main. No additional provider request was made for this change.

- Slot: 350000026; 1444 original transactions.
- Decompressed SHA-256: `ec6e4f3c1805034babeee7e35498989f73224a8419903e164eaf0703fe760969`.
- Original capture date: 2026-10-11; source provenance and RPC cross-checks are in
  `spl/transfers/tests/fixtures/README.md`, which holds the same file.
- Existing `map_events` on unmodified main `e7af0dc108ea4cd0105dc16eda9782376141abb2`
  emits 156 transactions / 231 swaps. Encoded protobuf output SHA-256:
  `c1e611c718878724d851e446c0a13bec1b28e682ebf99e2ab7b4a2d221b78218`.
- The baseline hash was captured by running main's unchanged decoder/module body
  natively; only its WASM-export macro was disabled for the host build. The new
  native API and wrapper body both reproduce it.

These rows retain all existing decoder limitations. The five Meteora DLMM rows
with proven instruction-event invocation success and matching immediate-parent
context establish the evidence path on this block; they do not qualify all
Solana swap coverage. A separate mutation test keeps a caught failed swap's stale
FIFO row unchanged while leaving its context explicitly unverified.

## Execution order and log-row attribution

`native-execution-coverage.txt` is the per-protocol summary asserted by
`native_execution_tests::real_blocks_attribute_log_rows_without_changing_legacy_output`
over this block and the three other pinned blocks under
`spl/transfers/tests/fixtures/` (349019252, 350000009, 350000010). The same test
pins each block's encoded legacy `map_events` output SHA-256, captured from
unchanged main `3760f70`. The file's `#` header defines its columns: total rows;
rows with a proved `invocation`; log rows; log rows with a proved `invocation`;
rows with a verified context; rows with an execution ordinal; rows inside an
aggregator route. For a log row, `invocation` names the writer of its evidence
line, not proof of association; only the verified column counts proven
pool/user/amount association (DLMM, DAMM v2, Pump.fun and Pump AMM instruction rows,
and Orca, Raydium AMM v4/CLMM/CPMM and Meteora AMM log rows here). Every
row on these blocks was attributed and every transaction had a proved order.

All 97 Pump.fun and 436 Pump AMM rows in these four blocks have an independently
rebuilt parent context. Their encoded legacy rows are unchanged. Synthetic
cases exercise buys, exact-input buys, sells and accidental matches from
stale pending trades, missing event evidence and caught failures. Verifying
the parent does not establish a user's net transfer amount.

No Jupiter v4 or OKX summary row is decoded on these blocks; their invocations
appear only as routes enclosing venue rows. Summary attribution, OKX
verification, route sharing with the venue leg and the count-once rule (on
nested routes, and on an unverified OKX summary leaked into another route) are
covered by synthetic fixtures that run through `project()` in
`native_execution_tests`. These counts describe four blocks, not live coverage.

## Raydium Launchpad

These two additional single-transaction captures exercise fee and migration
limits separately from the four-block summary. Each keeps the original
transaction, metadata, keys and logs. The first call is a Token-2022 sell
with a smaller credited input than the requested amount. The second is a
nested buy capped at migration. The projected amounts are the curve amounts.
Both transactions have a successful immediate parent for the event.

To reproduce, decode the finalized Firehose block, keep just the indicated
zero-based transaction, retain the block fields and serialize the protobuf
deterministically. Compress with gzip using mtime zero. Hashes below cover
the uncompressed block bytes. Both original signatures were verified.

| Slot | Transaction | Original SHA-256 | Selected SHA-256 |
| --- | --- | --- | --- |
| [483344400](launchpad-483344400-selected.pb.gz) | [278](https://explorer.solana.com/tx/CU2EGczVRFpiENYNyDAebdbz4bwV8PbXArzMeuy1X824vBVaGYDZugTdxDsp4Xac6Kaxbx8Q47NFyhW7dYLZmwC) | `ecdf01364974c591974150709ec591d0620f1f7e8a9f40ac1b515abac7cd3c51` | `225293930458b1c1cc1fc21597a101042f1e19e83d49249e607367cba77347f9` |
| [483843987](launchpad-483843987-selected.pb.gz) | [330](https://explorer.solana.com/tx/2xM2ZRxHdDeSVFxWciJjPxMEzP8G6CVwLACGRsjM5DtwK4WVspFYqnFq7rRz3CAc5ZvxmcqjXr9LxqPGNXWB19rD) | `2e0eddf5ea17366e292e7c83de11a710e32a589f22d477daad89b9aab800ed63` | `f580b545748df1b4c586cdd778cbf6536e521ad15f6a6957f2dde6ac6b86a389` |
