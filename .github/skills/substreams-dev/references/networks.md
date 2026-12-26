# Supported Solana Networks

Solana networks supported by Substreams, derived from [The Graph Networks Registry](https://networks-registry.thegraph.com/TheGraphNetworksRegistry.json).

## Solana Networks

| Network ID | Description |
|-----------|-------------|
| `solana` | Solana Mainnet |
| `svm-mainnet-beta` | Solana Mainnet Beta (used in postgres sink manifests) |
| `svm-accounts` | Solana Mainnet (Accounts data) |

## Manifest Usage

```yaml
network: solana
```

## Endpoints

| Network | Endpoint |
|---------|----------|
| Solana Mainnet | `solana.substreams.pinax.network:443` |

## Authentication

All Substreams endpoints require authentication:

```bash
export SUBSTREAMS_API_KEY="your-api-key"
# Or a JWT
export SUBSTREAMS_API_TOKEN="your-jwt"
```

Create an API key, or a JWT, at [app.pinax.network/keys](https://app.pinax.network/keys). Existing API keys and JWTs from The Graph Market still work.
