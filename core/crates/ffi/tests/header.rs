// The hand-written header and the Rust side say the same: the same constants, the same functions,
// and structs of the sizes the header's static assertions give, which the C compiler checks on
// its side whenever the app imports the header.

use std::collections::BTreeMap;

use cue_ffi::*;

const HEADER: &str = include_str!("../include/cue_ffi.h");
const ABI: &str = include_str!("../src/abi.rs");

fn number(text: &str) -> u64 {
    let text = text.trim_end_matches(['u', 'U', ',']);
    match text {
        "UINT32_MAX" => u64::from(u32::MAX),
        hex if hex.starts_with("0x") => u64::from_str_radix(&hex[2..], 16).unwrap(),
        decimal => decimal.parse().unwrap(),
    }
}

#[test]
fn every_constant_has_the_same_value_on_both_sides() {
    let mut header = BTreeMap::new();
    for line in HEADER.lines().map(str::trim) {
        if let Some(define) = line.strip_prefix("#define CUE_") {
            let mut parts = define.split_whitespace();
            let name = parts.next().unwrap();
            if name.contains('(') || name == "FFI_H" {
                continue;
            }
            header.insert(format!("CUE_{name}"), number(parts.next().unwrap()));
        } else if line.starts_with("Cue")
            && let Some((name, value)) = line.split_once(" = ")
        {
            header.insert(name.to_owned(), number(value));
        }
    }
    let mut rust = BTreeMap::new();
    for (name, value) in CONSTANTS.iter().flat_map(|names| names.iter()) {
        rust.insert((*name).to_owned(), u64::from(*value));
    }
    for (name, value) in DEFINES {
        rust.insert((*name).to_owned(), *value);
    }
    assert_eq!(header, rust);
}

#[test]
fn every_function_is_declared_and_defined() {
    let mut declared = Vec::new();
    let mut rest = HEADER;
    while let Some(at) = rest.find("cue_") {
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(tail.len());
        if tail[end..].starts_with('(') {
            declared.push(&tail[..end]);
        }
        rest = &tail[end..];
    }
    let defined: Vec<&str> = ABI
        .split("extern \"C\" fn ")
        .skip(1)
        .map(|rest| &rest[..rest.find('(').unwrap()])
        .collect();
    assert_eq!(declared, defined);
    assert!(declared.len() > 25);
}

#[test]
fn every_struct_has_the_size_the_header_asserts() {
    let rust = BTreeMap::from([
        ("CueBytes", size_of::<CueBytes>()),
        ("CueConfig", size_of::<CueConfig>()),
        ("CueRect", size_of::<CueRect>()),
        ("CueSessionInfo", size_of::<CueSessionInfo>()),
        ("CueDisplay", size_of::<CueDisplay>()),
        ("CueLayout", size_of::<CueLayout>()),
        ("CueCursor", size_of::<CueCursor>()),
        ("CueFlavor", size_of::<CueFlavor>()),
        ("CuePasteboardItem", size_of::<CuePasteboardItem>()),
        ("CuePasteboard", size_of::<CuePasteboard>()),
        ("CueFrame", size_of::<CueFrame>()),
        ("CueScroll", size_of::<CueScroll>()),
        ("CueGestureScroll", size_of::<CueGestureScroll>()),
        ("CueCallbacks", size_of::<CueCallbacks>()),
    ]);
    let header: BTreeMap<&str, usize> = HEADER
        .lines()
        .filter_map(|line| line.strip_prefix("_Static_assert(sizeof("))
        .map(|rest| {
            let (name, rest) = rest.split_once(") == ").unwrap();
            (name, rest[..rest.find(',').unwrap()].parse().unwrap())
        })
        .collect();
    assert_eq!(header, rust);
    assert_eq!(cue_abi_version(), CUE_ABI_VERSION);
}

#[test]
fn every_field_the_header_places_is_at_that_offset() {
    let rust = BTreeMap::from([(
        "CueConfig, watch_pasteboard",
        std::mem::offset_of!(CueConfig, watch_pasteboard),
    )]);
    let header: BTreeMap<&str, usize> = HEADER
        .lines()
        .filter_map(|line| line.strip_prefix("_Static_assert(offsetof("))
        .map(|rest| {
            let (field, rest) = rest.split_once(") == ").unwrap();
            (field, rest[..rest.find(',').unwrap()].parse().unwrap())
        })
        .collect();
    assert_eq!(header, rust);
}
