# Orca Whirlpool historical creation transactions

Each file is one complete public Solana mainnet transaction in its original
finalized Firehose block metadata. To reproduce a capture, verify the full
`sf.solana.type.v1.Block` digest and transaction signature, retain only the
listed transaction and omit the 1,514 unrelated block rewards in the V1
slot 128298539 sample. Serialize deterministically and gzip with mtime zero.
The transaction bytes, all signatures, balances, logs and optional inner
heights are preserved. All three signatures on each source transaction
were checked against the signed message. The local transaction index is
zero. Source indices below are zero-based, with outer.inner notation for CPI.

| File prefix | Slot | Transaction index / count | Position | Tick spacing | Pool |
| --- | --- | --- | --- | --- | --- |
| `v1` | 128298539 | 1065 / 1777 | 0 | 64 | `AiMZS5U3JMvpdvsr1KeaMiS354Z1DeSg5XjA4yYRxtFf` |
| `v2` | 268556215 | 681 / 762 | 0 | 1 | `9tXiuRRw7kbejLhZXtxDxYs2REe43uH2e7k1kocgdM9B` |
| `v2-nested` | 312187251 | 974 / 1611 | 2.2 | 32896 | `BSddxwYW73as8852ZTHRH13pbZEmZ96NBjayc5mSVtkZ` |
| `v1-tier-conflict` | 222646620 | 131 / 3943 | 0 | 2 | `HZsTF6VHdQy2W6cfEEqqpoTFKocx7Ch5c4TnWucXkAYv` |

The three positive captures lack `PoolInitialized` event logs. The proof
is the committed initialization, its own pool and vault allocation calls,
the matching token initializations, and the resulting vault balances.

* `v1` has no recorded inner stack heights or token program IDs in the
  post-token balances. Both vaults use SPL `InitializeAccount`.
* `v2` uses Token-2022 for the first vault and SPL Token for the second.
* `v2-nested` has an initializer at outer 2, inner 2. Its five direct
  children are inner indices 3 through 7. Other proxy calls are siblings.
* `v1-tier-conflict` is a successful historical creation with tick spacing
  2 and the spacing-8 fee tier in the same configuration. This intentional
  negative case guards against silently relaxing the fee-tier check.

| File prefix | Source block SHA-256 | Selected block SHA-256 |
| --- | --- | --- |
| `v1` | `44eed4d394fef592e899f6480f7350ec4552487f0ea261c86e5fa9a1daa03667` | `308ab88f8ef12a239f9a75b0baea9397bc40ee34b702e5ede76af14b1b76b80c` |
| `v2` | `c75e88321059fd4212c4ded1d840afb299480a031d4239bac79d91c7d1d05308` | `17ebd7a690909b4e941a7e5e8e489dd6e73c6e0101ace892fac08b458c0b0065` |
| `v2-nested` | `36b29d519aeaa903585cb695bc1d4e1ea167161fcfa20226ff617ad147dc7c01` | `13a5e3891c3c7c98c3db210ae0c2574a59d76b2486b96b888875bf4894b8e3e9` |
| `v1-tier-conflict` | `54ed0e0f3396d771adb2e98f24783c139cdcbb7fc610246bef5be112b9885823` | `0bac6c7e65dbb0556ddd655cc23ecba82a59907fb769f1e5b6d2b8cde426646d` |

Both digests cover uncompressed protobuf bytes.

| File prefix | Block hash | First signature |
| --- | --- | --- |
| `v1` | `FtyiLT2sTZqao4y3kWWct7snkbJwPnd4t2wQ6GdhjWdz` | [`54c7YEPozEBj2nL85iab1sntP9XNtXf62WD3N44vSHkb6BPyNPkgpMpyqzX5Qn9pKxzQZTcKpPKwDQuAZUTzhzYn`](https://explorer.solana.com/tx/54c7YEPozEBj2nL85iab1sntP9XNtXf62WD3N44vSHkb6BPyNPkgpMpyqzX5Qn9pKxzQZTcKpPKwDQuAZUTzhzYn) |
| `v2` | `E2dFHn9MeXJeCHFVehgZYkRhytBV3FawpnirSxnygbSr` | [`5mHYqzH2pcqeR5oJvDAARWrfA8mXbaEZ5eBzavNRzcLTfMzBxXGsUUrt8dYfgGvXseJ6yWYX3ScJfK9LrK5WLjXD`](https://explorer.solana.com/tx/5mHYqzH2pcqeR5oJvDAARWrfA8mXbaEZ5eBzavNRzcLTfMzBxXGsUUrt8dYfgGvXseJ6yWYX3ScJfK9LrK5WLjXD) |
| `v2-nested` | `28p6CrGLVXNLYzJcuSZLWAexivmjvDLTaoM328Lr2Puv` | [`2MLSxGjEkTDhSjqvegKyQ5n7dCs8rMKiTrBzjzvK7n7WSAWsapbnProhodbeV78Y4K5kwoTkarffWMcmcKbMzovY`](https://explorer.solana.com/tx/2MLSxGjEkTDhSjqvegKyQ5n7dCs8rMKiTrBzjzvK7n7WSAWsapbnProhodbeV78Y4K5kwoTkarffWMcmcKbMzovY) |
| `v1-tier-conflict` | `4wyS8rwqpcdpzUs1q16fn1xEhf33DMb9JqpW2akyKPwU` | [`2vvQgSBjtNfjjTHYGRiGNfiQoXHg2EgYcTbTK6mYDkvANVSC5HKuBB3ag9Jr4go1N8v1yDFXTFsgfdwRRrEPTXJf`](https://explorer.solana.com/tx/2vvQgSBjtNfjjTHYGRiGNfiQoXHg2EgYcTbTK6mYDkvANVSC5HKuBB3ag9Jr4go1N8v1yDFXTFsgfdwRRrEPTXJf) |
