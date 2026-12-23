# Raydium AMM v4 before recorded CPI heights

[`amm-v4-192670341.pb.gz`](amm-v4-192670341.pb.gz) contains one complete
[mainnet transaction](https://explorer.solana.com/tx/5978CUotXSC8p3AUwuRYuMq6eCvERcutouz4yQToSJDtyhFvbGNL9aRT1mC7hTGYZfnaRb21axEJmJJk6N1hcR9b)
from the finalized Solana Firehose block at
[slot 192670341](https://explorer.solana.com/block/192670341).
The block hash is `6PWy3cAza52rDdVXALTZ6pfjk3HN7fCd3JRV6QFGfnAh`.

Decode the original `sf.solana.type.v1.Block`, keep transaction 569 of 639
(zero-based) and all block metadata, then serialize deterministically and
gzip with mtime zero. The transaction retains its original signatures, keys,
instructions, runtime logs and balances. Its index in this selection is zero.
Both SHA-256 digests cover uncompressed protobuf bytes.

| Source | SHA-256 |
| --- | --- |
| Finalized full block | `8aaf57c6adbf063b921182517d1aca24832411d09250b0de1b7b3f567f33c15d` |
| Selected transaction block | `2b47c03c1c4b91afdee377628d46bb34831008bd49874c5b5a994d8d8fc37aaa` |

Outer instruction 4 is `Initialize2` for pool
`B7DVswJuQk7UQmPPnjpL7WS2Vym9srAHh1WGu3kPu5QS`. The typed instruction
supplies the pool identity. Its invocation opens at log 10 and succeeds at
log 114. All 37 inner instructions belong to this outer instruction and
lack recorded stack heights. The 119 log lines match the entire instruction
walk. Inner indices 30 through 33 execute at depth 3 and all others at
depth 2. The test adds those heights to a separate in-memory control.

The initializer defines coin then pc order. Both vaults also appear with
the same mints in the post-transaction SPL balances. The second asset uses
the wrapped SOL token account.

| Role | Mint | Vault |
| --- | --- | --- |
| Coin | `8yJ15ee2AUQmwbWPxXLTTeBTzyMGn4MtSRKMqVHw1J1G` | `GCA6YEzYiFdTCc2JThfydyxEiH7198B3jR9vCEbRBApP` |
| PC | `So11111111111111111111111111111111111111112` | `3LhbwmsDbK1bU2ND8nV9N1K35W59shpW1UUdnG8MRCPd` |
