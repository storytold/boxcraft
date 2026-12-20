//! FreeBSD 15.1 disc1: the same answers as 15.2.
use super::{Recipe, freebsd::recipe};

pub static RECIPE: Recipe =
    recipe("15.1 amd64 disc1", "freebsd-151", "fa27646f05a1440fd26ffbb85e06a50bc86e128242a4e9cb7bb3ea76e1aa5fd9");
