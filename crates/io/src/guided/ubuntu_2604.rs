//! Ubuntu Server 26.04.1 LTS. Answers are shared with `ubuntu.rs`.
pub static RECIPE: super::Recipe = super::ubuntu::server(
    "26.04.1 amd64",
    "ubuntu-server-2604",
    "cc8a95cde20f6ced61a322420de00f10cc3c90ced545daa46cb9c1a117f1d927",
);
