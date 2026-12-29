// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Lend8:Offers HTTP handlers - the full offer (contacts, rate composition,
//! types), the posted and received collections and status settlement
//! (`DESIGN.md` §4).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::config::OffersConfig;
use crate::policy::Engine;

/// Shared application state bound into the shell.
#[derive(Clone)]
pub struct AppState {
    /// Offers configuration.
    pub config: Arc<OffersConfig>,
    /// Capped PostgreSQL pool.
    pub pool: sqlx::PgPool,
    /// Shield policy engine - step 5 is the only gate.
    pub policy: Arc<Engine>,
    /// Certificate workload map for bearer-first fallback authentication.
    pub workload_registry: sentin8::auth::workload_registry::WorkloadMap,
}

/// Liveness payload returned by `GET /v1/health`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HealthBuild {
    /// `ok` while the process is live.
    pub status: String,
    /// Service short name.
    pub service: String,
    /// Build identity.
    pub version: String,
    /// Build hash.
    pub build: String,
}

/// One contact block on an offer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Contact {
    /// Contact name.
    pub name: Option<String>,
    /// Contact business.
    pub business: Option<String>,
    /// Contact email.
    pub email: Option<String>,
    /// Contact phone.
    pub phone: Option<String>,
}

/// The broker and lender contacts on an offer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Contacts {
    /// Broker contact.
    pub broker: Contact,
    /// Lender contact.
    pub lender: Contact,
}

/// The rate composition of an offer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Rates {
    /// Interest rate.
    pub interest: Option<f64>,
    /// Discount.
    pub discount: Option<f64>,
    /// Premium.
    pub premium: Option<f64>,
    /// Buy-down.
    pub buy_down: Option<f64>,
    /// Net rate.
    pub net: Option<f64>,
    /// Variable-to-prime component.
    pub variable_to_prime: Option<f64>,
    /// Lender percentage.
    pub lender_percentage: Option<f64>,
    /// Lender amount.
    pub lender_amount: Option<f64>,
}

/// The term and rate typing of an offer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Types {
    /// Term length.
    pub term: Option<f64>,
    /// Term type (`Fixed` or `Variable`).
    pub term_type: Option<String>,
    /// Rate type (`Open`, `Closed` or `Convertible`).
    pub rate_type: Option<String>,
    /// Payment frequency.
    pub frequency: Option<String>,
    /// Compounding period.
    pub compounded_period: Option<String>,
    /// Amortization in years.
    pub amortization: Option<i32>,
}

/// A mortgage offer as returned by the reads.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OfferView {
    /// Offer identifier.
    pub id: Uuid,
    /// The deal the offer bids on.
    pub mortgage_id: Uuid,
    /// The lender who posted the offer.
    pub lender_id: Uuid,
    /// The broker who receives the offer.
    pub broker_id: Uuid,
    /// Offer status.
    pub status: String,
    /// Broker and lender contacts.
    pub contacts: Contacts,
    /// Rate composition.
    pub rates: Rates,
    /// Term and rate typing.
    pub types: Types,
    /// Offer notes.
    pub notes: String,
    /// When the offer stops being active.
    pub stop_on: Option<chrono::DateTime<chrono::Utc>>,
}

/// An offer create body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OfferBody {
    /// The deal the offer bids on.
    pub mortgage_id: Uuid,
    /// The lender who posts the offer.
    pub lender_id: Uuid,
    /// The broker who receives the offer.
    pub broker_id: Uuid,
    /// Broker and lender contacts.
    pub contacts: Option<Contacts>,
    /// Rate composition.
    pub rates: Option<Rates>,
    /// Term and rate typing.
    pub types: Option<Types>,
    /// Offer notes.
    pub notes: Option<String>,
    /// When the offer stops being active.
    pub stop_on: Option<chrono::DateTime<chrono::Utc>>,
}

/// An offer status change body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StatusBody {
    /// The next offer status.
    pub status: String,
}

/// A settle body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SettleBody {
    /// The deal whose offers settle.
    pub mortgage_id: Uuid,
    /// The terminal status (`declined` or `cancelled`).
    pub status: String,
}

/// Offer list query.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct OfferQuery {
    /// Filter by deal.
    pub mortgage_id: Option<Uuid>,
    /// Filter by status.
    pub status: Option<String>,
    /// Filter by lender (posted view).
    pub lender_id: Option<Uuid>,
    /// Filter by broker (received view).
    pub broker_id: Option<Uuid>,
    /// Maximum rows returned (default 50).
    pub limit: Option<i64>,
}

/// The offer status vocabulary.
pub const OFFER_STATUSES: &[&str] = &["active", "accepted", "declined", "expired", "cancelled"];

/// Terminal offer statuses.
pub const OFFER_TERMINAL: &[&str] = &["accepted", "declined", "expired", "cancelled"];

/// Whether a transition from `from` to `to` is allowed.
///
/// An active offer may settle to any terminal status; a terminal status is
/// final.
pub fn can_transition(from: &str, to: &str) -> bool {
    if OFFER_TERMINAL.contains(&from) {
        return false;
    }
    from == "active" && OFFER_TERMINAL.contains(&to)
}

/// Validate an offer create body.
pub fn validate_offer(body: &OfferBody) -> Result<(), String> {
    let rates = body.rates.clone().unwrap_or_default();
    if let Some(interest) = rates.interest {
        if interest < 0.0 {
            return Err("interest must not be negative".into());
        }
    }
    if let Some(net) = rates.net {
        if net < 0.0 {
            return Err("net must not be negative".into());
        }
    }
    let types = body.types.clone().unwrap_or_default();
    if let Some(term) = types.term {
        if term <= 0.0 {
            return Err("term must be positive".into());
        }
    }
    if let Some(amortization) = types.amortization {
        if amortization <= 0 {
            return Err("amortization must be positive".into());
        }
    }
    if let Some(rate_type) = types.rate_type.as_deref() {
        if rate_type.trim().is_empty() {
            return Err("rate_type must not be empty".into());
        }
    }
    if let Some(frequency) = types.frequency.as_deref() {
        if frequency.trim().is_empty() {
            return Err("frequency must not be empty".into());
        }
    }
    Ok(())
}

/// Post a lender offer against a deal.
///
/// The offer lands in the posted collection and the received mirror in the
/// same transaction; the posted event is written to the outbox.
///
/// # Errors
/// Returns `400` for an invalid body, `403` when the caller lacks the write
/// scope.
#[utoipa::path(
    post,
    path = "/v1/offers",
    request_body = OfferBody,
    responses(
        (status = 200, description = "Posted offer", body = OfferView),
        (status = 400, description = "Invalid offer"),
        (status = 403, description = "Missing lend8:offers:offers:write")
    ),
    security(("lend8:offers:offers:write" = [])),
    tag = "offers"
)]
pub async fn create_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<OfferBody>,
) -> Result<Json<OfferView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:write").await?;
    validate_offer(&body).map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let id = Uuid::new_v4();
    let contacts = serde_json::to_value(body.contacts.clone().unwrap_or_default())
        .unwrap_or_else(|_| serde_json::json!({}));
    let rates = serde_json::to_value(body.rates.clone().unwrap_or_default())
        .unwrap_or_else(|_| serde_json::json!({}));
    let types = serde_json::to_value(body.types.clone().unwrap_or_default())
        .unwrap_or_else(|_| serde_json::json!({}));
    let notes = body.notes.clone().unwrap_or_default();
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "INSERT INTO offers.offers \
         (id, env_id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
          notes, stop_on) \
         VALUES ($1, $2, $3, $4, $5, 'active', $6, $7, $8, $9, $10) \
         RETURNING id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
                   notes, stop_on",
    )
    .bind(id)
    .bind(a.env_id())
    .bind(body.mortgage_id)
    .bind(body.lender_id)
    .bind(body.broker_id)
    .bind(&contacts)
    .bind(&rates)
    .bind(&types)
    .bind(notes.trim())
    .bind(body.stop_on)
    .fetch_one(&mut *conn)
    .await
    .map_err(err_db)?;

    sqlx::query(
        "INSERT INTO offers.offer_status_history (env_id, offer_id, status) VALUES ($1, $2, 'active')",
    )
    .bind(a.env_id())
    .bind(id)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;

    let payload = serde_json::json!({
        "offer_id": id,
        "mortgage_id": body.mortgage_id,
        "lender_id": body.lender_id,
        "broker_id": body.broker_id,
        "status": "active",
        "broker_email": body.contacts.as_ref().and_then(|c| c.broker.email.clone()),
        "lender_email": body.contacts.as_ref().and_then(|c| c.lender.email.clone()),
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *conn,
        a.env_id(),
        "offers",
        "lend8:offers:offer:posted",
        &payload,
    )
    .await
    .map_err(|_| err_db(()))?;

    let audit = sentin8::audit::AuditEvent::builder()
        .service("lend8:offers")
        .action(sentin8::audit::AuditAction::Create)
        .resource("offer", id.to_string())
        .actor(a.subject(), "user")
        .tenant(sentin8::config::SYSTEM_ORG_ID, a.env_id())
        .correlation_id(String::new())
        .message("offer posted")
        .details(payload)
        .build();
    sentin8::audit::journal_insert(&mut *conn, &audit)
        .await
        .map_err(err_db)?;

    conn.commit().await.map_err(err_db)?;

    // Notify the broker that a lender posted an offer. Bounded and non-fatal.
    if let Some(http) = state.config.notify_http.as_ref() {
        let broker_email = body.contacts.as_ref().and_then(|c| c.broker.email.clone());
        let rate = body.rates.as_ref().and_then(|r| r.net).unwrap_or_default();
        let subject = "A lender posted an offer on your deal";
        let message = format!(
            "A lender posted an offer with a net rate of {rate}% on your deal. Review it on the marketplace."
        );
        let _ = crate::notify::send_notice(
            http,
            &state.config.sentin8_post_url,
            a.env_id(),
            Some(body.broker_id),
            broker_email.as_deref(),
            subject,
            &message,
            "offer_posted",
        )
        .await;
    }

    Ok(Json(row_to_offer(row)))
}

/// List offers, newest first, with optional filters.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/offers",
    params(OfferQuery),
    responses(
        (status = 200, description = "Offers", body = Vec<OfferView>),
        (status = 403, description = "Missing lend8:offers:offers:read")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "offers"
)]
pub async fn list_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OfferQuery>,
) -> Result<Json<Vec<OfferView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let rows = sqlx::query(
        "SELECT id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
                notes, stop_on \
         FROM offers.offers WHERE env_id = $1 \
           AND ($2::UUID IS NULL OR mortgage_id = $2) \
           AND ($3::TEXT IS NULL OR status = $3) \
           AND ($4::UUID IS NULL OR lender_id = $4) \
           AND ($5::UUID IS NULL OR broker_id = $5) \
         ORDER BY updated_at DESC LIMIT $6",
    )
    .bind(a.env_id())
    .bind(query.mortgage_id)
    .bind(query.status.as_deref())
    .bind(query.lender_id)
    .bind(query.broker_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows.into_iter().map(row_to_offer).collect();
    Ok(Json(out))
}

/// List the posted offers for one lender.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/offers/posted",
    params(OfferQuery),
    responses(
        (status = 200, description = "Posted offers", body = Vec<OfferView>),
        (status = 403, description = "Missing lend8:offers:offers:read")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "offers"
)]
pub async fn list_posted_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OfferQuery>,
) -> Result<Json<Vec<OfferView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let rows = sqlx::query(
        "SELECT id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
                notes, stop_on \
         FROM offers.offers WHERE env_id = $1 \
           AND ($2::UUID IS NULL OR lender_id = $2) \
           AND ($3::TEXT IS NULL OR status = $3) \
         ORDER BY updated_at DESC LIMIT $4",
    )
    .bind(a.env_id())
    .bind(query.lender_id)
    .bind(query.status.as_deref())
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows.into_iter().map(row_to_offer).collect();
    Ok(Json(out))
}

/// List the received offers for one broker.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/offers/received",
    params(OfferQuery),
    responses(
        (status = 200, description = "Received offers", body = Vec<OfferView>),
        (status = 403, description = "Missing lend8:offers:offers:read")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "offers"
)]
pub async fn list_received_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OfferQuery>,
) -> Result<Json<Vec<OfferView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let rows = sqlx::query(
        "SELECT id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
                notes, stop_on \
         FROM offers.offers WHERE env_id = $1 \
           AND ($2::UUID IS NULL OR broker_id = $2) \
           AND ($3::TEXT IS NULL OR status = $3) \
         ORDER BY updated_at DESC LIMIT $4",
    )
    .bind(a.env_id())
    .bind(query.broker_id)
    .bind(query.status.as_deref())
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows.into_iter().map(row_to_offer).collect();
    Ok(Json(out))
}

/// Read one offer by identifier.
///
/// # Errors
/// Returns `404` when the offer does not exist, `403` when the caller lacks
/// the read scope.
#[utoipa::path(
    get,
    path = "/v1/offers/{id}",
    params(("id" = Uuid, Path, description = "Offer identifier")),
    responses(
        (status = 200, description = "Offer", body = OfferView),
        (status = 404, description = "Offer not found"),
        (status = 403, description = "Missing lend8:offers:offers:read")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "offers"
)]
pub async fn get_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<OfferView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "SELECT id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
                notes, stop_on \
         FROM offers.offers WHERE env_id = $1 AND id = $2",
    )
    .bind(a.env_id())
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let Some(row) = row else {
        return Err((StatusCode::NOT_FOUND, "offer not found".into()));
    };
    Ok(Json(row_to_offer(row)))
}

/// Move one offer to a new status.
///
/// The transition is checked against the offer matrix (`active` -> a terminal
/// status); the status change is mirrored to the received view through
/// `lend8:offers:offer:status` in the outbox.
///
/// # Errors
/// Returns `404` when the offer does not exist, `409` for an invalid
/// transition, `400` for an unknown status, `403` without the write scope.
#[utoipa::path(
    post,
    path = "/v1/offers/{id}/status",
    params(("id" = Uuid, Path, description = "Offer identifier")),
    request_body = StatusBody,
    responses(
        (status = 200, description = "Updated offer", body = OfferView),
        (status = 400, description = "Unknown status"),
        (status = 404, description = "Offer not found"),
        (status = 409, description = "Invalid transition"),
        (status = 403, description = "Missing lend8:offers:offers:write")
    ),
    security(("lend8:offers:offers:write" = [])),
    tag = "offers"
)]
pub async fn set_offer_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<StatusBody>,
) -> Result<Json<OfferView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:write").await?;
    let next = body.status.trim();
    if !OFFER_STATUSES.contains(&next) {
        return Err((StatusCode::BAD_REQUEST, format!("unknown status: {next}")));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "SELECT status FROM offers.offers WHERE env_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(a.env_id())
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(err_db)?;
    let Some(row) = row else {
        return Err((StatusCode::NOT_FOUND, "offer not found".into()));
    };
    let current: String = row.get("status");
    if !can_transition(&current, next) {
        return Err((
            StatusCode::CONFLICT,
            format!("cannot move an offer from {current} to {next}"),
        ));
    }
    let updated = sqlx::query(
        "UPDATE offers.offers SET status = $3, updated_at = now() \
         WHERE env_id = $1 AND id = $2 \
         RETURNING id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, \
                   notes, stop_on",
    )
    .bind(a.env_id())
    .bind(id)
    .bind(next)
    .fetch_one(&mut *conn)
    .await
    .map_err(err_db)?;

    sqlx::query(
        "INSERT INTO offers.offer_status_history (env_id, offer_id, status) VALUES ($1, $2, $3)",
    )
    .bind(a.env_id())
    .bind(id)
    .bind(next)
    .execute(&mut *conn)
    .await
    .map_err(err_db)?;

    let payload = serde_json::json!({
        "offer_id": id,
        "mortgage_id": updated.get::<Uuid, _>("mortgage_id"),
        "broker_id": updated.get::<Uuid, _>("broker_id"),
        "lender_id": updated.get::<Uuid, _>("lender_id"),
        "from": current,
        "to": next,
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *conn,
        a.env_id(),
        "offers",
        "lend8:offers:offer:status",
        &payload,
    )
    .await
    .map_err(|_| err_db(()))?;

    let audit = sentin8::audit::AuditEvent::builder()
        .service("lend8:offers")
        .action(sentin8::audit::AuditAction::Update)
        .resource("offer", id.to_string())
        .actor(a.subject(), "user")
        .tenant(sentin8::config::SYSTEM_ORG_ID, a.env_id())
        .correlation_id(String::new())
        .message("offer status changed")
        .details(payload)
        .build();
    sentin8::audit::journal_insert(&mut *conn, &audit)
        .await
        .map_err(err_db)?;

    conn.commit().await.map_err(err_db)?;
    Ok(Json(row_to_offer(updated)))
}

/// Settle every active offer on a deal to a terminal status.
///
/// Called when a deal reaches a terminal status; the settlement writes a
/// status history row and the settled event per offer in the same transaction.
///
/// # Errors
/// Returns `400` for an unknown or non-terminal status, `403` when the caller
/// lacks the write scope.
#[utoipa::path(
    post,
    path = "/v1/offers/settle",
    request_body = SettleBody,
    responses(
        (status = 200, description = "Settled offers"),
        (status = 400, description = "Invalid status"),
        (status = 403, description = "Missing lend8:offers:offers:write")
    ),
    security(("lend8:offers:offers:write" = [])),
    tag = "offers"
)]
pub async fn settle_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SettleBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:write").await?;
    let status = body.status.trim();
    if !OFFER_TERMINAL.contains(&status) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("status must be one of: {}", OFFER_TERMINAL.join(", ")),
        ));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let settled = sqlx::query(
        "UPDATE offers.offers SET status = $3, updated_at = now() \
         WHERE env_id = $1 AND mortgage_id = $2 AND status = 'active' \
         RETURNING id",
    )
    .bind(a.env_id())
    .bind(body.mortgage_id)
    .bind(status)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    for row in &settled {
        let id: Uuid = row.get("id");
        sqlx::query(
            "INSERT INTO offers.offer_status_history (env_id, offer_id, status) VALUES ($1, $2, $3)",
        )
        .bind(a.env_id())
        .bind(id)
        .bind(status)
        .execute(&mut *conn)
        .await
        .map_err(err_db)?;
        let payload = serde_json::json!({
            "offer_id": id,
            "mortgage_id": body.mortgage_id,
            "status": status,
        });
        sentin8::bus::outbox::insert_outbox_row(
            &mut *conn,
            a.env_id(),
            "offers",
            "lend8:offers:offer:settled",
            &payload,
        )
        .await
        .map_err(|_| err_db(()))?;
    }
    conn.commit().await.map_err(err_db)?;
    Ok(Json(serde_json::json!({
        "mortgage_id": body.mortgage_id,
        "status": status,
        "settled": settled.len(),
    })))
}

/// Internal schedule entry point - the offer expiry sweep.
///
/// Every active offer whose stop date is more than a day in the past moves to
/// `expired` and writes `lend8:offers:offer:expired` per offer.
///
/// # Errors
/// Returns `403` when the caller lacks the write scope.
#[utoipa::path(
    post,
    path = "/v1/internal/schedules/run",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Schedule acknowledged"),
        (status = 403, description = "Missing lend8:offers:offers:write")
    ),
    security(("lend8:offers:offers:write" = [])),
    tag = "offers"
)]
pub async fn run_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "lend8:offers:offers:write").await?;
    let schedule_type = body["schedule_type"]
        .as_str()
        .unwrap_or("offer-expiry")
        .to_string();
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let expired = sqlx::query(
        "UPDATE offers.offers SET status = 'expired', updated_at = now() \
         WHERE env_id = $1 AND status = 'active' \
           AND stop_on IS NOT NULL AND stop_on < now() - interval '1 day' \
         RETURNING id, mortgage_id",
    )
    .bind(a.env_id())
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    for row in &expired {
        let id: Uuid = row.get("id");
        let mortgage_id: Uuid = row.get("mortgage_id");
        let payload = serde_json::json!({
            "offer_id": id,
            "mortgage_id": mortgage_id,
            "to": "expired",
        });
        sentin8::bus::outbox::insert_outbox_row(
            &mut *conn,
            a.env_id(),
            "offers",
            "lend8:offers:offer:expired",
            &payload,
        )
        .await
        .map_err(|_| err_db(()))?;
    }
    conn.commit().await.map_err(err_db)?;
    Ok(Json(serde_json::json!({
        "schedule_type": schedule_type,
        "expired": expired.len(),
    })))
}

/// Map an offer row into its wire view.
fn row_to_offer(row: sqlx::postgres::PgRow) -> OfferView {
    let contacts: serde_json::Value = row.get("contacts");
    let rates: serde_json::Value = row.get("rates");
    let types: serde_json::Value = row.get("types");
    OfferView {
        id: row.get("id"),
        mortgage_id: row.get("mortgage_id"),
        lender_id: row.get("lender_id"),
        broker_id: row.get("broker_id"),
        status: row.get("status"),
        contacts: serde_json::from_value(contacts).unwrap_or_default(),
        rates: serde_json::from_value(rates).unwrap_or_default(),
        types: serde_json::from_value(types).unwrap_or_default(),
        notes: row.get("notes"),
        stop_on: row.get("stop_on"),
    }
}

/// Set the transaction-local tenant context on a connection.
async fn set_tenant_context(
    conn: &mut sqlx::PgConnection,
    env_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT sentin8_set_tenant_context($1)")
        .bind(env_id)
        .execute(conn)
        .await
        .map(|_| ())
}

/// Map a database failure to a sanitized HTTP 500.
fn err_db<E>(_: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

/// Authorize one offers action after identity verification.
async fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    action: &str,
) -> Result<crate::auth::AuthContext, (StatusCode, String)> {
    let a = crate::auth::verify(&state.workload_registry, &state.config, headers).await?;
    crate::policy::require(
        &state.policy,
        &a,
        headers,
        sentin8::shield::EvalTarget::new(action),
    )
    .await?;
    Ok(a)
}

/// Liveness probe for Captain.
#[utoipa::path(
    get,
    path = "/v1/health",
    responses((status = 200, description = "Liveness", body = HealthBuild)),
    tag = "meta"
)]
pub async fn health() -> Json<HealthBuild> {
    Json(HealthBuild {
        status: "ok".into(),
        service: "offers".into(),
        version: sentin8::build_info::id(),
        build: sentin8::build_info::build_hash().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer() -> OfferBody {
        OfferBody {
            mortgage_id: Uuid::new_v4(),
            lender_id: Uuid::new_v4(),
            broker_id: Uuid::new_v4(),
            contacts: None,
            rates: Some(Rates {
                interest: Some(4.5),
                net: Some(4.25),
                ..Default::default()
            }),
            types: Some(Types {
                term: Some(5.0),
                term_type: Some("Fixed".into()),
                rate_type: Some("Closed".into()),
                frequency: Some("Monthly".into()),
                compounded_period: Some("Semi Annually".into()),
                amortization: Some(25),
            }),
            notes: None,
            stop_on: None,
        }
    }

    #[test]
    fn a_valid_offer_passes_validation() {
        assert!(validate_offer(&offer()).is_ok());
    }

    #[test]
    fn a_non_positive_term_is_refused() {
        let mut o = offer();
        o.types.as_mut().unwrap().term = Some(0.0);
        assert!(validate_offer(&o).is_err());
    }

    #[test]
    fn a_negative_rate_is_refused() {
        let mut o = offer();
        o.rates.as_mut().unwrap().interest = Some(-0.1);
        assert!(validate_offer(&o).is_err());
    }

    #[test]
    fn an_empty_rate_type_is_refused() {
        let mut o = offer();
        o.types.as_mut().unwrap().rate_type = Some(" ".into());
        assert!(validate_offer(&o).is_err());
    }

    #[test]
    fn offer_transitions_follow_the_matrix() {
        assert!(can_transition("active", "accepted"));
        assert!(can_transition("active", "declined"));
        assert!(!can_transition("active", "active"));
        assert!(!can_transition("declined", "accepted"));
    }
}
