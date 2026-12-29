// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Axum server setup for Lend8:Offers - state binding and routes (`DESIGN.md`
//! §4).

use crate::handlers::{self, AppState};
use axum::routing::{get, post};

/// Build the offers service state from the shell core.
pub async fn build_state(core: sentin8::shell::ServiceCore) -> anyhow::Result<AppState> {
    let config = crate::config::OffersConfig::from_env();
    let workload_registry = match sentin8::auth::workload_registry::WorkloadMap::boot_load(
        "lend8:offers",
    )
    .await
    {
        Ok(map) => map,
        Err(error) => {
            tracing::warn!(%error, "offers: workload registry map unavailable at boot - certificate fallback fails closed");
            sentin8::auth::workload_registry::WorkloadMap::boot_load_empty("lend8:offers")
        }
    };
    Ok(AppState {
        config: std::sync::Arc::new(config),
        pool: core.pool.clone(),
        policy: core.admin.policy.clone(),
        workload_registry,
    })
}

/// Add offers routes onto the shell router.
pub fn routes(router: axum::Router<AppState>) -> axum::Router<AppState> {
    router
        .route("/v1/health", get(handlers::health))
        .route(
            "/v1/offers",
            get(handlers::list_offers).post(handlers::create_offer),
        )
        .route("/v1/offers/posted", get(handlers::list_posted_offers))
        .route("/v1/offers/received", get(handlers::list_received_offers))
        .route("/v1/offers/settle", post(handlers::settle_offers))
        .route("/v1/offers/{id}", get(handlers::get_offer))
        // Operator surface (SDUI, DESIGN.md §4)
        .route("/v1/admin/ui/{page}", get(crate::admin_ui::get_admin_ui))
        .route("/v1/admin/overview", get(crate::admin_ui::admin_overview))
        .route(
            "/v1/admin/offers",
            get(crate::admin_ui::admin_offers).post(crate::admin_ui::admin_create_offer),
        )
        .route("/v1/admin/settings", get(crate::admin_ui::admin_settings))
}
