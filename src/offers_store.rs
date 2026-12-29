// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Offers settlement persistence - the shared path the HTTP settle route and
//! the Bus consumer both call (`DESIGN.md` §4).

use uuid::Uuid;

/// Settle every active offer on a deal to a terminal status.
///
/// The settlement writes one status history row and one settled event per
/// offer in one transaction.
pub async fn settle_for_mortgage(
    pool: &sqlx::PgPool,
    env_id: Uuid,
    mortgage_id: Uuid,
    status: &str,
) -> Result<usize, sqlx::Error> {
    let mut conn = pool.begin().await?;
    sqlx::query("SELECT sentin8_set_tenant_context($1)")
        .bind(env_id)
        .execute(&mut *conn)
        .await?;
    let settled = sqlx::query(
        "UPDATE offers.offers SET status = $3, updated_at = now() \
         WHERE env_id = $1 AND mortgage_id = $2 AND status = 'active' \
         RETURNING id",
    )
    .bind(env_id)
    .bind(mortgage_id)
    .bind(status)
    .fetch_all(&mut *conn)
    .await?;
    for row in &settled {
        use sqlx::Row;
        let id: Uuid = row.get("id");
        sqlx::query(
            "INSERT INTO offers.offer_status_history (env_id, offer_id, status) VALUES ($1, $2, $3)",
        )
        .bind(env_id)
        .bind(id)
        .bind(status)
        .execute(&mut *conn)
        .await?;
        let payload = serde_json::json!({
            "offer_id": id,
            "mortgage_id": mortgage_id,
            "status": status,
        });
        let _ = sentin8::bus::outbox::insert_outbox_row(
            &mut *conn,
            env_id,
            "offers",
            "lend8:offers:offer:settled",
            &payload,
        )
        .await;
    }
    conn.commit().await?;
    Ok(settled.len())
}
