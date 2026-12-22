# `spl-transfers`: native SPL transfer projection

`spl_transfers::project` validates a complete Solana block and returns its SPL
token operations, each with its original position. It needs no Substreams
runtime, store, network access or protobuf runtime, so Pinax Streams and
Firehose Parquet can call it on blocks they already decoded. The
[`spl_transfers`](../transfers-substreams) Substreams package is a thin wrapper
over the same function, and `spl-token-common` (the `spl_token` packages) uses
the same instruction decoder.

```toml
spl-transfers = { git = "https://github.com/pinax-network/substreams-svm", rev = "<rev>" }
```

```rust
// Current substreams-solana-core 0.16 / Buffa model; no re-encode.
spl_transfers::block_view_buffa!(fn view_block, substreams_solana_core::pb::sf::solana::r#type::v1);

let projection = spl_transfers::project(&view_block(&block)?, spl_transfers::Coverage::TRANSFER_CHECKED)?;
// projection.clock: slot, parent_slot, hashes, optional block_time, transaction_count, coverage
// projection.operations: execution-ordered `Operation`s
```

## Records

Every validated block yields a `Clock`, even with no operations. Each
`Operation` carries:

| Field | Meaning |
|---|---|
| `transaction_index` | Index in the block, votes and failed transactions included |
| `instruction_index` | Outer (top-level) instruction index |
| `inner_instruction_index` | Index among the inner instructions of `instruction_index`; `None` for an outer instruction |
| `stack_height` | Recorded height of an inner instruction; `None` for outer ones |
| `signature` | First transaction signature (64 bytes) |
| `program`, `kind` | `Token` or `Token2022`; `Transfer`, `TransferChecked`, `MintTo`, `MintToChecked`, `Burn` or `BurnChecked` |
| `amount` | Exact raw `u64` in base units; zero is kept |
| `decimals`, `mint` | From the instruction: checked kinds carry decimals, and every kind except unchecked `Transfer` names the mint |
| `source`, `destination` | Token accounts; `None` for a mint's source and a burn's destination; self transfers are kept |
| `authority`, `extra_accounts` | The signing owner, delegate or mint authority, and the accounts after it |
| `source_owner`, `destination_owner` | Owner wallets recorded in the transaction's token balances (pre entry, else post entry); `None` when unrecorded, e.g. for an account created and closed within the transaction |

Keys and hashes are raw bytes; encode them as case-sensitive base58 at the edge.
Operations are ordered by transaction, then outer instruction, each outer
instruction followed by its inner instructions.

## Coverage

The projector only considers transactions that succeeded. An inner instruction
can still fail inside a successful transaction. Use the opt-in projection below
to distinguish confirmed invocations. Each clock records the requested coverage.

| `Coverage` | Adds |
|---|---|
| `TRANSFER_CHECKED` (default, empty params) | Classic Token program `TransferChecked` in top-level instructions |
| `token_2022` | Token-2022. Amounts are the requested ones; withheld transfer fees are not deducted |
| `inner_instructions` | Inner (CPI) instructions |
| `unchecked_transfers` | Unchecked `Transfer`. The instruction omits the mint and decimals |
| `mint_burn` | `MintTo`, `MintToChecked`, `Burn`, `BurnChecked` |
| `ALL` (`all`) | Every class above |

The first scope is narrow. In mainnet slots 350000001–350000040, top-level
classic `TransferChecked` produced 0–13 operations per block against 343–809
under `ALL`; most transfers happen inside CPIs. Native SOL transfers are out of
scope.

## Optional account resolution

`project_with_accounts` keeps each operation and its original position. It
adds invocation status and optional source and destination identities, each
with an owner, mint and evidence. This is a native API only. The original
`project` and Substreams wire records keep their existing behavior.

The caller must provide exact invocation evidence from the **same complete
block**. Transaction success alone cannot prove every inner call committed.
For a Buffa block, use [`common::invocation::prove`](../../common/src/invocation.rs)
from the same revision, with `common` default features disabled for native use.
Cache the trace per transaction because the resolver checks account lifetimes
before looking up the operation positions.

```rust
use common::invocation::{prove, InstructionPosition, InvocationOutcome};
use spl_transfers::{project_with_accounts, Coverage};

let view = view_block(&block)?;
let mut traces = std::collections::HashMap::new();
let result = project_with_accounts(&view, Coverage::ALL, |index, position| {
    let trace = traces.entry(index)
        .or_insert_with(|| prove(&block.transactions[index as usize]))
        .as_ref()?;
    let key = InstructionPosition {
        instruction_index: position.instruction_index,
        inner_instruction_index: position.inner_instruction_index,
    };
    match trace.evidence.get(&key)?.outcome {
        InvocationOutcome::Succeeded => Some(true),
        InvocationOutcome::Failed => Some(false),
        InvocationOutcome::Unknown => None,
    }
})?;
```

- Count executed transfers only when `row.succeeded == Some(true)`. Evidence
  must cover every ancestor. Failed or unknown calls retain their candidate
  positions with both identities and both operation owner fields empty.
- `AccountBasis::Snapshot` uses compatible pre/post token balances within
  one lifetime. `AccountBasis::Initialization` identifies the successful
  `InitializeAccount`, `InitializeAccount2` or `InitializeAccount3` and the
  later `CloseAccount` position if present. This covers temporary accounts,
  including wrapped SOL, and repeated close/reopen cycles for both SPL
  token programs. Lifecycle checks include inner calls even when coverage
  selects outer transfers only.
- A missing or inconsistent identity stays empty. An unproven or malformed
  lifecycle, conflicting balances or an owner change withholds the
  affected account for the whole transaction. The only admitted
  `SetAuthority` variant sets or clears the close authority. It requires
  a successful invocation and a complete payload. It never supplies an owner.
  See [SPL Token](https://docs.rs/spl-token-interface/latest/src/spl_token_interface/instruction.rs.html#878)
  and [Token-2022](https://docs.rs/spl-token-2022-interface/latest/src/spl_token_2022_interface/instruction.rs.html#1286).
  No account history crosses
  transactions. A token account owner may be a program address. Neither the
  signing authority nor the fee payer substitutes for the owner.
- On unchecked transfers, read `row.source` and `row.destination` for
  observed mints. The original `row.operation.mint` and decimals stay empty.

## Validation

`project` and `validate_block` reject malformed input with a `ProjectError`
instead of panicking or attributing a wrong account:

- `blockhash` and `previous_blockhash` must be base58 32-byte hashes.
- `parent_slot` must be below `slot`, so skipped slots are accepted.
- `block_time` is optional but never negative; it is never synthesized.
- Every transaction needs its message, header, meta and 64-byte signatures consistent with the header.
- Successful transactions also need:
  - 32-byte keys, at most 256 resolved keys;
  - loaded address counts equal to their address table lookups;
  - in-bounds program, account, inner-instruction-parent and token-balance indexes;
  - well-formed amount-moving token instructions, which the token programs would otherwise have rejected.
- Failed transactions are never projected, so their instruction-level indexes are not checked.

## Protobuf models

The projector works over `model::Block`, a borrowed view, rather than a
generated type. The native crate has no protobuf or Substreams dependency.

- `block_view_buffa!` reads the current `substreams-solana-core` 0.16 model and
  returns `Result<model::Block<'_>, UnsupportedMessage>`. Message presence is
  explicit: absent messages never become Buffa's default instance. Coverage is
  legacy, v0 and v1 messages:
  - a v0 message must not carry inline transaction configuration;
  - a v1 message (`version: Some(1)`, `versioned: true`) is covered with or
    without its inline compute budget (`transaction_config`), which no
    projection reads. It must have no address table lookups: every v1 account
    is a static key.
  - An explicit version above 1, contradictory version metadata, a v1 message
    with lookups, or inline configuration on any other message rejects the
    block with its original transaction index, including when that
    transaction failed.
  - An unset version with `versioned: true` remains supported for older
    producers' v0 messages.

  Native projection (`project`) and the `spl_transfers` package use this
  fail-closed adapter. About 40% of mainnet transactions are v1 messages since
  October 2026, so before v1 was covered this adapter rejected nearly every
  current block.
- `block_view_buffa_lenient!` is for production Substreams modules that must
  not halt on a message shape this crate does not cover. It returns the full
  view, so original indexes are unchanged, plus the transactions
  `block_view_buffa!` would reject. The caller skips those transactions and
  validates the others with `validate_block_except`. `spl-token-common`
  (`spl_token`, `spl_token_2022`, `svm-transfers`) uses it and logs each skipped
  transaction; malformed supported transactions still fail the block.
- The existing `block_view!` still accepts Prost `Vec<u8>` and `bytes::Bytes`
  models, with its original infallible view signature. Older generated models
  do not expose the newer version/configuration fields; callers must establish
  legacy/v0/v1 coverage before using a model that cannot represent them.

Neither adapter encodes or copies byte fields. `buffa_model` and `bytes_model`
compare borrowed fields and projections on the pinned blocks. The older Prost
model is a development dependency only, retained for compatibility tests.

The Substreams wrapper uses SDK 0.8, Solana core 0.16 and Buffa 0.9.2. Its output
types are exported through `spl_transfers_substreams::pb` and come from the
shared workspace bindings, generated from the canonical
`proto/v1/spl/spl-transfers.proto` with `make -C proto protogen`. The protobuf
package, field numbers and output bytes are unchanged; `wire_compatibility`
checks 16 pre-migration output hashes. A release
WASM still requires rebuilding and repacking after any source change; previous
live evidence applies to the revision that was tested.

## Tests

`cargo test -p spl-transfers -p spl-transfers-substreams -p spl-token-common -p svm-transfers`
runs against four complete 2025 mainnet blocks in `tests/fixtures` (see its
README):

- success and failure transactions, including failed `TransferChecked`;
- a top-level zero-amount transfer, plus inner self transfers;
- mints from loaded (ALT) addresses, and temporary accounts;
- Token-2022, and skipped slots.

A fifth, current block (`tests/fixtures/rpc`, slot 461335700) has 132 v1
messages among 314 transactions. It is re-encoded from public JSON-RPC, not
provider bytes; it pins v1 admission: 296 operations under `ALL`, 59 of them
from v1 transactions, the same through the `spl_transfers` package and
`spl-token-common`.

Mutations of those blocks cover:

- malformed indexes and loaded addresses;
- truncated token instructions;
- missing block time and empty blocks.

Pinned records were cross-checked with Solana JSON-RPC `getBlock` and
`getTransaction`. The parity tests compare:

- the native projection with the Substreams module body;
- with the `spl_token` module's transfer records;
- with the `svm-transfers` rows.
