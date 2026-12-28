// Copyright 2026 Seungjin Kim
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// http://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or http://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use crate::wasi_http::http_request;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use wasip3 as bindings;

#[derive(Serialize)]
struct JsonRpcRequest {
    jsonrpc: String,
    method: String,
    params: serde_json::Value,
    id: i32,
}

#[derive(Deserialize)]
struct JsonRpcResponse {
    result: Option<serde_json::Value>,
    error: Option<serde_json::Value>,
}

fn rpc_config() -> Result<(String, String, i64)> {
    let endpoint = env::var("RPC_ENDPOINT")
        .map_err(|_| anyhow::anyhow!("RPC_ENDPOINT not set"))?;
    let token = env::var("LACHUOI_TOKEN")
        .map_err(|_| anyhow::anyhow!("LACHUOI_TOKEN not set"))?;
    let app_id = env::var("APP_ID")
        .map_err(|_| anyhow::anyhow!("APP_ID not set"))?
        .parse::<i64>()?;
    Ok((endpoint, token, app_id))
}

fn use_turso() -> bool {
    env::var("TURSO_DATABASE_URL")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

fn turso_table_name() -> Result<String> {
    let raw = env::var("TURSO_KV_TABLE")
        .unwrap_or_else(|_| "newspenguin_rss_bot_storage".to_string());
    let name = raw.trim();
    let name = if name.is_empty() {
        "newspenguin_rss_bot_storage"
    } else {
        name
    };
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(anyhow::anyhow!("Invalid TURSO_KV_TABLE: {}", name));
    }
    Ok(name.to_string())
}

fn turso_config() -> Result<(String, String, String)> {
    let url_raw = env::var("TURSO_DATABASE_URL")
        .map_err(|_| anyhow::anyhow!("TURSO_DATABASE_URL not set"))?;
    let mut url = url_raw.trim().to_string();
    if url.starts_with("libsql://") {
        url = url.replace("libsql://", "https://");
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        url = format!("https://{}", url);
    }
    let token = env::var("TURSO_AUTH_TOKEN")
        .map_err(|_| anyhow::anyhow!("TURSO_AUTH_TOKEN not set"))?;
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err(anyhow::anyhow!("TURSO_AUTH_TOKEN is empty"));
    }
    Ok((url, token, turso_table_name()?))
}

pub fn ensure_configured() -> Result<()> {
    if use_turso() {
        turso_config().map(|_| ())
    } else {
        rpc_config().map(|_| ())
    }
}

pub async fn init() -> Result<()> {
    if use_turso() {
        let (_, _, table) = turso_config()?;
        execute_sql(
            &format!(
                "CREATE TABLE IF NOT EXISTS {} (key TEXT PRIMARY KEY, value TEXT, \
                 created_at DATETIME DEFAULT CURRENT_TIMESTAMP, \
                 updated_at DATETIME DEFAULT CURRENT_TIMESTAMP)",
                table
            ),
            vec![],
        )
        .await?;
    }
    Ok(())
}

async fn execute_sql(sql: &str, args: Vec<Value>) -> Result<Value> {
    let (url, token, _) = turso_config()?;

    let pipeline = json!({
        "requests": [
            {"type": "execute", "stmt": {"sql": sql, "args": args}},
            {"type": "close"}
        ]
    });
    let body = serde_json::to_vec(&pipeline)?;
    let headers = vec![
        (
            "Authorization".to_string(),
            format!("Bearer {}", token).into_bytes(),
        ),
        (
            "Content-Type".to_string(),
            "application/json".to_string().into_bytes(),
        ),
    ];

    let full_url = format!("{}/v2/pipeline", url.trim_end_matches('/'));
    let resp_body = http_request(
        bindings::http::types::Method::Post,
        &full_url,
        headers,
        Some(body),
    )
    .await?;

    let resp: Value = serde_json::from_slice(&resp_body)?;
    let result = resp
        .get("results")
        .and_then(|r| r.get(0))
        .ok_or_else(|| {
            anyhow::anyhow!("No results in pipeline response from {}", full_url)
        })?;
    if let Some(error) = result.get("error") {
        return Err(anyhow::anyhow!(
            "Turso error at {}: {}",
            full_url,
            error
        ));
    }
    let response = result.get("response").ok_or_else(|| {
        anyhow::anyhow!("No response in pipeline result from {}", full_url)
    })?;
    Ok(response.clone())
}

fn cell_value(cell: &Value) -> Option<String> {
    match cell {
        Value::String(s) => Some(s.clone()),
        Value::Object(_) => match cell.get("value") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Null) | None => None,
            Some(v) => Some(v.to_string()),
        },
        Value::Null => None,
        v => Some(v.to_string()),
    }
}

fn value_as_i64(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
}

async fn call_rpc(
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value> {
    let (endpoint, token, app_id) = rpc_config()?;

    let mut rpc_params = params;
    if let Some(obj) = rpc_params.as_object_mut() {
        obj.insert("token".to_string(), json!(token));
        obj.insert("task_id".to_string(), json!(app_id));
    }

    let request = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        method: method.to_string(),
        params: rpc_params,
        id: 1,
    };

    let body = serde_json::to_vec(&request)?;
    let headers = vec![(
        "Content-Type".to_string(),
        "application/json".to_string().into_bytes(),
    )];

    let resp_body = http_request(
        bindings::http::types::Method::Post,
        &endpoint,
        headers,
        Some(body),
    )
    .await?;

    let resp: JsonRpcResponse = serde_json::from_slice(&resp_body)?;
    if let Some(error) = resp.error {
        return Err(anyhow::anyhow!("JSON-RPC error: {}", error));
    }

    resp.result
        .ok_or_else(|| anyhow::anyhow!("Missing result in JSON-RPC response"))
}

pub async fn get_kv(_app_id: i64, key: &str) -> Result<Option<String>> {
    if use_turso() {
        let (_, _, table) = turso_config()?;
        let resp = execute_sql(
            &format!("SELECT value FROM {} WHERE key = ?", table),
            vec![json!({"type": "text", "value": key})],
        )
        .await?;
        return Ok(resp
            .pointer("/result/rows/0/0")
            .and_then(cell_value));
    }

    let resp = call_rpc("get_kv", json!({ "key": key })).await?;
    match resp {
        Value::String(s) => Ok(Some(s)),
        _ => Ok(None),
    }
}

pub async fn set_kv(_app_id: i64, key: &str, value: &str) -> Result<()> {
    if use_turso() {
        let (_, _, table) = turso_config()?;
        execute_sql(
            &format!(
                "INSERT INTO {} (key, value) VALUES (?, ?) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, \
                 updated_at = CURRENT_TIMESTAMP",
                table
            ),
            vec![
                json!({"type": "text", "value": key}),
                json!({"type": "text", "value": value}),
            ],
        )
        .await?;
        return Ok(());
    }

    call_rpc("set_kv", json!({ "key": key, "value": value })).await?;
    Ok(())
}

pub async fn delete_kv(_app_id: i64, key: &str) -> Result<()> {
    if use_turso() {
        let (_, _, table) = turso_config()?;
        execute_sql(
            &format!("DELETE FROM {} WHERE key = ?", table),
            vec![json!({"type": "text", "value": key})],
        )
        .await?;
        return Ok(());
    }

    call_rpc("set_kv", json!({ "key": key, "value": Value::Null })).await?;
    Ok(())
}

pub async fn list_kv(_app_id: i64) -> Result<HashMap<String, String>> {
    if use_turso() {
        let (_, _, table) = turso_config()?;
        let resp =
            execute_sql(&format!("SELECT key, value FROM {}", table), vec![])
                .await?;
        let mut res = HashMap::new();
        if let Some(rows) =
            resp.pointer("/result/rows").and_then(|r| r.as_array())
        {
            for row in rows {
                if let Some(cols) = row.as_array() {
                    if let (Some(k), Some(v)) = (
                        cols.first().and_then(cell_value),
                        cols.get(1).and_then(cell_value),
                    ) {
                        res.insert(k, v);
                    }
                }
            }
        }
        return Ok(res);
    }

    let resp = call_rpc("get_kv", json!({ "key": Value::Null })).await?;
    match resp {
        Value::Object(map) => {
            let mut res = HashMap::new();
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    res.insert(k, s.to_string());
                }
            }
            Ok(res)
        }
        _ => Ok(HashMap::new()),
    }
}

pub async fn check_link_published(app_id: i64, link: &str) -> Result<bool> {
    // Unique key per link
    let key = format!("link:{}", link);
    Ok(get_kv(app_id, &key).await?.is_some())
}

/// Atomically claim a link *before* posting it.
///
/// Returns `true` if this call created the record (the caller owns the post),
/// or `false` if the link was already claimed or posted.
///
/// On Turso the claim is a single `INSERT ... ON CONFLICT DO NOTHING`, so
/// overlapping runs cannot both claim the same link.
pub async fn try_claim_link(app_id: i64, link: &str) -> Result<bool> {
    let key = format!("link:{}", link);
    let now = chrono::Utc::now().to_rfc3339();

    if use_turso() {
        let (_, _, table) = turso_config()?;
        let resp = execute_sql(
            &format!(
                "INSERT INTO {} (key, value) VALUES (?, ?) \
                 ON CONFLICT(key) DO NOTHING",
                table
            ),
            vec![
                json!({"type": "text", "value": key}),
                json!({"type": "text", "value": now}),
            ],
        )
        .await?;
        let written = resp
            .pointer("/result/rows_written")
            .and_then(value_as_i64)
            .or_else(|| {
                resp.pointer("/result/affected_row_count")
                    .and_then(value_as_i64)
            })
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Missing rows_written in Turso insert response for {}",
                    key
                )
            })?;
        return Ok(written > 0);
    }

    // The La Chuoi KV store has no atomic compare-and-set; fall back to a
    // best-effort check-then-set (single-instance runs are unaffected).
    if get_kv(app_id, &key).await?.is_some() {
        return Ok(false);
    }
    set_kv(app_id, &key, &now).await?;
    Ok(true)
}

/// Release a claim created by `try_claim_link` (e.g. when posting failed) so
/// the next run can retry the link.
pub async fn release_posted_link(app_id: i64, link: &str) -> Result<()> {
    let key = format!("link:{}", link);
    delete_kv(app_id, &key).await
}

pub async fn delete_old_posted_messages(app_id: i64) -> Result<()> {
    let all = list_kv(app_id).await?;
    let now = chrono::Utc::now();
    let week_ago = now - chrono::Duration::days(7);

    for (k, v) in all {
        if k.starts_with("link:") {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&v) {
                if dt.with_timezone(&chrono::Utc) < week_ago {
                    let _ = delete_kv(app_id, &k).await;
                }
            }
        }
    }
    Ok(())
}
