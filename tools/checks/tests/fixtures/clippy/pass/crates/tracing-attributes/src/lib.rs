//! Offline stand-in for `tracing-attributes`, so the lint configuration resolves without a registry.

use proc_macro::TokenStream;

/// Stand-in for `instrument`: returns the item unchanged.
#[proc_macro_attribute]
pub fn instrument(_attribute: TokenStream, item: TokenStream) -> TokenStream {
    item
}
