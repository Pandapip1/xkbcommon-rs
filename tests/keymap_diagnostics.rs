use std::{cell::RefCell, sync::Once};
use xkbcommon::xkb;
use xkbcommon_rs::{
    keysym::XKB_KEYSYM_MAX, xkb_context::ContextFlags, xkb_keymap::CompileFlags, Context, Keymap,
    KeymapFormat,
};

struct Diagnostics;
thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

impl log::Log for Diagnostics {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        WARNINGS.with(|warnings| warnings.borrow_mut().push(record.args().to_string()));
    }

    fn flush(&self) {}
}

fn parse(text: &str) -> (Keymap, Vec<String>) {
    let context = Context::new(ContextFlags::NO_DEFAULT_INCLUDES).unwrap();
    parse_with_context(context, text)
}

fn parse_with_context(context: Context, text: &str) -> (Keymap, Vec<String>) {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        log::set_logger(&Diagnostics).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
    });
    let result =
        Keymap::new_from_string(context, text, KeymapFormat::TextV1, CompileFlags::empty());
    let warnings = WARNINGS.with(RefCell::take);
    (result.unwrap(), warnings)
}

fn reference_map() -> xkb::Keymap {
    xkb::Keymap::new_from_names(
        &xkb::Context::new(xkb::CONTEXT_NO_ENVIRONMENT_NAMES),
        "evdev",
        "",
        "",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .unwrap()
}

#[test]
fn serialized_evdev_keymap_preserves_symbols_without_warnings() {
    let reference = reference_map();
    let text = reference.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
    let (map, warnings) = parse(&text);
    for code in reference.min_keycode().raw()..=reference.max_keycode().raw() {
        let key = xkb::Keycode::new(code);
        for layout in 0..reference.num_layouts_for_key(key) {
            for level in 0..reference.num_levels_for_key(key, layout) {
                let expected = reference.key_get_syms_by_level(key, layout, level);
                let actual = map
                    .key_get_syms_by_level(code, layout as usize, level as usize)
                    .unwrap();
                assert_eq!(actual, expected, "key {code} layout {layout} level {level}");
            }
        }
    }
    assert!(
        warnings.is_empty(),
        "{} warnings, first: {:?}",
        warnings.len(),
        warnings.first()
    );
}

fn keymap_with_symbol(symbol: u32) -> String {
    keymap_with_literal(&format!("{symbol:#x}"))
}

fn keymap_with_literal(symbol: &str) -> String {
    let code = reference_map().key_by_name("AC02").unwrap().raw();
    format!(
        r#"xkb_keymap {{
        xkb_keycodes {{ <AC02> = {code}; }};
        xkb_types {{ type "ONE_LEVEL" {{ modifiers = None; map[None] = Level1; }}; }};
        xkb_compatibility {{}};
        xkb_symbols {{ key <AC02> {{ [ {symbol} ] }}; }};
    }};"#
    )
}

const DETAILED: i32 = 5;
const VERBOSE: i32 = 10;
const COMPREHENSIVE: i32 = 11;

fn parse_literal(literal: &str, verbosity: i32) -> (Keymap, Vec<String>) {
    let mut context = Context::new(ContextFlags::NO_DEFAULT_INCLUDES).unwrap();
    context.set_log_verbosity(verbosity);
    let (map, messages) = parse_with_context(context, &keymap_with_literal(literal));
    let codes = messages
        .into_iter()
        .map(|message| message.split_once(':').unwrap().0.to_owned())
        .collect();
    (map, codes)
}

#[test]
fn single_digits_are_names_and_other_number_spellings_are_raw() {
    for (literal, expected) in [
        ("1", xkb::Keysym::_1),
        ("01", xkb::Keysym::new(1)),
        ("0x1", xkb::Keysym::new(1)),
        ("10", xkb::Keysym::new(10)),
        ("11", xkb::Keysym::new(11)),
    ] {
        for verbosity in [VERBOSE, COMPREHENSIVE] {
            let (map, codes) = parse_literal(literal, verbosity);
            let key = map.key_by_name("AC02").unwrap();
            assert_eq!(
                map.key_get_syms_by_level(key, 0, 0).unwrap(),
                [expected],
                "{literal} at {verbosity}"
            );
            let expected_codes: &[&str] = match (expected, verbosity) {
                (xkb::Keysym::_1, _) | (_, VERBOSE) => &[],
                _ => &["NumericKeysym"],
            };
            assert_eq!(codes, expected_codes, "{literal} at {verbosity}");
        }
    }
}

#[test]
fn invalid_numeric_keysyms_warn_before_the_comprehensive_diagnostic() {
    let invalid = format!("{:#x}", XKB_KEYSYM_MAX + 1);
    let (_, verbose) = parse_literal(&invalid, VERBOSE);
    let (_, comprehensive) = parse_literal(&invalid, COMPREHENSIVE);
    assert_eq!(verbose, ["UnrecognizedKeysym"]);
    assert_eq!(comprehensive, ["UnrecognizedKeysym", "NumericKeysym"]);
}

#[test]
fn only_multiple_maps_without_a_default_are_ambiguous() {
    let first = keymap_with_symbol(xkb::keysyms::KEY_s);
    let second = keymap_with_symbol(xkb::keysyms::KEY_x);
    let (_, single) = parse(&first);
    let (map, multiple) = parse(&format!("{first}\n{second}"));
    let (_, explicit) = parse(&format!("{first}\ndefault {second}"));
    let key = map.key_by_name("AC02").unwrap();
    assert_eq!(
        map.key_get_syms_by_level(key, 0, 0).unwrap(),
        [xkb::Keysym::s]
    );
    assert!(single.is_empty(), "{single:?}");
    assert_eq!(multiple.len(), 1, "{multiple:?}");
    assert!(multiple[0].starts_with("MissingDefaultSection:"));
    assert!(explicit.is_empty(), "{explicit:?}");
}

#[test]
fn modifier_maps_preserve_keysym_spelling() {
    use xkbcommon_rs::xkb_state::{KeyDirection, State, StateComponent};

    let reference = reference_map();
    let digit = reference.key_by_name("AC01").unwrap().raw();
    let raw = reference.key_by_name("AC02").unwrap().raw();
    for (literal, expected) in [("1", digit), ("01", raw), ("0x1", raw)] {
        let text = format!(
            r#"xkb_keymap {{
                xkb_keycodes {{ <AC01> = {digit}; <AC02> = {raw}; }};
                xkb_types {{ type "ONE_LEVEL" {{ modifiers = None; map[None] = Level1; }}; }};
                xkb_compatibility {{
                    interpret Any+AnyOf(all) {{ action = SetMods(modifiers=modMapMods); }};
                }};
                xkb_symbols {{
                    key <AC01> {{ [ 1 ] }};
                    key <AC02> {{ [ 0x1 ] }};
                    modifier_map Shift {{ {literal} }};
                }};
            }};"#
        );
        let (map, warnings) = parse(&text);
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut state = State::new(map);
        for code in [digit, raw] {
            state.update_key(code, KeyDirection::Down);
            assert_eq!(
                state
                    .mod_name_is_active("Shift", StateComponent::MODS_DEPRESSED)
                    .unwrap(),
                code == expected,
                "modifier_map Shift {{ {literal} }} on key {code}"
            );
            state.update_key(code, KeyDirection::Up);
        }
    }
}

#[test]
fn unresolved_modifier_keysyms_require_detailed_verbosity() {
    use xkbcommon_rs::xkb_state::{KeyDirection, State, StateComponent};

    let alt = reference_map().key_by_name("RALT").unwrap();
    let text = format!(
        r#"xkb_keymap {{
            xkb_keycodes {{ <RALT> = {}; }};
            xkb_types {{ type "ONE_LEVEL" {{ modifiers = None; map[None] = Level1; }}; }};
            xkb_compatibility {{
                interpret Any+AnyOf(all) {{ action = SetMods(modifiers=modMapMods); }};
            }};
            xkb_symbols {{
                key <RALT> {{ [ Alt_R ] }};
                modifier_map Mod1 {{ Alt_R, Meta_R }};
            }};
        }};"#,
        alt.raw()
    );
    let reference = xkb::Keymap::new_from_string(
        &xkb::Context::new(xkb::CONTEXT_NO_ENVIRONMENT_NAMES),
        text.clone(),
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .unwrap();
    for verbosity in [0, DETAILED - 1, DETAILED, VERBOSE, COMPREHENSIVE] {
        let mut context = Context::new(ContextFlags::NO_DEFAULT_INCLUDES).unwrap();
        context.set_log_verbosity(verbosity);
        let (map, warnings) = parse_with_context(context, &text);
        let mut state = State::new(map);
        let mut expected = xkb::State::new(&reference);
        for (direction, c_direction) in [
            (KeyDirection::Down, xkb::KeyDirection::Down),
            (KeyDirection::Up, xkb::KeyDirection::Up),
        ] {
            state.update_key(alt.raw(), direction);
            expected.update_key(alt, c_direction);
            assert_eq!(
                state
                    .mod_name_is_active("Mod1", StateComponent::MODS_EFFECTIVE)
                    .unwrap(),
                expected.mod_name_is_active("Mod1", xkb::STATE_MODS_EFFECTIVE)
            );
        }
        if verbosity < DETAILED {
            assert!(warnings.is_empty(), "verbosity {verbosity}: {warnings:?}");
        } else {
            assert_eq!(warnings.len(), 1, "{warnings:?}");
            assert!(warnings[0].starts_with("UnresolvedKeymapSymbol:"));
            assert!(warnings[0].contains("Meta_R") && warnings[0].contains("Mod1"));
        }
    }
    let (_, warnings) = parse(&text.replace("Meta_R", "<UNKN>"));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("UndefinedKeycode:"));
}
