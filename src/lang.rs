//! Język apki. Napisy w kodzie są po polsku; `t!` i `tr` podają angielskie.

use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    EN.store(on, Ordering::Relaxed);
}

pub fn english() -> bool {
    EN.load(Ordering::Relaxed)
}

/// Napis z wstawkami: `t!("Jest {n}", "There are {n}")`.
#[macro_export]
macro_rules! t {
    ($pl:literal, $en:literal $(, $name:ident = $value:expr)* $(,)?) => {
        if $crate::lang::english() { format!($en $(, $name = $value)*) } else { format!($pl $(, $name = $value)*) }
    };
}

/// Stały napis: angielski odpowiednik z tablicy, a gdy go brak, polski oryginał.
pub fn tr(pl: &str) -> &str {
    if !english() {
        return pl;
    }
    crate::lang_en::TABLE.iter().find(|x| x.0 == pl).map_or(pl, |x| x.1)
}
