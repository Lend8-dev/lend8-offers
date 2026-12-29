<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
SPDX-License-Identifier: Apache-2.0
-->

# Lend8:Offers - received and posted offers, rate composition and offer status settlement.

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

## 1. Summary

Received and posted offers, rate composition and offer status settlement. The service owns the `offers` schema of the `lend8` database, the
`lend8:offers` service identity, and one PostgreSQL role (`lend8_offers_service`).

## 2. Motivation

A mortgage marketplace connects a borrower, a broker and a lender who each see
a different slice of the same deal. Keeping this slice behind one schema and
one service means its reads and writes are isolated, its invariants are checked
in one place, and its changes ride the Bus rather than a synchronous call.

## 3. Architecture & High-Level Design

```mermaid
graph TD
    Caller -->|"user token via BFF"| Svc[Lend8:Offers]
    Svc -->|"FORCE RLS / offers schema"| PG[(lend8 database)]
    Svc -->|"outbox / POST /v1/produce"| Bus[Sentin8:Bus]
    Svc -->|"POST /v1/audit"| Sys[Sentin8:Sys]
    Svc -->|"verify token"| Auth[Sentin8:Auth]
    Svc -->|"step-5 policy"| Shield[Shield]
```

The service owns no platform infrastructure. Identity, authorization, events,
storage, scheduling and notifications come from the Sentin8 platform services.

## 4. Key Traits and Data Structures

- Tables: `offers`, `offer_status_history`.
- Every table carries forced row-level security on `env_id`.
- Every range or status rule lives in the handler validation and the schema
  CHECK constraints.

## 5. Internal Implementation & Invariants

- An offer names the deal it bids on by reference id; the offers service never reads the mortgages schema.
- A posted offer starts `active` and is visible in both the lender's posted view and the broker's received view in the same transaction.
- The term and amortization must be positive and the interest and net rates must not be negative.
- Settlement moves every active offer on a deal to a terminal status (`accepted`, `declined`, `expired` or `cancelled`) and writes one history row and one event per offer.

## 6. Operations & Service Contracts

- `GET /v1/health` returns status, service name, version and build hash.
- `catalog.json` at the group root lists the service for the captain catalog.
- `service-registration.json` carries the service identity and telemetry
  property; the binary's `--print-registration` emits scopes, SQL migrations,
  PostgreSQL role, policy set, admin UI and OpenAPI for `sentin8-cli vertical
  init` and `vertical enroll`.

## 7. Development

Build through the group or service Makefile wrappers (`make build`,
`make test`, `make openapi`).

## 8. Unresolved Questions / Future Designs

- The exact provider integration for the related external account stays an
  operator choice resolved by credential reference.
