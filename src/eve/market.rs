use serde::{Deserialize, Serialize};
use crate::eve::get_type_name;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MarketOrder {
    pub duration: i32,
    pub is_buy_order: bool,
    pub issued: String, // ISO 8601 date
    pub location_id: i64,
    pub min_volume: i32,
    pub order_id: i64,
    pub price: f64,
    pub range: String, // "station", "solarsystem", "region", or jump range
    pub system_id: i32,
    pub type_id: i32,
    pub volume_remain: i64,
    pub volume_total: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TradeOpportunity {
    pub type_id: i32,
    pub type_name: Option<String>, // Will be populated if we have inventory data
    pub max_buy_price: f64,
    pub min_sell_price: f64,
    pub raw_margin: f64,        // Before fees and taxes
    pub buy_broker_fee: f64,    // Fee paid when buying
    pub sell_broker_fee: f64,   // Fee paid when selling
    pub sales_tax: f64,         // Tax paid when selling
    pub net_margin: f64,        // After all fees and taxes
    pub max_tradeable_volume: i64, // Limited by available buy/sell volumes
    pub potential_profit: f64,  // net_margin * max_tradeable_volume
}

#[derive(Debug, Clone, Serialize)]
pub struct MarketOrdersResponse {
    pub orders: Vec<MarketOrder>,
    pub total_pages: i32,
    pub current_page: i32,
    pub min_sell: Option<f64>,  // Minimum price of sell orders (best ask)
    pub max_buy: Option<f64>,   // Maximum price of buy orders (best bid)
    pub margin: Option<f64>,    // Difference between min_sell and max_buy
    pub moved_sell: i64,        // Sum of (total - remaining) volume for sell orders
    pub moved_buy: i64,         // Sum of (total - remaining) volume for buy orders
    pub demand: i64,            // Sum of remaining volume for buy orders
    pub supply: i64,            // Sum of remaining volume for sell orders
}

#[derive(Debug)]
pub enum OrderType {
    Buy,
    Sell,
}

impl ToString for OrderType {
    fn to_string(&self) -> String {
        match self {
            OrderType::Buy => "buy".to_string(),
            OrderType::Sell => "sell".to_string(),
        }
    }
}

impl TryFrom<String> for OrderType {
    type Error = String;
    
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.to_lowercase().as_str() {
            "buy" => Ok(OrderType::Buy),
            "sell" => Ok(OrderType::Sell),
            _ => Err(format!("Invalid order_type: {}. Must be 'buy' or 'sell'", value))
        }
    }
}

fn calculate_market_stats(orders: &[MarketOrder]) -> (Option<f64>, Option<f64>, Option<f64>, i64, i64, i64, i64) {
    let mut min_sell: Option<f64> = None;
    let mut max_buy: Option<f64> = None;
    let mut moved_sell: i64 = 0;
    let mut moved_buy: i64 = 0;
    let mut demand: i64 = 0;
    let mut supply: i64 = 0;

    for order in orders {
        if order.is_buy_order {
            // Buy order statistics - find highest buy price (best bid)
            match max_buy {
                None => max_buy = Some(order.price),
                Some(current_max) => {
                    if order.price > current_max {
                        max_buy = Some(order.price);
                    }
                }
            }
            moved_buy += order.volume_total - order.volume_remain;
            demand += order.volume_remain;
        } else {
            // Sell order statistics - find lowest sell price (best ask)
            match min_sell {
                None => min_sell = Some(order.price),
                Some(current_min) => {
                    if order.price < current_min {
                        min_sell = Some(order.price);
                    }
                }
            }
            moved_sell += order.volume_total - order.volume_remain;
            supply += order.volume_remain;
        }
    }

    let margin = match (min_sell, max_buy) {
        (Some(sell), Some(buy)) => Some(sell - buy),
        _ => None,
    };

    (min_sell, max_buy, margin, moved_sell, moved_buy, demand, supply)
}

impl MarketOrdersResponse {
    /// Create a MarketOrdersResponse from a complete list of orders with calculated statistics
    pub fn from_all_orders(orders: Vec<MarketOrder>) -> Self {
        let (min_sell, max_buy, margin, moved_sell, moved_buy, demand, supply) = calculate_market_stats(&orders);
        
        Self {
            orders,
            total_pages: 1, // Not meaningful when we have all orders
            current_page: 1, // Not meaningful when we have all orders
            min_sell,
            max_buy,
            margin,
            moved_sell,
            moved_buy,
            demand,
            supply,
        }
    }

    /// Filter orders by system_id and return a new MarketOrdersResponse with recalculated statistics
    pub fn filter_by_system(&self, system_id: i32) -> Self {
        let filtered_orders: Vec<MarketOrder> = self.orders
            .iter()
            .filter(|order| order.system_id == system_id)
            .cloned()
            .collect();

        let (min_sell, max_buy, margin, moved_sell, moved_buy, demand, supply) = calculate_market_stats(&filtered_orders);

        Self {
            orders: filtered_orders,
            total_pages: 1, // Not meaningful for filtered data
            current_page: 1, // Not meaningful for filtered data  
            min_sell,
            max_buy,
            margin,
            moved_sell,
            moved_buy,
            demand,
            supply,
        }
    }
}

pub async fn get_market_orders(
    region_id: i64,
    type_id: i64,
    order_type: String,
) -> Result<MarketOrdersResponse, Box<dyn std::error::Error + Send + Sync>> {
    // Validate order_type
    let order_type_enum = OrderType::try_from(order_type.clone())?;
    
    // Start with page 1
    let page = 1;
    
    let client = reqwest::Client::new();
    let url = format!(
        "https://esi.evetech.net/latest/markets/{}/orders/?order_type={}&type_id={}&page={}",
        region_id, 
        order_type_enum.to_string(), 
        type_id, 
        page
    );

    let response = client
        .get(&url)
        .header("User-Agent", "stunning-broccoli-api/0.1.0")
        .send()
        .await?;

    // Extract total pages from headers
    let total_pages = response
        .headers()
        .get("x-pages")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(1);

    let orders: Vec<MarketOrder> = response.json().await?;

    // Calculate market statistics
    let (min_sell, max_buy, margin, moved_sell, moved_buy, demand, supply) = calculate_market_stats(&orders);

    Ok(MarketOrdersResponse {
        orders,
        total_pages,
        current_page: page,
        min_sell,
        max_buy,
        margin,
        moved_sell,
        moved_buy,
        demand,
        supply,
    })
}

pub async fn get_all_market_orders(
    region_id: i64,
    type_id: i64,
    order_type: String,
) -> Result<MarketOrdersResponse, Box<dyn std::error::Error + Send + Sync>> {
    // Validate order_type
    let order_type_enum = OrderType::try_from(order_type.clone())?;
    
    // Get first page to determine total pages
    let first_response = get_market_orders(region_id, type_id, order_type.clone()).await?;
    let total_pages = first_response.total_pages;
    let mut all_orders = first_response.orders;

    // If there are more pages, fetch them
    if total_pages > 1 {
        let client = reqwest::Client::new();
        
        // Create futures for all remaining pages
        let mut futures = Vec::new();
        for page in 2..=total_pages {
            let url = format!(
                "https://esi.evetech.net/latest/markets/{}/orders/?order_type={}&type_id={}&page={}",
                region_id, 
                order_type_enum.to_string(), 
                type_id, 
                page
            );
            
            let client = client.clone();
            let future = async move {
                let response = client
                    .get(&url)
                    .header("User-Agent", "stunning-broccoli-api/0.1.0")
                    .send()
                    .await?;
                    
                let orders: Vec<MarketOrder> = response.json().await?;
                Result::<Vec<MarketOrder>, Box<dyn std::error::Error + Send + Sync>>::Ok(orders)
            };
            
            futures.push(future);
        }
        
        // Execute all requests concurrently
        let results = futures::future::try_join_all(futures).await?;
        
        // Combine all results
        for page_orders in results {
            all_orders.extend(page_orders);
        }
    }

    Ok(MarketOrdersResponse::from_all_orders(all_orders))
}

pub async fn get_complete_market_data(
    region_id: i64,
    type_id: i64,
) -> Result<MarketOrdersResponse, Box<dyn std::error::Error + Send + Sync>> {
    // Fetch both buy and sell orders concurrently
    let (buy_result, sell_result) = tokio::join!(
        get_all_market_orders(region_id, type_id, "buy".to_string()),
        get_all_market_orders(region_id, type_id, "sell".to_string())
    );
    
    let buy_response = buy_result?;
    let sell_response = sell_result?;
    
    // Combine all orders
    let mut all_orders = buy_response.orders;
    all_orders.extend(sell_response.orders);
    
    Ok(MarketOrdersResponse::from_all_orders(all_orders))
}

/// Find the best trading opportunities by margin in a region
/// 
/// # Parameters
/// - `region_id`: The region to search for trades
/// - `buy_broker_fee`: Broker fee percentage for buy orders (e.g., 5.0 for 5%)
/// - `sell_broker_fee`: Broker fee percentage for sell orders (e.g., 5.0 for 5%)  
/// - `sales_tax`: Sales tax percentage (e.g., 8.0 for 8%)
/// - `amount`: Number of best trades to return
pub async fn find_best_trades(
    region_id: i64,
    system_id: Option<i32>,
    buy_broker_fee: f64,
    sell_broker_fee: f64,
    sales_tax: f64,
    amount: usize,
) -> Result<Vec<TradeOpportunity>, Box<dyn std::error::Error + Send + Sync>> {
    // Get all types that have market orders in the region
    let all_market_types = get_market_types(region_id).await?;
    
    let mut trade_opportunities = Vec::new();
    
    // Fetch market data for each item concurrently
    let futures: Vec<_> = all_market_types.iter().map(|&type_id| {
        let region_id = region_id;
        async move {
            match get_complete_market_data(region_id, type_id as i64).await {
                Ok(market_data) => Some((type_id, market_data)),
                Err(_) => None,
            }
        }
    }).collect();
    
    let results = futures::future::join_all(futures).await;
    
    for result in results {
        if let Some((type_id, mut market_data)) = result {
            if let Some(system_id) = system_id {
                // Filter market data by system if specified
                let filtered_data = market_data.filter_by_system(system_id);
                if filtered_data.orders.is_empty() {
                    continue; // No orders in this system
                }
                market_data = filtered_data;
            }

            if let (Some(max_buy), Some(min_sell)) = (market_data.max_buy, market_data.min_sell) {
                // Only consider profitable trades (negative margin means arbitrage opportunity)
                if max_buy > min_sell {
                    let raw_margin = max_buy - min_sell;
                    
                    // Calculate fees and taxes
                    let buy_fee = max_buy * (buy_broker_fee / 100.0);
                    let sell_fee = min_sell * (sell_broker_fee / 100.0);
                    let tax = min_sell * (sales_tax / 100.0);
                    
                    let net_margin = raw_margin - buy_fee - sell_fee - tax;
                    
                    // Calculate maximum tradeable volume (limited by available orders)
                    let max_tradeable_volume = std::cmp::min(market_data.demand, market_data.supply);
                    
                    let potential_profit = net_margin * max_tradeable_volume as f64;
                    
                    trade_opportunities.push(TradeOpportunity {
                        type_id,
                        type_name: get_type_name(type_id),
                        max_buy_price: max_buy,
                        min_sell_price: min_sell,
                        raw_margin,
                        buy_broker_fee: buy_fee,
                        sell_broker_fee: sell_fee,
                        sales_tax: tax,
                        net_margin,
                        max_tradeable_volume,
                        potential_profit,
                    });
                }
            }
        }
    }
    
    // Sort by net margin (best margin first)
    trade_opportunities.sort_by(|a, b| b.net_margin.partial_cmp(&a.net_margin).unwrap());
    
    // Return the requested amount
    trade_opportunities.truncate(amount);
    Ok(trade_opportunities)
}

/// Get all type IDs that have market orders in a region
/// 
/// # Parameters
/// - `region_id`: The region to fetch type IDs for
/// 
/// # Returns
/// A vector of type IDs that have active market orders in the region
pub async fn get_market_types(region_id: i64) -> Result<Vec<i32>, Box<dyn std::error::Error + Send + Sync>> {
    let client = reqwest::Client::new();
    let mut all_type_ids = Vec::new();
    
    // Start with page 1 to get total pages
    let url = format!(
        "https://esi.evetech.net/latest/markets/{}/types/?page=1",
        region_id
    );

    let response = client
        .get(&url)
        .header("User-Agent", "stunning-broccoli-api/0.1.0")
        .send()
        .await?;

    // Extract total pages from headers
    let total_pages = response
        .headers()
        .get("x-pages")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(1);

    // Get first page data
    let page1_types: Vec<i32> = response.json().await?;
    all_type_ids.extend(page1_types);

    // If there are more pages, fetch them concurrently
    if total_pages > 1 {
        let mut futures = Vec::new();
        
        for page in 2..=total_pages {
            let client_clone = client.clone();
            let url = format!(
                "https://esi.evetech.net/latest/markets/{}/types/?page={}",
                region_id, page
            );
            
            futures.push(async move {
                let response = client_clone
                    .get(&url)
                    .header("User-Agent", "stunning-broccoli-api/0.1.0")
                    .send()
                    .await?;
                    
                let types: Vec<i32> = response.json().await?;
                Ok::<Vec<i32>, Box<dyn std::error::Error + Send + Sync>>(types)
            });
        }
        
        let results = futures::future::join_all(futures).await;
        
        for result in results {
            match result {
                Ok(types) => all_type_ids.extend(types),
                Err(e) => eprintln!("Error fetching page: {}", e),
            }
        }
    }
    
    // Sort the type IDs for consistent output
    all_type_ids.sort();
    Ok(all_type_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_market_orders() {
        // Test with Tritanium (type_id 34) in The Forge (region_id 10000002)
        let result = get_market_orders(10000002, 34, "buy".to_string()).await;
        assert!(result.is_ok());
        
        let response = result.unwrap();
        assert!(response.total_pages >= 1);
        assert_eq!(response.current_page, 1);
        assert!(!response.orders.is_empty());
        
        // Test calculated statistics
        assert!(response.demand >= 0);
        assert!(response.supply >= 0);
        assert!(response.moved_buy >= 0);
        assert!(response.moved_sell >= 0);
        
        // For buy orders, max_buy should be Some and min_sell should be None
        assert!(response.max_buy.is_some());
        
        // Verify all orders are buy orders for the correct type
        for order in response.orders {
            assert!(order.is_buy_order);
            assert_eq!(order.type_id, 34);
        }
    }

    #[tokio::test]
    async fn test_get_all_market_orders() {
        // Test the all orders function
        let result = get_all_market_orders(10000002, 34, "buy".to_string()).await;
        assert!(result.is_ok());
        
        let response = result.unwrap();
        assert!(!response.orders.is_empty());
        
        // Test calculated statistics
        assert!(response.demand >= 0);
        assert!(response.moved_buy >= 0);
        assert!(response.max_buy.is_some());
    }

    #[tokio::test]
    async fn test_get_complete_market_data() {
        // Test the complete market data function
        let result = get_complete_market_data(10000002, 34).await;
        assert!(result.is_ok());
        
        let response = result.unwrap();
        assert!(!response.orders.is_empty());
        
        // Should have both buy and sell orders
        let has_buy_orders = response.orders.iter().any(|o| o.is_buy_order);
        let has_sell_orders = response.orders.iter().any(|o| !o.is_buy_order);
        
        // At least one type should exist (but both might exist)
        assert!(has_buy_orders || has_sell_orders);
        
        // Test calculated statistics
        assert!(response.demand >= 0);
        assert!(response.supply >= 0);
        assert!(response.moved_buy >= 0);
        assert!(response.moved_sell >= 0);
        
        // If we have both buy and sell orders, margin should be calculated
        if has_buy_orders && has_sell_orders {
            assert!(response.margin.is_some());
            assert!(response.max_buy.is_some());
            assert!(response.min_sell.is_some());
        }
    }

    #[tokio::test]
    async fn test_invalid_order_type() {
        let result = get_market_orders(10000002, 34, "invalid".to_string()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_order_type_conversion() {
        assert!(matches!(OrderType::try_from("buy".to_string()), Ok(OrderType::Buy)));
        assert!(matches!(OrderType::try_from("BUY".to_string()), Ok(OrderType::Buy)));
        assert!(matches!(OrderType::try_from("sell".to_string()), Ok(OrderType::Sell)));
        assert!(matches!(OrderType::try_from("SELL".to_string()), Ok(OrderType::Sell)));
        assert!(OrderType::try_from("invalid".to_string()).is_err());
    }

    #[tokio::test]
    async fn test_filter_by_system() {
        // Get complete market data for Tritanium
        let result = get_complete_market_data(10000002, 34).await;
        assert!(result.is_ok());
        
        let response = result.unwrap();
        assert!(!response.orders.is_empty());
        
        // Get a system_id from one of the orders
        let test_system_id = response.orders[0].system_id;
        
        // Filter by this system_id
        let filtered = response.filter_by_system(test_system_id);
        
        // All orders should be from the specified system
        assert!(!filtered.orders.is_empty());
        for order in &filtered.orders {
            assert_eq!(order.system_id, test_system_id);
        }
        
        // Statistics should be recalculated for the filtered subset
        assert!(filtered.demand >= 0);
        assert!(filtered.supply >= 0);
        assert!(filtered.moved_buy >= 0);
        assert!(filtered.moved_sell >= 0);
        
        // The filtered dataset should have <= orders than the original
        assert!(filtered.orders.len() <= response.orders.len());
    }

    #[tokio::test]
    async fn test_get_market_types() {
        // Test with The Forge region (10000002) - should have many types
        let result = get_market_types(10000002).await;
        assert!(result.is_ok());
        
        let type_ids = result.unwrap();
        
        // The Forge should have many types with active orders
        assert!(!type_ids.is_empty());
        assert!(type_ids.len() > 100); // The Forge is a major trading hub
        
        // Type IDs should be sorted
        for i in 1..type_ids.len() {
            assert!(type_ids[i] >= type_ids[i-1]);
        }
        
        // Should include common trade items like Tritanium (34)
        assert!(type_ids.contains(&34));
        
        println!("Found {} types with market orders in The Forge", type_ids.len());
    }
}
