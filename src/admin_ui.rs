// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Lend8:Offers operator surface - SDUI page and data definitions
//! (`DESIGN.md` §4).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use sentin8::sdui::page::{AdminPage, AdminUiPage};
use sentin8::sdui::response::AdminUiResponse;
use sentin8::sdui::widget::{
    FormFieldOption, FormFieldType, FormMethod, SduiWidget, TextAlign, WidgetCard, WidgetDataTable,
    WidgetDataTableColumn, WidgetForm, WidgetFormField, WidgetText, WidgetTextType,
};
use sqlx::Row;
use uuid::Uuid;

use crate::handlers::AppState;

/// Scopes that may open the offers operator surface.
const READ_SCOPES: &[&str] = &[
    "lend8:offers:offers:read",
    "lend8:offers:offers:write",
];

/// Authorize any one of the given Shield actions after identity verification.
async fn authorize_any(
    state: &AppState,
    headers: &HeaderMap,
    actions: &[&str],
) -> Result<crate::auth::AuthContext, (StatusCode, String)> {
    let a = crate::auth::verify(&state.workload_registry, &state.config, headers).await?;
    let mut last = None;
    for action in actions {
        match crate::policy::require(
            &state.policy,
            &a,
            headers,
            sentin8::shield::EvalTarget::new(*action),
        )
        .await
        {
            Ok(_) => return Ok(a),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or((
        StatusCode::FORBIDDEN,
        "missing a lend8:offers read scope".into(),
    )))
}

fn db_err() -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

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

fn text_value(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn float_value(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn col(key: &str, label: &str, sortable: bool) -> WidgetDataTableColumn {
    WidgetDataTableColumn {
        key: key.into(),
        label: label.into(),
        sortable,
        width: None,
        format: None,
    }
}

fn table(columns: Vec<WidgetDataTableColumn>, endpoint: &str, empty: &str) -> SduiWidget {
    SduiWidget::DataTable(WidgetDataTable {
        columns,
        data_endpoint: endpoint.into(),
        sortable: true,
        filterable: true,
        page_size: 50,
        empty_message: Some(empty.into()),
        row_link: None,
        row_actions: vec![],
    })
}

fn card(title: &str, body: &str) -> SduiWidget {
    SduiWidget::Card(WidgetCard {
        title: Some(title.into()),
        subtitle: None,
        children: vec![SduiWidget::Text(WidgetText {
            text: body.into(),
            text_type: WidgetTextType::Body,
            align: TextAlign::Left,
            max_lines: None,
        })],
        actions: vec![],
    })
}

fn form_field(
    key: &str,
    label: &str,
    field_type: FormFieldType,
    required: bool,
    placeholder: Option<&str>,
    help_text: Option<&str>,
) -> WidgetFormField {
    WidgetFormField {
        key: key.into(),
        label: label.into(),
        field_type,
        required,
        placeholder: placeholder.map(Into::into),
        default_value: None,
        options: None,
        validation: None,
        width: None,
        help_text: help_text.map(Into::into),
        visible_if: None,
    }
}

/// Build a select field with its explicit option list.
///
/// A select renders a dropdown from `options`; a select with no options
/// paints an empty menu, so every select declares its vocabulary here.
fn select_field(key: &str, label: &str, options: &[(&str, &str)]) -> WidgetFormField {
    let mut field = form_field(key, label, FormFieldType::Select, true, None, None);
    field.options = Some(
        options
            .iter()
            .map(|(value, text)| FormFieldOption {
                value: (*value).into(),
                label: (*text).into(),
            })
            .collect(),
    );
    field
}

/// Resolve one admin page definition, or `None` for an unknown route.
pub fn page_definition(page: &str) -> Option<AdminUiPage> {
    match page {
        "overview" => Some(
            AdminPage::new("Offers Overview")
                .widget(card(
                    "Lender offers",
                    "Lend8:Offers keeps each offer posted by a lender against a deal. A posted \
                 offer is mirrored to the broker in the same transaction; a terminal deal \
                 settles every active offer to declined.",
                ))
                .widget(table(
                    vec![col("metric", "Metric", true), col("value", "Value", true)],
                    "/overview",
                    "No offer activity yet.",
                ))
                .build(),
        ),
        "offers" => Some(
            AdminPage::new("Offers")
                .widget(card(
                    "Offer records",
                    "Every offer carries its term, rate type, frequency, amortization and net \
                 rate. The broker contact block rides with the offer.",
                ))
                .widget(table(
                    vec![
                        col("rate_type", "Rate type", true),
                        col("term_years", "Term", true),
                        col("interest_rate", "Interest", true),
                        col("net_rate", "Net", true),
                        col("status", "Status", true),
                    ],
                    "/offers",
                    "No offers recorded yet.",
                ))
                .build(),
        ),
        "offers/new" => Some(
            AdminPage::new("New Offer")
                .widget(card(
                    "Offer entry",
                    "Post a lender offer against a deal. The offer starts active; the broker \
                 receives the mirror in the same transaction.",
                ))
                .widget(SduiWidget::Form(WidgetForm {
                    fields: vec![
                        form_field(
                            "mortgage_id",
                            "Deal identifier",
                            FormFieldType::Text,
                            true,
                            Some("00000000-0000-0000-0000-000000000010"),
                            None,
                        ),
                        form_field(
                            "lender_id",
                            "Lender identifier",
                            FormFieldType::Text,
                            true,
                            Some("00000000-0000-0000-0000-000000000003"),
                            None,
                        ),
                        form_field(
                            "broker_id",
                            "Broker identifier",
                            FormFieldType::Text,
                            true,
                            Some("00000000-0000-0000-0000-000000000001"),
                            None,
                        ),
                        form_field(
                            "term_years",
                            "Term (years)",
                            FormFieldType::Number,
                            true,
                            Some("5"),
                            None,
                        ),
                        select_field(
                            "rate_type",
                            "Rate type",
                            &[("fixed", "Fixed"), ("variable", "Variable")],
                        ),
                        form_field(
                            "frequency",
                            "Frequency",
                            FormFieldType::Text,
                            true,
                            Some("monthly"),
                            None,
                        ),
                        form_field(
                            "amortization_years",
                            "Amortization (years)",
                            FormFieldType::Number,
                            true,
                            Some("25"),
                            None,
                        ),
                        form_field(
                            "interest_rate",
                            "Interest rate",
                            FormFieldType::Decimal,
                            true,
                            Some("4.5"),
                            None,
                        ),
                        form_field(
                            "net_rate",
                            "Net rate",
                            FormFieldType::Decimal,
                            true,
                            Some("4.25"),
                            None,
                        ),
                    ],
                    submit_endpoint: "/v1/admin/offers".into(),
                    submit_label: "Post offer".into(),
                    cancel_label: "Cancel".into(),
                    method: FormMethod::Post,
                }))
                .build(),
        ),
        "settings" => Some(
            AdminPage::new("Offers Settings")
                .widget(card(
                    "Offer posture",
                    "An offer settles only to a terminal status. The settlement runs when its \
                 deal reaches a terminal status.",
                ))
                .widget(table(
                    vec![col("key", "Setting", true), col("value", "Value", false)],
                    "/settings",
                    "No settings.",
                ))
                .build(),
        ),
        _ => None,
    }
}

/// `GET /v1/admin/ui/{page}` - SDUI page definitions for the offers surface.
///
/// # Errors
/// Returns `403` when the caller holds no offers read scope and `404` for an
/// unknown page route.
#[utoipa::path(
    get,
    path = "/v1/admin/ui/{page}",
    params(("page" = String, Path, description = "Admin UI page route")),
    responses(
        (status = 200, description = "SDUI page definition", body = sentin8::sdui::AdminUiResponse),
        (status = 403, description = "Caller lacks a lend8:offers read scope"),
        (status = 404, description = "Unknown page")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "admin-ui"
)]
pub async fn get_admin_ui(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(page): Path<String>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, READ_SCOPES).await?;
    let Some(def) = page_definition(&page) else {
        return Err((
            StatusCode::NOT_FOUND,
            format!("Unknown admin UI page: {page}"),
        ));
    };
    Ok(Json(AdminUiResponse::page(def)))
}

/// `GET /v1/admin/overview` - the offer counters.
#[utoipa::path(
    get,
    path = "/v1/admin/overview",
    responses(
        (status = 200, description = "Overview metrics"),
        (status = 403, description = "Caller lacks a lend8:offers read scope")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let metrics: Vec<(&str, &str)> = vec![
        (
            "Offers",
            "SELECT count(*)::BIGINT FROM offers.offers WHERE env_id = $1",
        ),
        (
            "Active",
            "SELECT count(*)::BIGINT FROM offers.offers WHERE env_id = $1 AND status = 'active'",
        ),
        (
            "Accepted",
            "SELECT count(*)::BIGINT FROM offers.offers WHERE env_id = $1 AND status = 'accepted'",
        ),
        (
            "Settlements",
            "SELECT count(*)::BIGINT FROM offers.offer_status_history WHERE env_id = $1",
        ),
    ];
    let mut rows = Vec::with_capacity(metrics.len());
    for (metric, sql) in metrics {
        let value: i64 = sqlx::query_scalar(sql)
            .bind(env_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| db_err())?;
        rows.push(serde_json::json!({ "id": metric, "metric": metric, "value": value }));
    }
    conn.commit().await.map_err(|_| db_err())?;
    Ok(Json(serde_json::Value::Array(rows)))
}

/// `GET /v1/admin/offers` - the offer rows.
#[utoipa::path(
    get,
    path = "/v1/admin/offers",
    responses(
        (status = 200, description = "Offers"),
        (status = 403, description = "Caller lacks a lend8:offers read scope")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_offers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT id, mortgage_id, lender_id, broker_id, status, contacts, rates, types, notes \
         FROM offers.offers WHERE env_id = $1 ORDER BY updated_at DESC LIMIT 200",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    conn.commit().await.map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get("id");
            let mortgage_id: Uuid = row.get("mortgage_id");
            let lender_id: Uuid = row.get("lender_id");
            let broker_id: Uuid = row.get("broker_id");
            let rates: serde_json::Value = row.get("rates");
            let types: serde_json::Value = row.get("types");
            serde_json::json!({
                "id": id.to_string(),
                "mortgage_id": mortgage_id.to_string(),
                "lender_id": lender_id.to_string(),
                "broker_id": broker_id.to_string(),
                "status": row.get::<String, _>("status"),
                "term": types.get("term"),
                "rate_type": types.get("rate_type"),
                "frequency": types.get("frequency"),
                "interest": rates.get("interest"),
                "net": rates.get("net"),
                "notes": row.get::<String, _>("notes"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `POST /v1/admin/offers` - post an offer from the SDUI form.
#[utoipa::path(
    post,
    path = "/v1/admin/offers",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to offers"),
        (status = 400, description = "Invalid form input"),
        (status = 403, description = "Caller lacks lend8:offers:offers:write")
    ),
    security(("lend8:offers:offers:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_create_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, &["lend8:offers:offers:write"]).await?;
    let uuid_field = |key: &str| -> Result<Uuid, (StatusCode, String)> {
        let raw = text_value(&body[key])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("{key} is required")))?;
        Uuid::parse_str(&raw)
            .map_err(|_| (StatusCode::BAD_REQUEST, format!("{key} must be a UUID")))
    };
    let request = crate::handlers::OfferBody {
        mortgage_id: uuid_field("mortgage_id")?,
        lender_id: uuid_field("lender_id")?,
        broker_id: uuid_field("broker_id")?,
        contacts: Some(crate::handlers::Contacts {
            broker: crate::handlers::Contact {
                name: text_value(&body["broker_contact_name"]),
                email: text_value(&body["broker_contact_email"]),
                ..Default::default()
            },
            lender: crate::handlers::Contact {
                name: text_value(&body["lender_contact_name"]),
                email: text_value(&body["lender_contact_email"]),
                ..Default::default()
            },
        }),
        rates: Some(crate::handlers::Rates {
            interest: float_value(&body["interest_rate"]),
            net: float_value(&body["net_rate"]),
            ..Default::default()
        }),
        types: Some(crate::handlers::Types {
            term: float_value(&body["term_years"]),
            rate_type: text_value(&body["rate_type"]),
            frequency: text_value(&body["frequency"]),
            amortization: float_value(&body["amortization_years"]).map(|v| v as i32),
            ..Default::default()
        }),
        notes: text_value(&body["notes"]),
        stop_on: None,
    };
    let _ = crate::handlers::create_offer(State(state), headers, Json(request)).await?;
    Ok(Json(AdminUiResponse::redirect("offers")))
}

/// `GET /v1/admin/settings` - the offers posture rows.
#[utoipa::path(
    get,
    path = "/v1/admin/settings",
    responses(
        (status = 200, description = "Settings"),
        (status = 403, description = "Caller lacks a lend8:offers read scope")
    ),
    security(("lend8:offers:offers:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let rows = vec![
        serde_json::json!({
            "id": "environment",
            "key": "Environment",
            "value": a.env_id().to_string(),
        }),
        serde_json::json!({
            "id": "collections",
            "key": "Collections",
            "value": "posted (lender view) and received (broker view) ride one row",
        }),
        serde_json::json!({
            "id": "settlement",
            "key": "Settlement",
            "value": "a terminal deal settles every active offer to declined",
        }),
    ];
    Ok(Json(serde_json::Value::Array(rows)))
}
