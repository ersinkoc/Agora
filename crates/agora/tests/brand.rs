//! ADR-0188 (the product's name): the name that code types is the name the messages say, and the version line stays the format every
//! release reads.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_core::brand;
use agora_i18n::Catalog;

/// `app-name` in the English and Turkish catalogs is the name code types: the rename changes both, never one of them.
#[test]
fn the_name_code_types_is_the_app_name_message() {
    for catalog in [Catalog::english(), Catalog::turkish()] {
        assert_eq!(
            catalog.render("app-name", &[]).as_deref(),
            Some(brand::NAME)
        );
    }
}

/// `agora --version` starts with the version word, in every language (the updater asks with `AGORA_LANG=en`, a person with their own).
#[test]
fn the_version_line_starts_with_the_version_word_in_every_language() {
    for catalog in [Catalog::english(), Catalog::turkish()] {
        let line = catalog
            .render("cli-version", &[("version", "1.2.3".into())])
            .unwrap();
        assert_eq!(line, format!("{} 1.2.3", brand::VERSION_WORD));
    }
}
