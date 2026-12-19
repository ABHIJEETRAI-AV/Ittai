//! GUI-free logic for the quick tools pack: Color Picker, Emoji and Symbol
//! Picker and QR Studio.

pub mod color;
pub mod emoji;
pub mod qr;

/// Tool specs in this pack.
pub fn specs() -> Vec<ittai_core::tool::ToolSpec> {
    vec![color::spec(), emoji::spec(), qr::spec()]
}
