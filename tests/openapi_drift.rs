// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Router drift guard.

use sentin8::shell::drift_guard::{assert_openapi_covers_router, served_routes, spec_pairs};

#[tokio::test]
async fn openapi_spec_covers_every_served_route() {
    let router: axum::Router<lend8_offers::handlers::AppState> =
        lend8_offers::server::routes(axum::Router::new());
    let served = served_routes(&router);
    let pairs = spec_pairs(
        &<lend8_offers::openapi::OffersOpenApi as sentin8::openapi::OpenApi>::openapi(),
    );
    assert_openapi_covers_router(&served, &pairs, &[]);
}

#[test]
fn registration_declares_service() {
    let reg = lend8_offers::registration::service_info();
    assert_eq!(
        reg,
        (
            "lend8:offers",
            "lend8-offers",
            "/v1/health",
            "/openapi.json"
        )
    );
}
