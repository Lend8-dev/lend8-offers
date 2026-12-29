-- SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
-- SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
-- SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
-- SPDX-License-Identifier: Apache-2.0

-- Lend8:Offers - schema `offers`: the received and posted offer collections,
-- the rate composition of each offer, and the offer status settlement. An
-- offer names its deal by reference id; the offers service never reads the
-- mortgages schema.

CREATE SCHEMA IF NOT EXISTS offers;

CREATE TABLE IF NOT EXISTS offers.offers (
    id              UUID NOT NULL,
    env_id          UUID NOT NULL,
    mortgage_id     UUID NOT NULL,
    lender_id       UUID NOT NULL,
    broker_id       UUID NOT NULL,
    status          TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active','accepted','declined','expired','cancelled')),
    contacts        JSONB NOT NULL DEFAULT '{}'::jsonb,
    rates           JSONB NOT NULL DEFAULT '{}'::jsonb,
    types           JSONB NOT NULL DEFAULT '{}'::jsonb,
    notes           TEXT NOT NULL DEFAULT '',
    stop_on         TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (env_id, id)
);
CREATE INDEX IF NOT EXISTS idx_offers_mortgage ON offers.offers (env_id, mortgage_id);
CREATE INDEX IF NOT EXISTS idx_offers_status ON offers.offers (env_id, status);
CREATE INDEX IF NOT EXISTS idx_offers_lender ON offers.offers (env_id, lender_id);
CREATE INDEX IF NOT EXISTS idx_offers_broker ON offers.offers (env_id, broker_id);

CREATE TABLE IF NOT EXISTS offers.offer_status_history (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    offer_id        UUID NOT NULL,
    status          TEXT NOT NULL,
    recorded_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The offer is keyed by (env_id, id): the history row names its offer by
    -- the same tenant-scoped pair, so the foreign key is tenant-consistent and
    -- the row can never point at another environment's offer.
    FOREIGN KEY (env_id, offer_id) REFERENCES offers.offers (env_id, id)
        ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_offer_status_history_offer
    ON offers.offer_status_history (env_id, offer_id);

ALTER TABLE offers.offers ENABLE ROW LEVEL SECURITY;
ALTER TABLE offers.offers FORCE ROW LEVEL SECURITY;
CREATE POLICY offers_offers_tenant ON offers.offers
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

ALTER TABLE offers.offer_status_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE offers.offer_status_history FORCE ROW LEVEL SECURITY;
CREATE POLICY offers_offer_status_history_tenant ON offers.offer_status_history
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

-- Local outbox (DBX producer path: written in the same transaction as the
-- domain change; the shell's relay drains it to Sentin8:Bus).
CREATE TABLE IF NOT EXISTS offers.outbox (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id              UUID NOT NULL,
    event_type          TEXT NOT NULL,
    stream_family       TEXT NOT NULL,
    payload             JSONB NOT NULL,
    publisher_id_token  TEXT,
    publisher_subject   TEXT,
    relayed             BOOLEAN NOT NULL DEFAULT false,
    relayed_at          TIMESTAMPTZ,
    relay_attempts      INTEGER NOT NULL DEFAULT 0,
    next_retry_at       TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_offers_outbox_unrelayed
    ON offers.outbox (created_at) WHERE relayed = false;
ALTER TABLE offers.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE offers.outbox FORCE ROW LEVEL SECURITY;
CREATE POLICY offers_outbox_select ON offers.outbox FOR SELECT
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
CREATE POLICY offers_outbox_insert ON offers.outbox FOR INSERT
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
CREATE POLICY offers_outbox_update ON offers.outbox FOR UPDATE
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

CREATE OR REPLACE FUNCTION offers.offers_notify_outbox() RETURNS TRIGGER
LANGUAGE plpgsql AS $fn$
BEGIN
    PERFORM pg_notify('offers_outbox_changed', '');
    RETURN NEW;
END;
$fn$;
DROP TRIGGER IF EXISTS offers_outbox_notify ON offers.outbox;
CREATE TRIGGER offers_outbox_notify AFTER INSERT ON offers.outbox
    FOR EACH ROW EXECUTE FUNCTION offers.offers_notify_outbox();

-- Local audit spill journal (pushed to Sentin8:Sys by the shell).
CREATE TABLE IF NOT EXISTS offers.audit_journal (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    action          TEXT NOT NULL,
    target_resource_type TEXT,
    target_resource_id    TEXT,
    actor_user_id   TEXT,
    actor_subject_type TEXT,
    severity        TEXT NOT NULL DEFAULT 'info',
    correlation_id  TEXT,
    before_state    JSONB,
    after_state     JSONB,
    details         JSONB,
    pushed          BOOLEAN NOT NULL DEFAULT false,
    pushed_at       TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_offers_audit_journal_unpushed
    ON offers.audit_journal (created_at) WHERE pushed = false;
ALTER TABLE offers.audit_journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE offers.audit_journal FORCE ROW LEVEL SECURITY;
CREATE POLICY offers_audit_journal_dml ON offers.audit_journal
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'lend8_offers_service') THEN
        ALTER ROLE lend8_offers_service SET search_path = offers, public;
        GRANT USAGE ON SCHEMA offers TO lend8_offers_service;
        GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA offers TO lend8_offers_service;
        GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA offers TO lend8_offers_service;
    END IF;
END $$;
