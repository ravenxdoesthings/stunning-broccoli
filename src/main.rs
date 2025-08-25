
use axum::{routing::get, Router, response::IntoResponse, extract::Path};
use dotenvy::dotenv;
use std::env;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use prometheus::{Encoder, TextEncoder, Counter, Gauge, register_counter, register_gauge};
use std::net::SocketAddr;
use diesel::prelude::*;
use diesel::r2d2::{self, ConnectionManager};
use std::sync::OnceLock;

mod eve;

// Type alias for connection pool
pub type DbPool = r2d2::Pool<ConnectionManager<PgConnection>>;

// Shared application state
#[derive(Clone)]
pub struct AppState {
    // We could add other shared state here if needed in the future
}

// Initialize some basic metrics
static HTTP_REQUESTS_TOTAL: OnceLock<Counter> = OnceLock::new();
static HTTP_REQUEST_DURATION: OnceLock<Gauge> = OnceLock::new();

fn init_metrics() {
    let requests_counter = register_counter!("http_requests_total", "Total number of HTTP requests").unwrap();
    let duration_gauge = register_gauge!("http_request_duration_seconds", "HTTP request duration in seconds").unwrap();
    
    HTTP_REQUESTS_TOTAL.set(requests_counter).unwrap();
    HTTP_REQUEST_DURATION.set(duration_gauge).unwrap();
}

async fn metrics_handler() -> impl IntoResponse {
    // Increment the requests counter
    if let Some(counter) = HTTP_REQUESTS_TOTAL.get() {
        counter.inc();
    }
    
    let registry = prometheus::default_registry();
    let metric_families = registry.gather();
    let mut buffer = vec![];
    let encoder = TextEncoder::new();
    let content_type = encoder.format_type().to_string();
    encoder.encode(&metric_families, &mut buffer).unwrap();
    (
        [("Content-Type", content_type)],
        String::from_utf8(buffer).unwrap(),
    )
}

async fn index_handler() -> &'static str {
    "Hello, World!"
}

async fn eve_types_count() -> impl IntoResponse {
    let count = eve::get_inv_types_count();
    format!("Loaded {} EVE inventory types", count)
}

async fn eve_type_lookup(
    Path(type_id): Path<i64>
) -> impl IntoResponse {
    match eve::get_inv_type(type_id) {
        Some(inv_type) => {
            serde_json::to_string_pretty(inv_type).unwrap_or_else(|_| "Error serializing".to_string())
        }
        None => format!("Type ID {} not found", type_id)
    }
}

async fn market_orders(
    Path((region_id, type_id, order_type)): Path<(i64, i64, String)>
) -> impl IntoResponse {
    match eve::market::get_market_orders(region_id, type_id, order_type).await {
        Ok(response) => {
            match serde_json::to_string_pretty(&response) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

async fn market_orders_all(
    Path((region_id, type_id, order_type)): Path<(i64, i64, String)>
) -> impl IntoResponse {
    match eve::market::get_all_market_orders(region_id, type_id, order_type).await {
        Ok(orders) => {
            match serde_json::to_string_pretty(&orders) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

async fn market_complete_data(
    Path((region_id, type_id)): Path<(i64, i64)>
) -> impl IntoResponse {
    match eve::market::get_complete_market_data(region_id, type_id).await {
        Ok(response) => {
            match serde_json::to_string_pretty(&response) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

async fn market_system_data(
    Path((region_id, type_id, system_id)): Path<(i64, i64, i32)>
) -> impl IntoResponse {
    match eve::market::get_complete_market_data(region_id, type_id).await {
        Ok(response) => {
            let filtered_response = response.filter_by_system(system_id);
            match serde_json::to_string_pretty(&filtered_response) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

async fn find_trades(
    Path(region_id): Path<i64>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    // Parse query parameters with defaults
    let buy_broker_fee: f64 = params.get("buy_broker_fee").and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let sell_broker_fee: f64 = params.get("sell_broker_fee").and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let sales_tax: f64 = params.get("sales_tax").and_then(|s| s.parse().ok()).unwrap_or(8.0);
    let amount: usize = params.get("amount").and_then(|s| s.parse().ok()).unwrap_or(10);

    match eve::market::find_best_trades(region_id, None, buy_broker_fee, sell_broker_fee, sales_tax, amount).await {
        Ok(trades) => {
            match serde_json::to_string_pretty(&trades) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

async fn find_trades_in_system(
    Path(region_id): Path<i64>,
    Path(system_id): Path<i32>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    // Parse query parameters with defaults
    let buy_broker_fee: f64 = params.get("buy_broker_fee").and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let sell_broker_fee: f64 = params.get("sell_broker_fee").and_then(|s| s.parse().ok()).unwrap_or(5.0);
    let sales_tax: f64 = params.get("sales_tax").and_then(|s| s.parse().ok()).unwrap_or(8.0);
    let amount: usize = params.get("amount").and_then(|s| s.parse().ok()).unwrap_or(10);

    match eve::market::find_best_trades(region_id, Some(system_id), buy_broker_fee, sell_broker_fee, sales_tax, amount).await {
        Ok(trades) => {
            // let filtered = 
            match serde_json::to_string_pretty(&trades) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

async fn market_types(
    Path(region_id): Path<i64>
) -> impl IntoResponse {
    match eve::market::get_market_types(region_id).await {
        Ok(type_ids) => {
            match serde_json::to_string_pretty(&type_ids) {
                Ok(json) => (axum::http::StatusCode::OK, json),
                Err(_) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Error serializing response".to_string()),
            }
        }
        Err(e) => (axum::http::StatusCode::BAD_REQUEST, format!("Error: {}", e)),
    }
}

fn init_tracing() {
    // Simple tracing setup without OpenTelemetry for now
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::from_default_env())
        .with(tracing_subscriber::fmt::layer())
        .init();
}

#[tokio::main]
async fn main() {
    dotenv().ok();
    init_tracing();
    init_metrics();

    // Initialize the inventory data
    tracing::info!("Loading EVE inventory data...");
    eve::init_inv_types().await;
    let inv_types_count = eve::get_inv_types_count();
    tracing::info!("Loaded {} EVE inventory types", inv_types_count);
    
    // Create shared application state
    let state = AppState {
        // Empty for now, could add database pool or other shared resources
    };

    // Diesel Postgres pool
    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let manager = ConnectionManager::<PgConnection>::new(database_url);
    let _pool = r2d2::Pool::builder().build(manager).expect("Failed to create pool.");

    // Axum app with state
    let app = Router::new()
        .route("/metrics", get(metrics_handler))
        .route("/", get(index_handler))
        .route("/eve/types/count", get(eve_types_count))
        .route("/eve/types/{type_id}", get(eve_type_lookup))
        .route("/market/{region_id}/{type_id}/{order_type}", get(market_orders))
        .route("/market/{region_id}/{type_id}/{order_type}/all", get(market_orders_all))
        .route("/market/{region_id}/{type_id}/complete", get(market_complete_data))
        .route("/market/{region_id}/{type_id}/system/{system_id}", get(market_system_data))
        .route("/market/{region_id}/types", get(market_types))
        .route("/trades/{region_id}/{system_id}", get(find_trades_in_system))
        .route("/trades/{region_id}", get(find_trades))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));
    tracing::info!("listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app)
        .await
        .unwrap();
}
