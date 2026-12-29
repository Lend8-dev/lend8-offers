// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Offers binary - boots on the platform `sentin8::shell`. See DESIGN.md.

#[allow(dead_code)]
mod admin_ui;
#[allow(dead_code)]
mod auth;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod consumers;
#[allow(dead_code)]
mod handlers;
#[allow(dead_code)]
mod notify;
#[allow(dead_code)]
mod offers_store;
#[allow(dead_code)]
mod openapi;
#[allow(dead_code)]
mod policy;
mod registration;
#[allow(dead_code)]
mod server;

#[allow(dead_code)]
static OPENAPI_DUMP: fn() -> serde_json::Value = || {
    use utoipa::OpenApi as _;
    serde_json::to_value(openapi::OffersOpenApi::openapi()).unwrap_or(serde_json::Value::Null)
};

use utoipa::OpenApi;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    sentin8::shell::serve(
        sentin8::shell::Sentin8Shell::new("lend8:offers", "LEND8_OFFERS")
            .with_registration(registration::print)
            .with_state(server::build_state)
            .with_own_health()
            .with_router(|router, _state| server::routes(router))
            .with_openapi(openapi::OffersOpenApi::openapi()),
    )
    .await
}
