<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
SPDX-License-Identifier: Apache-2.0
-->

# Lend8:Offers - received and posted offers, rate composition and offer status settlement.

Received and posted offers, rate composition and offer status settlement.

## Use cases

- An offer names the deal it bids on by reference id; the offers service never reads the mortgages schema.
- A posted offer starts `active` and is visible in both the lender's posted view and the broker's received view in the same transaction.
- The term and amortization must be positive and the interest and net rates must not be negative.
- Settlement moves every active offer on a deal to a terminal status (`accepted`, `declined`, `expired` or `cancelled`) and writes one history row and one event per offer.

## Full documentation

See [README.md](README.md), [DESIGN.md](DESIGN.md) and [BUSINESS.md](BUSINESS.md).
