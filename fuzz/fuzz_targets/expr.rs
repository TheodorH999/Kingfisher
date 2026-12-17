#![no_main]
//! The calculator's expressions (typed by the user, kept in sessions): parsed, and evaluated on a few numbers.
use kf_core::expr::Expr;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let Ok(e) = Expr::parse(text) else { return };
    let column = [1.0f32, -2.0, 0.0, f32::NAN];
    let columns: Vec<&[f32]> = e.variables().iter().map(|_| &column[..]).collect();
    let _ = e.eval_columns(&columns, column.len());
});
