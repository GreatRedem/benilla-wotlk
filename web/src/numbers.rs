//! Numbers as text and back for the C half of Lua (`web/stand-ins/lua-src/libc/libc.c`), by Rust's
//! own printing, which is exact to the last digit as a system's C library is.

use std::ffi::{c_char, c_int, CStr};

#[link(wasm_import_module = "benilla_sys")]
extern "C" {
    fn print(level: u32, text: *const u8, len: usize);
}

/// `n`, which is not negative, as `printf` writes it for `kind` (`e`, `f`, `g` or a capital),
/// without sign or padding. `point` is its `#`.
fn float(n: f64, kind: u8, precision: usize, point: bool) -> String {
    let small = kind.to_ascii_lowercase();
    let mut text = if n.is_nan() {
        "nan".into()
    } else if n.is_infinite() {
        "inf".into()
    } else if small == b'f' {
        fixed(n, precision, point)
    } else if small == b'e' {
        scientific(n, precision, point)
    } else {
        let digits = precision.max(1);
        let power = power_of(&format!("{n:.*e}", digits - 1));
        let text = if power < -4 || power >= digits as i32 {
            scientific(n, digits - 1, point)
        } else {
            fixed(n, (digits as i32 - 1 - power) as usize, point)
        };
        if point {
            text
        } else {
            let (number, power) = text.split_at(text.find('e').unwrap_or(text.len()));
            let number = if number.contains('.') {
                number.trim_end_matches('0').trim_end_matches('.')
            } else {
                number
            };
            format!("{number}{power}")
        }
    };
    if kind.is_ascii_uppercase() {
        text.make_ascii_uppercase();
    }
    text
}

fn fixed(n: f64, precision: usize, point: bool) -> String {
    let dot = if point && precision == 0 { "." } else { "" };
    format!("{n:.precision$}{dot}")
}

/// The power of ten that Rust's `1.5e-7` ends in.
fn power_of(text: &str) -> i32 {
    text.split_once('e')
        .and_then(|(_, power)| power.parse().ok())
        .unwrap_or(0)
}

fn scientific(n: f64, precision: usize, point: bool) -> String {
    let text = format!("{n:.precision$e}");
    let power = power_of(&text);
    let number = text.split('e').next().unwrap_or_default();
    let dot = if point && precision == 0 { "." } else { "" };
    let sign = if power < 0 { '-' } else { '+' };
    format!("{number}{dot}e{sign}{:02}", power.abs())
}

/// # Safety
/// `to` must hold 512 bytes, more than the longest number takes.
#[no_mangle]
unsafe extern "C" fn benilla_float(
    to: *mut u8,
    n: f64,
    kind: c_int,
    precision: c_int,
    point: c_int,
) -> usize {
    let text = float(n, kind as u8, precision as usize, point != 0);
    std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
    text.len()
}

/// # Safety
/// `text` must hold `len` bytes.
#[no_mangle]
unsafe extern "C" fn benilla_print(text: *const u8, len: usize) {
    print(0, text, len);
}

/// The length of the decimal number `text` starts with, 0 for none. `inf`, `nan` and `0x` are not
/// numbers to the client's own C library either: Lua reads the last by itself.
fn number_len(text: &[u8]) -> usize {
    let digits = |from: usize| {
        text[from..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let mut at = usize::from(matches!(text.first(), Some(b'-' | b'+')));
    let whole = digits(at);
    at += whole;
    let mut part = 0;
    if text.get(at) == Some(&b'.') {
        part = digits(at + 1);
        if whole + part > 0 {
            at += 1 + part;
        }
    }
    if whole + part == 0 {
        return 0;
    }
    if matches!(text.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(text.get(at + 1), Some(b'-' | b'+')));
        let power = digits((at + 1 + sign).min(text.len()));
        if power > 0 {
            at += 1 + sign + power;
        }
    }
    at
}

/// # Safety
/// `text` must be a C string, and `end` a place for a pointer or null.
#[no_mangle]
unsafe extern "C" fn strtod(text: *const c_char, end: *mut *const c_char) -> f64 {
    let bytes = CStr::from_ptr(text).to_bytes();
    let space = bytes
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'..=b'\r'))
        .count();
    let number = &bytes[space..];
    let len = number_len(number);
    if !end.is_null() {
        *end = text.add(if len == 0 { 0 } else { space + len });
    }
    std::str::from_utf8(&number[..len])
        .ok()
        .and_then(|number| number.parse().ok())
        .unwrap_or(0.0)
}
