# Pump.fun bonding curve creation fixtures

Each gzip file holds a selected transaction from a finalized Solana mainnet
Firehose block. The container is an `sf.solana.type.v1.Block` with its original
block metadata. Projection reports transaction index zero in this selected
input. All source positions below are zero-based.

For each source slot, verify the full protobuf digest, decode the block, verify
the block hash and first transaction signature at the indicated index, then
remove every other transaction. Serialize deterministically and gzip with
mtime zero. The selected transaction's signatures, message, accounts, execution
metadata, logs and inner instructions are unchanged. Both digests below cover
uncompressed protobuf bytes.

Suffix and tail sizes count bytes following the three Borsh metadata strings
in the instruction and event respectively. The 12-account creation emits just
the log. Each other sample also has an identical event after the Anchor prefix
in the direct self-CPI at inner index 14. The 35-byte V2 suffix lacks a verified
layout and serves as a rejection case even though the transaction succeeded.
All four accepted captures use the associated token program's one-byte
`Create` instruction (`00`). The tests mutate only in-memory copies when
checking an incorrect account owner, allocation size, vault or event.

| File stem | Slot | Transaction index / count | Outer / log index | Accounts | Suffix / tail bytes | Expected |
| --- | --- | --- | --- | --- | --- | --- |
| `legacy-12` | 253858627 | 220 / 807 | 1 / 53 | 12 | 0 / 96 | accept |
| `legacy-14` | 267032258 | 342 / 1299 | 3 / 60 | 14 | 0 / 96 | accept |
| `v2-33-202` | 400286918 | 821 / 1199 | 2 / 56 | 16 | 33 / 202 | accept |
| `v2-33-252` | 472338811 | 68 / 146 | 1 / 54 | 16 | 33 / 252 | accept |
| `v2-35-252` | 482934359 | 92 / 363 | 2 / 56 | 16 | 35 / 252 | reject |

| File stem | Source block SHA-256 | Selected block SHA-256 |
| --- | --- | --- |
| `legacy-12` | `f74b6c608849838876497fc998c194c20ec1959ccbb7cc03eddd4193b1507e7c` | `8c922708f48c2b504863fa3022f007a45c29106a3f1664bee1f2e5cbe2e3109c` |
| `legacy-14` | `5878ca9ce0922bdf387d2dcfd02024cc63dba6a3ee3d48c4ae590b3478d6f4e9` | `1a63b5cbb716636e73820c2f9a2c3900bccf41697d638243d8db568f0b5ec534` |
| `v2-33-202` | `fc393a4679cfe89032a37c0b34ea600e4c9f48dc11b094b9bbf5b80ef6ad9598` | `c8216934e0d997cb835dfe068e8568e4d48a76fcb01b4bcab88caf75e20e1933` |
| `v2-33-252` | `7103012416f3e937ed70efb664ef7da8e3d6cbd80ea4caf82561857514fe7f1f` | `9ea4d0b976b3907787f2c29ac7d8ac688c1d99766994f2564293a598dea161f4` |
| `v2-35-252` | `b93b65d68421ba2da41cbea3d2810158a280799c4bc561561990e5d3e8ae9e30` | `b6604ecd2803560074233aa9cd172b3317f107867fc0c5c4b6f72f40c8462bd1` |

| File stem | Block hash | Signature |
| --- | --- | --- |
| `legacy-12` | `Ds3drTKuSvHvJ2EEDY9EAiAddAuAchdbQ6AoKg5E4s3K` | `51ShW3SU86FkW1a8Vj2MTPJ1E1TqbCzD4jo7eweX1HdNdZpQTLiJJqJpqDSHtAZtYf5LsENTfCvZpXXUL227jDqd` |
| `legacy-14` | `BRS58PeiXn83at24VFcRLWP2rLERFbnzYBW3ySpYVyrd` | `217VLBoeKKuUkZ6DFHArvxV4LZns8DW4cn9mfPmCSWyP2JD7diWETuPpSMzNZxLKX73GxcZKBXS9VXFVzpp9YUUd` |
| `v2-33-202` | `9HVpGPjLAZbXPmZXSHYFmaaoCM2qSaaMDnj6TAJhML11` | `5bEw2RWJHUFd9FEDgX3kKjLAC9uPBnF3ytddDyCZDBSUy4iRRZvxStgwvedrnJ8Q7RYVeoyGLi6yodyCYyM7iA9g` |
| `v2-33-252` | `BKqCEr59YrURqUwjc3STRKiwRzwzLiHPX2RYTPDHpeoi` | `477LjpWLZrkq3JKC1espHJ362Yeqfbn65VdqBq3CxMHVts6Emvm5dzFXaXcsJXZkWcJpygTKBKen57avpeaUvWGt` |
| `v2-35-252` | `8SXYkAwAvA6yksoLNxzcvr65moqQk5trBWqbdebqPz9o` | `5PVN5JeHGqT1LEvmtuF2YBCeHDGxp64nTTMhYK7xDfjuvXvmSGgt9DdwQS2kzNnnxDJgLgnm6f5THnXVZ2TzQatt` |
