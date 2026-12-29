// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Lend8:Offers HTTP handlers - received and posted offers and status
//! settlement (`DESIGN.md` §4).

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
    /// Term length in years.
    pub term_years: i32,
    /// Rate type.
    pub rate_type: String,
    /// Payment frequency.
    pub frequency: String,
    /// Amortization length in years.
    pub amortization_years: i32,
    /// Interest rate.
    pub interest_rate: f64,
    /// Net rate.
    pub net_rate: f64,
    /// Broker contact name.
    pub broker_contact_name: Option<String>,
    /// Broker contact email.
    pub broker_contact_email: Option<String>,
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
    /// Term length in years.
    pub term_years: i32,
    /// Rate type.
    pub rate_type: String,
    /// Payment frequency.
    pub frequency: String,
    /// Amortization length in years.
    pub amortization_years: i32,
    /// Interest rate.
    pub interest_rate: f64,
    /// Net rate.
    pub net_rate: f64,
    /// Lender contact name.
    pub lender_contact_name: Option<String>,
    /// Lender contact email.
    pub lender_contact_email: Option<String>,
    /// Broker contact name.
    pub broker_contact_name: Option<String>,
    /// Broker contact email.
    pub broker_contact_email: Option<String>,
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

/// Validate an offer create body.
pub fn validate_offer(body: &OfferBody) -> Result<(), String> {
    if body.term_years <= 0 {
        return Err("term_years must be positive".into());
    }
    if body.amortization_years <= 0 {
        return Err("amortization_years must be positive".into());
    }
    if body.interest_rate < 0.0 || body.net_rate < 0.0 {
        return Err("interest_rate and net_rate must not be negative".into());
    }
    if body.rate_type.trim().is_empty() {
        return Err("rate_type is required".into());
    }
    if body.frequency.trim().is_empty() {
        return Err("frequency is required".into());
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
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "INSERT INTO offers.offers \
         (id, env_id, mortgage_id, lender_id, broker_id, status, term_years, rate_type, \
          frequency, amortization_years, interest_rate, net_rate, lender_contact_name, \
          lender_contact_email, broker_contact_name, broker_contact_email) \
         VALUES ($1, $2, $3, $4, $5, 'active', $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
         RETURNING id, mortgage_id, lender_id, broker_id, status, term_years, rate_type, \
                   frequency, amortization_years, interest_rate, net_rate, \
                   broker_contact_name, broker_contact_email",
    )
    .bind(id)
    .bind(a.env_id())
    .bind(body.mortgage_id)
    .bind(body.lender_id)
    .bind(body.broker_id)
    .bind(body.term_years)
    .bind(body.rate_type.trim())
    .bind(body.frequency.trim())
    .bind(body.amortization_years)
    .bind(body.interest_rate)
    .bind(body.net_rate)
    .bind(&body.lender_contact_name)
    .bind(&body.lender_contact_email)
    .bind(&body.broker_contact_name)
    .bind(&body.broker_contact_email)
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
        "SELECT id, mortgage_id, lender_id, broker_id, status, term_years, rate_type, \
                frequency, amortization_years, interest_rate, net_rate, \
                broker_contact_name, broker_contact_email \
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
        "SELECT id, mortgage_id, lender_id, broker_id, status, term_years, rate_type, \
                frequency, amortization_years, interest_rate, net_rate, \
                broker_contact_name, broker_contact_email \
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
        "SELECT id, mortgage_id, lender_id, broker_id, status, term_years, rate_type, \
                frequency, amortization_years, interest_rate, net_rate, \
                broker_contact_name, broker_contact_email \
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
        "SELECT id, mortgage_id, lender_id, broker_id, status, term_years, rate_type, \
                frequency, amortization_years, interest_rate, net_rate, \
                broker_contact_name, broker_contact_email \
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

/// Map an offer row into its wire view.
fn row_to_offer(row: sqlx::postgres::PgRow) -> OfferView {
    OfferView {
        id: row.get("id"),
        mortgage_id: row.get("mortgage_id"),
        lender_id: row.get("lender_id"),
        broker_id: row.get("broker_id"),
        status: row.get("status"),
        term_years: row.get("term_years"),
        rate_type: row.get("rate_type"),
        frequency: row.get("frequency"),
        amortization_years: row.get("amortization_years"),
        interest_rate: row.get("interest_rate"),
        net_rate: row.get("net_rate"),
        broker_contact_name: row.get("broker_contact_name"),
        broker_contact_email: row.get("broker_contact_email"),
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
            term_years: 5,
            rate_type: "fixed".into(),
            frequency: "monthly".into(),
            amortization_years: 25,
            interest_rate: 4.5,
            net_rate: 4.25,
            lender_contact_name: None,
            lender_contact_email: None,
            broker_contact_name: None,
            broker_contact_email: None,
        }
    }

    #[test]
    fn a_valid_offer_passes_validation() {
        assert!(validate_offer(&offer()).is_ok());
    }

    #[test]
    fn a_non_positive_term_is_refused() {
        let mut o = offer();
        o.term_years = 0;
        assert!(validate_offer(&o).is_err());
    }

    #[test]
    fn a_negative_rate_is_refused() {
        let mut o = offer();
        o.interest_rate = -0.1;
        assert!(validate_offer(&o).is_err());
    }

    #[test]
    fn an_empty_rate_type_is_refused() {
        let mut o = offer();
        o.rate_type = " ".into();
        assert!(validate_offer(&o).is_err());
    }

    #[test]
    fn settle_requires_a_terminal_status() {
        assert!(OFFER_TERMINAL.contains(&"declined"));
        assert!(OFFER_TERMINAL.contains(&"cancelled"));
        assert!(!OFFER_TERMINAL.contains(&"active"));
    }
}
