use std::collections::HashMap;
use serde::Deserialize;
use std::sync::OnceLock;

pub mod market;

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct InvType {
    pub type_id: i64,
    pub group_id: i64,
    pub type_name: String,
    pub mass: f64,
    pub volume: f64, 
    pub capacity: f64,
    pub portion_size: i64,
    pub race_id: Option<String>,  // Let's start with strings for nullable fields
    pub base_price: Option<String>,
    pub published: i64,
    pub market_group_id: Option<String>,
    pub icon_id: Option<String>,
    pub sound_id: Option<String>,
    pub graphic_id: i64,
}

/// Global inventory types loaded from EVE data
static INV_TYPES: OnceLock<HashMap<i64, InvType>> = OnceLock::new();

/// Initialize the inventory types (should be called once during startup)
pub async fn init_inv_types() {
    let types = load_inv_types().await;
    INV_TYPES.set(types).unwrap();
}

/// Get the type name for a given type_id
pub fn get_type_name(type_id: i32) -> Option<String> {
    INV_TYPES.get()?.get(&(type_id as i64)).map(|inv_type| inv_type.type_name.clone())
}

/// Get the count of loaded inventory types
pub fn get_inv_types_count() -> usize {
    INV_TYPES.get().map_or(0, |types| types.len())
}

/// Get a specific inventory type by ID
pub fn get_inv_type(type_id: i64) -> Option<&'static InvType> {
    INV_TYPES.get()?.get(&type_id)
}

pub async fn load_inv_types() -> HashMap<i64, InvType> {
    const CSV_URL: &str = "https://www.fuzzwork.co.uk/dump/latest/invTypes-nodescription.csv";
    
    println!("Downloading EVE inventory data from: {}", CSV_URL);
    
    // Download the CSV content using async reqwest
    let client = reqwest::Client::new();
    let response = client
        .get(CSV_URL)
        .header("User-Agent", "stunning-broccoli-api/0.1.0")
        .send()
        .await
        .expect("Failed to download CSV");
        
    let csv_content = response
        .text()
        .await
        .expect("Failed to read response text");
    
    // Since the CSV doesn't have headers, we need to add them manually
    let headers = "type_id,group_id,type_name,mass,volume,capacity,portion_size,race_id,base_price,published,market_group_id,icon_id,sound_id,graphic_id\n";
    let csv_with_headers = format!("{}{}", headers, csv_content);
    
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)  // Allow records with different number of fields
        .from_reader(csv_with_headers.as_bytes());
    let mut types_map = HashMap::new();
    let mut parsed_count = 0;
    let mut error_count = 0;

    for result in reader.records() {
        match result {
            Ok(record) => {
                // Manually parse the record to handle \N values
                if record.len() >= 14 {
                    let type_id: i64 = record[0].parse().unwrap_or_else(|_| {
                        eprintln!("Failed to parse type_id: {}", &record[0]);
                        0
                    });
                    let group_id: i64 = record[1].parse().unwrap_or(0);
                    let type_name = record[2].trim_matches('"').to_string();
                    let mass: f64 = record[3].parse().unwrap_or(0.0);
                    let volume: f64 = record[4].parse().unwrap_or(0.0);
                    let capacity: f64 = record[5].parse().unwrap_or(0.0);
                    let portion_size: i64 = record[6].parse().unwrap_or(1);
                    let race_id = if &record[7] == "\\N" { None } else { Some(record[7].to_string()) };
                    let base_price = if &record[8] == "\\N" { None } else { Some(record[8].to_string()) };
                    let published: i64 = record[9].parse().unwrap_or(0);
                    let market_group_id = if &record[10] == "\\N" { None } else { Some(record[10].to_string()) };
                    let icon_id = if &record[11] == "\\N" { None } else { Some(record[11].to_string()) };
                    let sound_id = if &record[12] == "\\N" { None } else { Some(record[12].to_string()) };
                    let graphic_id: i64 = record[13].parse().unwrap_or(0);
                    
                    let inv_type = InvType {
                        type_id,
                        group_id,
                        type_name,
                        mass,
                        volume,
                        capacity,
                        portion_size,
                        race_id,
                        base_price,
                        published,
                        market_group_id,
                        icon_id,
                        sound_id,
                        graphic_id,
                    };
                    
                    types_map.insert(inv_type.type_id, inv_type);
                    parsed_count += 1;
                }
            }
            Err(e) => {
                error_count += 1;
                if error_count <= 10 {  // Only print first 10 errors to avoid spam
                    eprintln!("Error parsing CSV row: {}", e);
                }
            }
        }
    }

    println!("Successfully parsed {} records, {} errors encountered", parsed_count, error_count);
    types_map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_inv_types_loaded() {
        let inv_types = load_inv_types().await;
        assert!(!inv_types.is_empty());
        println!("Loaded {} inventory types", inv_types.len());
    }

    #[tokio::test]
    async fn test_specific_type() {
        let inv_types = load_inv_types().await;
        // Test that we can find a specific type (Sun G5 Yellow)
        if let Some(sun_g5) = inv_types.get(&6) {
            assert_eq!(sun_g5.type_name, "Sun G5 (Yellow)");
            assert_eq!(sun_g5.group_id, 6);
        }
    }
}
