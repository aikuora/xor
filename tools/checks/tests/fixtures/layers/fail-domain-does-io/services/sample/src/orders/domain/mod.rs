pub struct Order;

pub fn read() -> String {
    std::fs::read_to_string("orders").unwrap_or_default()
}
