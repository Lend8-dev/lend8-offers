// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Lend8:Offers
// SPDX-License-Identifier: Apache-2.0

//! Sentin8:Bus consumer for `lend8:offers` - reacts to the cross-service
//! events this service consumes.
//!
//! Consumes `lend8:mortgages:mortgage:status` and settles every active offer
//! when the deal reaches a terminal status.

use std::time::Duration;

use futures_util::StreamExt;
use sqlx::PgPool;

/// Consumer group - stable per replica set.
const CONSUMER_GROUP: &str = "lend8:offers:events";

const RECONNECT_DELAY: Duration = Duration::from_secs(2);

/// Spawn the consumer. Never blocks boot: the router must bind first.
pub fn spawn(pool: PgPool, bus_client: sentin8::bus::client::BusClient) {
    tokio::spawn(async move {
        run(pool, bus_client).await;
    });
}

async fn run(pool: PgPool, bus_client: sentin8::bus::client::BusClient) {
    tracing::info!("offers: bus consumer started (group={CONSUMER_GROUP})");
    loop {
        match bus_client.sse_consume("lend8", CONSUMER_GROUP).await {
            Ok(resp) => {
                tracing::info!("offers: SSE connected to 'lend8'");
                sse_loop(&pool, &bus_client, resp).await;
                tracing::info!("offers: SSE disconnected - reconnecting");
            }
            Err(e) => {
                tracing::warn!(error = %e, "offers: SSE consume failed");
            }
        }
        tokio::time::sleep(RECONNECT_DELAY).await;
    }
}

async fn sse_loop(
    pool: &PgPool,
    bus_client: &sentin8::bus::client::BusClient,
    resp: reqwest::Response,
) {
    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "offers: SSE stream error");
                return;
            }
        };
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(blank) = buffer.find("\n\n") {
            let event = buffer[..blank].to_string();
            buffer.drain(..blank + 2);
            let data = event
                .lines()
                .filter_map(|l| l.strip_prefix("data:").map(|s| s.trim_start()))
                .collect::<Vec<_>>()
                .join("");
            if data.is_empty() {
                continue;
            }
            let msg: sentin8::bus::contracts::Message = match serde_json::from_str(&data) {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!(error = %e, "offers: unparseable message");
                    continue;
                }
            };
            dispatch(pool, &msg).await;
            if let Err(e) = bus_client.ack("lend8", CONSUMER_GROUP, &msg.message_id).await {
                tracing::warn!(error = %e, message_id = %msg.message_id, "offers: ack failed");
            }
        }
    }
}

/// Dispatch one consumed message.
pub async fn dispatch(pool: &PgPool, msg: &sentin8::bus::contracts::Message) {
    let env_id = match uuid::Uuid::parse_str(&msg.env_id) {
        Ok(id) => id,
        Err(_) => return,
    };
    if msg.event_type != "lend8:mortgages:mortgage:status" {
        return;
    }
    let terminal = msg
        .payload
        .get("terminal")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !terminal {
        return;
    }
    let Some(mortgage_id) = msg
        .payload
        .get("mortgage_id")
        .and_then(|v| v.as_str())
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
    else {
        return;
    };
    if let Err(e) = crate::offers_store::settle_for_mortgage(pool, env_id, mortgage_id, "declined")
        .await
    {
        tracing::warn!(error = %e, "offers: settle on terminal status failed");
    }
}
