//! The inliner used to give up on a function that calls more than 17 instantiations of the same
//! function, as its search for call cycles hit a limit.

//@ test-mir-pass: Inline
//@ compile-flags: --crate-type=lib

fn plain<const N: usize>() {}

#[inline]
fn helper(value: u32) -> u32 {
    value
}

pub fn root(value: u32) -> u32 {
    // CHECK-LABEL: fn root(
    // CHECK: (inlined plain::<0>)
    // CHECK: (inlined plain::<17>)
    // CHECK: (inlined helper)
    // CHECK-NOT: = plain::<
    // CHECK-NOT: = helper(
    plain::<0>();
    plain::<1>();
    plain::<2>();
    plain::<3>();
    plain::<4>();
    plain::<5>();
    plain::<6>();
    plain::<7>();
    plain::<8>();
    plain::<9>();
    plain::<10>();
    plain::<11>();
    plain::<12>();
    plain::<13>();
    plain::<14>();
    plain::<15>();
    plain::<16>();
    plain::<17>();
    helper(value)
}
