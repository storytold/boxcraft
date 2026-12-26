//! Interface translations from the optional craft-i18n catalogs.
use boxcraft_engine::InterfaceLanguage;
use craft_i18n::{I18n, Lang};
use std::cell::Cell;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

fn catalogs() -> &'static I18n {
    static CATALOGS: OnceLock<I18n> = OnceLock::new();
    CATALOGS.get_or_init(|| I18n::new(CRAFT_I18N, CRAFT_I18N_OFFERED).0)
}

thread_local! {
    // Desktop rendering and language changes happen on the UI thread.
    static SELECTED: Cell<Lang> = Cell::new(system_language());
}

// Tests use English for the system default so the host locale cannot change their UI labels.
fn system_language() -> Lang {
    #[cfg(test)]
    {
        Lang::EN
    }
    #[cfg(not(test))]
    {
        catalogs().system_lang()
    }
}

fn resolve(choice: InterfaceLanguage) -> Lang {
    if choice == InterfaceLanguage::System {
        system_language()
    } else {
        catalogs().from_code(choice.code()).unwrap_or(Lang::EN)
    }
}

pub(crate) fn set(choice: InterfaceLanguage) {
    SELECTED.set(resolve(choice));
}

pub(crate) fn code() -> &'static str {
    catalogs().code(SELECTED.get())
}

pub(crate) fn tr(source: &str) -> &str {
    catalogs().t(SELECTED.get(), source)
}

/// Keep the menu mnemonic while looking up the visible title.
pub(crate) fn menu_title(title: &str) -> String {
    match title.strip_prefix('&') {
        Some(plain) => format!("&{}", tr(plain)),
        None => tr(title).to_owned(),
    }
}

pub(crate) fn available(choice: InterfaceLanguage) -> bool {
    choice == InterfaceLanguage::System || catalogs().from_code(choice.code()).is_some()
}

#[cfg(test)]
pub(crate) fn expected(choice: InterfaceLanguage, source: &'static str) -> &'static str {
    catalogs().t(resolve(choice), source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_languages_select_their_catalog_and_missing_text_falls_back() {
        for choice in InterfaceLanguage::ALL {
            set(choice);
            if choice != InterfaceLanguage::System && available(choice) {
                assert_eq!(code(), choice.code());
                assert_eq!(tr("New"), expected(choice, "New"));
            }
            assert_eq!(tr("A source text without a catalog entry"), "A source text without a catalog entry");
        }
        set(InterfaceLanguage::System);
    }
}
