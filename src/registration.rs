// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Service self-registration data for Lend8:Offers (`DESIGN.md` §8).

use sentin8::registration::{
    AdminScope, AdminUi, AdminUiPage, ErrorCode, EventTriggerDecl, M2mGrant, PgRole,
    PolicySetDecl, Registration,
    ScheduleDecl, SqlMigration,
};

const PG_ROLES: &[PgRole] = &[PgRole {
    scope: "lend8:offers:read,lend8:offers:write",
    role: "lend8_offers_service",
    bypass_rls: false,
    database: "lend8",
    cross_schema_grants: &[],
}];

const M2M_GRANTS: &[M2mGrant] = &[
    M2mGrant {
        workload: "lend8:offers",
        scopes: &[
            "sentin8:bus:produce",
            "sentin8:bus:consume",
            "sentin8:stat:measure",
            "lend8:offers:admin",
        
            "sentin8:post:write",],
    },
    M2mGrant {
        workload: "offers",
        scopes: &[
            "sentin8:bus:produce",
            "sentin8:bus:consume",
            "sentin8:stat:measure",
            "lend8:offers:admin",
        ],
    },
    M2mGrant {
        workload: "offers-audit",
        scopes: &["sentin8:sys:audit:write"],
    },
    M2mGrant {
        workload: "lend8:offers-policy",
        scopes: &["sentin8:bus:consume", "sentin8:stat:measure"],
    },
    M2mGrant {
        workload: "offers-policy",
        scopes: &["sentin8:stat:measure"],
    },
    M2mGrant {
        workload: "lend8-offers-tls",
        scopes: &["sentin8:sys:instances:read"],
    },
    M2mGrant {
        workload: "sentin8:cron",
        scopes: &["lend8:offers:offers:write"],
    },
];

const ADMIN_SCOPES: &[AdminScope] = &[
    AdminScope::Typed {
        role: "lend8:offers:admin",
        scope: "lend8:offers:offers:read",
    },
    AdminScope::Typed {
        role: "lend8:offers:admin",
        scope: "lend8:offers:offers:write",
    },
];

const SCOPE_MIRROR_POLICIES: &str = "permit(principal, action == Action::\"lend8:offers:offers:read\", resource) when { principal.scopes.contains(\"lend8:offers:offers:read\") };\n\
permit(principal, action == Action::\"lend8:offers:offers:read\", resource) when { principal.scopes.contains(\"sentin8:sys:admin\") };\n\
permit(principal, action == Action::\"lend8:offers:offers:write\", resource) when { principal.scopes.contains(\"lend8:offers:offers:write\") };\n\
permit(principal, action == Action::\"lend8:offers:offers:write\", resource) when { principal.scopes.contains(\"sentin8:sys:admin\") };\n";

const ADMIN_UI_PAGES: &[AdminUiPage] = &[
    AdminUiPage {
        route: "overview",
        label: "Overview",
        ui_endpoint: "/v1/admin/ui/overview",
        data_endpoint: "/v1/admin/overview",
        icon: "0xe1b1",
    },
    AdminUiPage {
        route: "offers",
        label: "Offers",
        ui_endpoint: "/v1/admin/ui/offers",
        data_endpoint: "/v1/admin/offers",
        icon: "0xe8a1",
    },
    AdminUiPage {
        route: "offers/new",
        label: "New Offer",
        ui_endpoint: "/v1/admin/ui/offers/new",
        data_endpoint: "/v1/admin/offers",
        icon: "0xe148",
    },
    AdminUiPage {
        route: "settings",
        label: "Settings",
        ui_endpoint: "/v1/admin/ui/settings",
        data_endpoint: "/v1/admin/settings",
        icon: "0xe8b8",
    },
];

/// The admin UI page routes this service publishes (contract-test input).
#[allow(dead_code)]
pub fn admin_ui_pages() -> Vec<&'static str> {
    ADMIN_UI_PAGES.iter().map(|page| page.route).collect()
}

const POLICIES: &[PolicySetDecl] = &[PolicySetDecl {
    policy_set_name: "scope-mirror",
    description: "Action-granular scope permits for lend8:offers over the live effective scope set.",
    policies: SCOPE_MIRROR_POLICIES,
    schema: None,
    mode: "enforced",
    default_enabled: true,
}];

const ERROR_CODES: &[ErrorCode] = &[
    ErrorCode {
        enum_name: "Invalid",
        error_code: "lend8.offers.invalid",
        status_code: 400,
    },
    ErrorCode {
        enum_name: "NotFound",
        error_code: "lend8.offers.not_found",
        status_code: 404,
    },
];

const SCHEDULES: &[ScheduleDecl] = &[ScheduleDecl {
    schedule_type: "lend8-offers-expiry",
    cron_expression: "0 3 * * *",
    timezone: "UTC",
    target_config: "{\"internalPath\": \"/v1/internal\"}",
    max_retries: 3,
}];

static EVENT_TRIGGERS: std::sync::LazyLock<Vec<EventTriggerDecl>> =
    std::sync::LazyLock::new(|| {
        vec![EventTriggerDecl {
            event_type: "lend8:mortgages:mortgage:status",
            target: serde_json::json!({
                "kind": "direct",
                "service": "lend8:offers",
                "consumer_group": "lend8:offers:events"
            }),
            consumer_group: "lend8:offers:events",
            retry: serde_json::json!({ "max_retries": 3, "backoff": "exponential" }),
        }]
    });

const SQL_1_INIT: &str = include_str!("../sql/init.sql");

/// Static service identity used by registration and drift tests.
#[allow(dead_code)]
pub fn service_info() -> (&'static str, &'static str, &'static str, &'static str) {
    (
        "lend8:offers",
        "lend8-offers",
        "/v1/health",
        "/openapi.json",
    )
}

/// Print the registration JSON for a requested section.
pub fn print(section: Option<String>) -> anyhow::Result<()> {
    #[cfg(not(test))]
    let dump: fn() -> serde_json::Value = crate::OPENAPI_DUMP;
    #[cfg(test)]
    let dump: fn() -> serde_json::Value = || serde_json::Value::Null;

    let reg = Registration {
        service_type: "lend8:offers",
        subdomain: "lend8-offers",
        exposure: "internal",
        health_path: "/v1/health",
        admin_scopes: ADMIN_SCOPES,
        error_codes: ERROR_CODES,
        consent_providers: &[],
        consent_flows: &[],
        admin_ui: Some(AdminUi {
            label: "Offers",
            icon: "0xe8a1",
            service_flag: "lend8:offers",
            pages: ADMIN_UI_PAGES,
        }),
        sql_migrations: vec![SqlMigration {
            version: 1,
            name: "init",
            sql: SQL_1_INIT,
        }],
        pg_roles: PG_ROLES,
        policies: POLICIES,
        relations: &[],
        event_triggers: EVENT_TRIGGERS.as_slice(),
        schedules: SCHEDULES,
        audit_findings: None,
        service_actions: None,
        m2m_grants: Some(M2M_GRANTS),
        openapi_url: "/openapi.json",
        openapi: dump,
    };
    sentin8::registration::print_registration(section, &reg, dump)
}
