<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
SPDX-License-Identifier: Apache-2.0
-->

# Lend8:Offers - Detailed Design Document

## 1. Scope & Context

The service owns the `offers` schema of the `lend8` database and the
`lend8:offers` service identity. It owns no platform infrastructure and no
other service's tables.

```mermaid
graph TD
    Caller -->|"user token via BFF"| Svc[Lend8:Offers]
    Svc -->|"FORCE RLS / offers schema"| PG[(lend8 database)]
    Svc -->|"outbox / POST /v1/produce"| Bus[Sentin8:Bus]
    Svc -->|"POST /v1/audit"| Sys[Sentin8:Sys]
    Svc -->|"verify token"| Auth[Sentin8:Auth]
    Svc -->|"step-5 policy"| Shield[Shield]
```

## 2. Runtime Architecture

- Listen port from `LEND8_OFFERS_PORT`; DSN from
  `LEND8_OFFERS_DATABASE_URL`.
- Boots on the platform `sentin8::shell`.
- Every mutating handler opens a transaction, sets the tenant context, writes
  the domain row, writes the outbox row and writes the audit event, then
  commits.

## 3. Data Model

`offers.offers` is indexed on `(env_id, mortgage_id)`, `(env_id, status)`,
`(env_id, lender_id)` and `(env_id, broker_id)`; `offers.offer_status_history`
records each status change.

Every table enables and forces row-level security on `env_id`; the handler
sets `sentin8_set_tenant_context($1)` on the transaction before the first
query.

## 4. API Surface

| Route | Purpose | Scope |
|---|---|---|
| `POST /v1/offers` | Post a lender offer against a deal | `lend8:offers:offers:write` |
| `GET /v1/offers` | List offers (deal, status, lender, broker filters) | `lend8:offers:offers:read` |
| `GET /v1/offers/posted` | List posted offers for a lender | `lend8:offers:offers:read` |
| `GET /v1/offers/received` | List received offers for a broker | `lend8:offers:offers:read` |
| `GET /v1/offers/{id}` | Read one offer | `lend8:offers:offers:read` |
| `POST /v1/offers/settle` | Settle active offers on a deal | `lend8:offers:offers:write` |

### Operator surface (SDUI)

| Page | Purpose |
|---|---|
| `overview` |
| `offers` |
| `offers/new` |
| `settings` |

Each page is served at `GET /v1/admin/ui/{page}`; its data endpoint is served
at `/v1/admin{endpoint}` and its form submit at `/v1/admin/{resource}`.

### Emitted events

| Event | Fires when |
|---|---|
| `lend8:offers:offer:posted` | An offer is posted against a deal |
| `lend8:offers:offer:settled` | An offer status settles |

## 5. Cross-Cutting Concerns

### Authentication

Every handler verifies the bearer token (or resolves a certificate workload
identity for M2M) then evaluates the Shield policy action for the resource. A
missing scope is `403`; a missing or invalid token is `401`.

### Tenant isolation

Every table enables and forces row-level security on `env_id`; the handler
sets the tenant context and binds `env_id` explicitly in every statement.

### Audit

Every mutating handler writes an audit event in the same transaction. The
shell pushes pending journal rows to `Sentin8:Sys` and retries on failure.

### Health and readiness

`/v1/health` returns status, service name, version and build hash.

## 6. Failure Modes & Recovery

| Situation | Behavior |
|---|---|
| Bus outage | Outbox rows persist and relay retries; no event is lost |
| Sys audit outage | Journal rows persist and the push loop retries |
| Database outage | Handler returns 500; no partial write survives the transaction |

## 7. Concurrency & Performance Model

- Reads are bounded (`LIMIT 200`) and indexed on the entity key.
- Mutating writes lock the target row (`FOR UPDATE`) where a transition is
  checked before it is applied.

## 8. Invariants, Insecure-Defaults Rejected, Unsafe Rationale

- An offer names the deal it bids on by reference id; the offers service never reads the mortgages schema.
- A posted offer starts `active` and is visible in both the lender's posted view and the broker's received view in the same transaction.
- The term and amortization must be positive and the interest and net rates must not be negative.
- Settlement moves every active offer on a deal to a terminal status (`accepted`, `declined`, `expired` or `cancelled`) and writes one history row and one event per offer.

## 9. Testing Strategy

- Unit tests pin the validation and rule set.
- Contract tests pin the SDUI surface and the OpenAPI document.
- The end-to-end suite drives the browser through the BFF proxy only.

## 10. Open Questions

- The provider integration for the related external account stays an operator
  choice resolved by credential reference.
