-- PostgreSQL Multi-Tenant SaaS Billing Schema (Golden SQL Fixture)
-- Demonstrates: UUID PKs, TIMESTAMPTZ, ALTER TABLE FKs, COMMENT ON TABLE/COLUMN,
-- CREATE UNIQUE INDEX (1:0..1), composite-PK M:N join table, and custom schemas.

CREATE SCHEMA IF NOT EXISTS auth;
CREATE SCHEMA IF NOT EXISTS billing;

CREATE TABLE auth.organizations (
  id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  slug CHARACTER VARYING(64) NOT NULL UNIQUE,
  name CHARACTER VARYING(128) NOT NULL,
  created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now()
);

COMMENT ON TABLE auth.organizations IS 'Tenant workspace root';
COMMENT ON COLUMN auth.organizations.slug IS 'URL-safe tenant identifier';

CREATE TABLE auth.users (
  id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  email CHARACTER VARYING(255) NOT NULL UNIQUE,
  display_name CHARACTER VARYING(120) NOT NULL,
  active BOOLEAN NOT NULL DEFAULT true
);

CREATE TABLE auth.memberships (
  org_id UUID NOT NULL REFERENCES auth.organizations(id) ON DELETE CASCADE,
  user_id UUID NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  role VARCHAR(32) NOT NULL DEFAULT 'member',
  PRIMARY KEY (org_id, user_id)
);

CREATE TABLE billing.subscriptions (
  id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id UUID NOT NULL,
  plan_code VARCHAR(32) NOT NULL,
  status VARCHAR(24) NOT NULL,
  renews_at TIMESTAMPTZ
);

CREATE TABLE billing.invoices (
  id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  subscription_id UUID NOT NULL,
  amount_cents BIGINT NOT NULL,
  currency CHAR(3) NOT NULL DEFAULT 'USD',
  paid_at TIMESTAMPTZ
);

ALTER TABLE billing.subscriptions
  ADD CONSTRAINT fk_subscriptions_org
  FOREIGN KEY (org_id) REFERENCES auth.organizations(id) ON DELETE CASCADE;

CREATE UNIQUE INDEX uq_subscriptions_org ON billing.subscriptions (org_id);

ALTER TABLE billing.invoices
  ADD CONSTRAINT fk_invoices_subscription
  FOREIGN KEY (subscription_id) REFERENCES billing.subscriptions(id) ON DELETE RESTRICT;

COMMENT ON TABLE billing.invoices IS 'Issued billing ledger';
