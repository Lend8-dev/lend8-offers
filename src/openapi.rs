// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for Lend8:Offers.

use crate::admin_ui;
use crate::handlers;
use utoipa::OpenApi;

/// The offers service's HTTP contract.
#[derive(OpenApi)]
#[openapi(
    paths(
        handlers::health,
        handlers::create_offer,
        handlers::list_offers,
        handlers::get_offer,
        handlers::list_posted_offers,
        handlers::list_received_offers,
        handlers::settle_offers,
        handlers::set_offer_status,
        handlers::run_schedule,
        admin_ui::get_admin_ui,
        admin_ui::admin_overview,
        admin_ui::admin_offers,
        admin_ui::admin_create_offer,
        admin_ui::admin_settings,
    ),
    components(schemas(
        handlers::HealthBuild,
        handlers::Contact,
        handlers::Contacts,
        handlers::Rates,
        handlers::Types,
        handlers::OfferView,
        handlers::OfferBody,
        handlers::StatusBody,
        handlers::SettleBody,
    )),
    tags(
        (name = "offers", description = "Lend8:Offers - received and posted offers and status settlement"),
        (name = "meta", description = "Liveness"),
        (name = "admin-ui", description = "SDUI admin UI"),
    )
)]
pub struct OffersOpenApi;
