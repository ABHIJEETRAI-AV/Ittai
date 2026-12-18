//! Translation helpers. All user-visible UI strings go through `tr`.

use std::io;
use std::path::Path;

/// gettext domain name for ittai.
pub const DOMAIN: &str = "ittai";

/// Set the gettext domain and report errors instead of failing at runtime.
pub fn init(locale_dir: Option<&Path>) -> io::Result<()> {
    if let Some(dir) = locale_dir {
        gettextrs::bindtextdomain(DOMAIN, dir)?;
    }
    gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8")?;
    gettextrs::textdomain(DOMAIN)?;
    Ok(())
}

/// Translate a UI string. Without a catalog, gettext returns the input.
pub fn tr(message: &str) -> String {
    gettextrs::gettext(message)
}

/// Translate a plural UI string.
pub fn tr_plural(singular: &str, plural: &str, count: u32) -> String {
    gettextrs::ngettext(singular, plural, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_the_source_string() {
        assert_eq!(tr("All Tools"), "All Tools");
        assert_eq!(tr_plural("No tools", "No tools", 0), "No tools");
        assert_eq!(tr_plural("One tool", "Many tools", 1), "One tool");
    }
}
