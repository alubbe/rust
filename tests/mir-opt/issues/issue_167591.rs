//@ test-mir-pass: JumpThreading

fn helper(value: u32) -> u32 {
    value
}

pub fn call_between_tests(flag: bool) -> u32 {
    // CHECK-LABEL: fn call_between_tests(
    // CHECK: = helper(
    // CHECK-NOT: = helper(
    let value = match flag {
        true => 1,
        false => 2,
    };
    let result = helper(value);
    if flag { result } else { !result }
}
