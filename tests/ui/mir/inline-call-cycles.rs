//! Functions that call each other in more than one cycle used to hit a query cycle when the MIR
//! inliner asked whether one of them is cross-crate inlinable.
//!
//! Regression test for <https://github.com/rust-lang/rust/issues/161234>.

//@ build-pass
//@ compile-flags: -Copt-level=2

fn a() {
    b();
    c();
}

fn b() {
    a();
    d();
}

fn c() {
    d();
    b();
}

fn d() {
    c();
    a();
}

fn main() {
    a();
}
