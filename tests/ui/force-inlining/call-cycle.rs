//! `#[rustc_force_inline]` functions that call each other cannot be inlined into each other.

//@ build-fail
#![allow(internal_features)]
#![feature(rustc_attrs)]

#[rustc_force_inline]
fn a() {
    //~^ ERROR cycle detected when optimizing MIR for `a`
    b()
}

#[rustc_force_inline]
fn b() {
    a()
}

fn main() {
    a()
}
