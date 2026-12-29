//! Severity hints, not probabilities. Text is wiped after each analysis.
use rustrict::{Censor, Type};
use std::cell::RefCell;
thread_local! {static INPUT: RefCell<[u8; 16384]> = const {RefCell::new([0; 16384])};}
#[no_mangle]
pub extern "C" fn input() -> *mut u8 {
    INPUT.with(|i| i.borrow_mut().as_mut_ptr())
}
fn level(result: Type, group: Type) -> u32 {
    if result.is(group & Type::SEVERE) {
        240
    } else if result.is(group & Type::MODERATE) {
        174
    } else if result.is(group & Type::MILD) {
        80
    } else {
        0
    }
}
#[no_mangle]
pub extern "C" fn analyze(size: usize) -> u32 {
    INPUT.with(|i| {
        let mut buf = i.borrow_mut();
        if size > buf.len() {
            return 0;
        }
        let data = &mut buf[..size];
        let answer = std::str::from_utf8(data)
            .map(|s| {
                let t = Censor::from_str(s).analyze();
                level(t, Type::PROFANE)
                    | (level(t, Type::MEAN) << 8)
                    | (level(t, Type::SEXUAL) << 16)
                    | (level(t, Type::OFFENSIVE) << 24)
            })
            .unwrap_or(0);
        data.fill(0);
        answer
    })
}
