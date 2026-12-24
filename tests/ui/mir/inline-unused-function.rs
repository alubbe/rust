//! The optimization passes after the MIR inliner only run on a function whose optimized MIR is
//! asked for. Nothing asks for the MIR of `unused`, so the layout cycle of `Thing<Identity>` that
//! these passes would run into is not an error.

//@ build-pass
//@ compile-flags: -Copt-level=2

trait Apply {
    type Output<T>;
}

struct Identity;

impl Apply for Identity {
    type Output<T> = T;
}

struct Thing<A: Apply>(A::Output<Self>);

fn foo<A: Apply>() {
    let _x: Thing<A>;
}

#[allow(dead_code)]
fn unused() {
    foo::<Identity>();
}

fn main() {}
