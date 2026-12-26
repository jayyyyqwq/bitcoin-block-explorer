//! A small JSON API and the page that uses it. Everything is built into the
//! program, so it works offline.

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use txdecode::{hex, report::TxReport, xray::xray, Hash32};

use crate::{explorer::Explorer, input::TxInput, Failure};

type App = Arc<Explorer>;

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self.code {
            "NOT_FOUND" => StatusCode::NOT_FOUND,
            _ => StatusCode::BAD_REQUEST,
        };
        (status, Json(self.to_json())).into_response()
    }
}

pub fn router(explorer: Explorer) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../web/style.css"),
                )
            }),
        )
        .route("/api/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/api/analyze", post(analyze))
        .route("/api/blocks", get(blocks))
        .route("/api/block/{id}", get(block))
        .route("/api/tx/{txid}", get(transaction))
        .with_state(Arc::new(explorer))
}

/// Accepts a JSON or bare hex.
async fn analyze(State(app): State<App>, body: String) -> Result<Json<Value>, Failure> {
    let (raw, report) = TxInput::parse(&body)?.analyze()?;
    transaction_json(&app, &raw, &report, None)
}

async fn blocks(State(app): State<App>) -> Json<Value> {
    Json(json!({ "ok": true, "network": app.store().network(), "blocks": app.blocks() }))
}

async fn block(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, Failure> {
    let index = app
        .find_block(&id)
        .ok_or_else(|| Failure::new("NOT_FOUND", "no such block in this file"))?;
    let rows = app.rows(index)?;
    Ok(Json(
        json!({ "ok": true, "block": app.blocks()[index], "transactions": rows }),
    ))
}

async fn transaction(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<Json<Value>, Failure> {
    let txid: Hash32 = id.parse()?;
    let found = app
        .transaction(&txid)
        .ok_or_else(|| Failure::new("NOT_FOUND", "no such transaction in this file"))??;
    transaction_json(&app, &found.raw, &found.report, Some(found.block))
}

fn transaction_json(
    app: &Explorer,
    raw: &[u8],
    report: &TxReport,
    block: Option<usize>,
) -> Result<Json<Value>, Failure> {
    let sources: Vec<bool> = report
        .vin
        .iter()
        .map(|input| app.contains(&input.txid))
        .collect();
    Ok(Json(json!({
        "ok": true,
        "tx": report,
        "raw": hex::encode(raw),
        "xray": xray(raw)?,
        "block": block.map(|index| &app.blocks()[index]),
        // Which inputs come from a transaction that can be opened too.
        "source_in_file": sources,
    })))
}
