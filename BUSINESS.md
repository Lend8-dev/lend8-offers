<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
SPDX-License-Identifier: Apache-2.0
-->

# Lend8:Offers - Business Requirements & Functionality

> Audience: product owners and business analysts. See [architecture](README.md)
> and [detailed design](DESIGN.md).

## 1. Business Purpose

Received and posted offers, rate composition and offer status settlement.

## 2. Business Scope (What the service Provides)

- An offer names the deal it bids on by reference id; the offers service never reads the mortgages schema.
- A posted offer starts `active` and is visible in both the lender's posted view and the broker's received view in the same transaction.
- The term and amortization must be positive and the interest and net rates must not be negative.
- Settlement moves every active offer on a deal to a terminal status (`accepted`, `declined`, `expired` or `cancelled`) and writes one history row and one event per offer.

## 3. Business Capabilities

| Capability | Business rule |
|---|---|
| An offer names the deal it bids on by reference id; the offers service never reads the mortgages schema. |
| A posted offer starts `active` and is visible in both the lender's posted view and the broker's received view in the same transaction. |
| The term and amortization must be positive and the interest and net rates must not be negative. |
| Settlement moves every active offer on a deal to a terminal status (`accepted`, `declined`, `expired` or `cancelled`) and writes one history row and one event per offer.

## 4. Business Events (Outbound)

| Event | Fires when |
|---|---|
| `lend8:offers:offer:posted` | An offer is posted against a deal |
| `lend8:offers:offer:settled` | An offer status settles |

## 5. Business Rules & Invariants

- An offer names the deal it bids on by reference id; the offers service never reads the mortgages schema.
- A posted offer starts `active` and is visible in both the lender's posted view and the broker's received view in the same transaction.
- The term and amortization must be positive and the interest and net rates must not be negative.
- Settlement moves every active offer on a deal to a terminal status (`accepted`, `declined`, `expired` or `cancelled`) and writes one history row and one event per offer.

## 6. Target-User Roles & Use Cases

| Role | Use case |
|---|---|
| Mortgage broker | Uses the deal, offer and amendment surfaces |
| Mortgage lender | Uses the criteria and offer surfaces |
| Compliance reviewer | Reviews records through the operator surface |
| Marketplace administrator | Monitors the service through the operator surface |

## 7. KPIs / Success Criteria

- Every mutating write commits the domain row, the outbox row and the audit
  event in one transaction.
- Every tenant row is isolated by forced row-level security.
- Every operator page resolves and reads a served data endpoint.

## 8. Dependencies & Reliance on Other Services

| Dependency | Purpose |
|---|---|
| Sentin8:Auth | Token verification and workload identity |
| Shield | Authorization decisions per action |
| Sentin8:Bus | Event transport for this service's domain events |
| Sentin8:Cron | Scheduled sweeps where the service declares one |
| Sentin8:Storage | Attached documents where the service references objects |
| Sentin8:Post | Notification delivery where the service requests one |
| Sentin8:BFF | Ingress for the Flutter apps |

## 9. Acceptance Criteria

- Every documented route enforces its scope and tenant isolation.
- Every emitted event is written to the outbox in the same transaction as the
  domain change.
- Every operator page resolves and reads a served data endpoint.

## 10. Open Business Questions

- Which external provider accounts are in scope for the first production
  tenant.
