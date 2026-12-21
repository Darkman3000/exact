use super::*;

const LIST: &str = r##"component Seats:
  state picked = -1
  action choose(i: number):
    picked = i
  view:
    list(virtualized=true, listStyle="none", estimated-item-height=48, width="100%", height="100%"):
      for tint, n in ["#182332", "#222332", "#2c2332"] key=n:
        button(display="flex", press=choose(n), width="100%", height=48, flex-shrink=0, appearance="none", align-items="center", justify-content="center", background-color=(picked == n ? "#008356" : tint)):
          text(`Seat ${n}`, color="#ffffff", text-align="center", font-size=16)
"##;

#[test]
fn seeded_first_frame_refuses_unknown_inputs_and_geometry() {
    let plan = contract::compile(LIST).unwrap();
    assert!(supports(&plan));
    let first = First::lower(&plan).unwrap();
    assert_eq!(first.size, 16);
    assert_eq!(first.table.height, 48);
    assert_eq!(first.table.rows[1].caption, "Seat 1");
    assert_eq!(first.table.fill(1), 0x222332ff);

    let active = contract::compile(&LIST.replace("picked = -1", "picked = 1")).unwrap();
    assert_eq!(First::lower(&active).unwrap().table.fill(1), 0x008356ff);
    let tinted = contract::compile(&LIST.replace("#ffffff", "#12aBcD")).unwrap();
    assert_eq!(First::lower(&tinted).unwrap().ink, 0x12abcdff);
    for (before, after) in [
        ("estimated-item-height=48", "estimated-item-height=47"),
        ("color=\"#ffffff\"", "color=\"#12345680\""),
        ("font-size=16", "font-size=(n == 1 ? 17 : 16)"),
    ] {
        let plan = contract::compile(&LIST.replace(before, after)).unwrap();
        assert!(First::lower(&plan).is_none());
    }
}

#[test]
fn seeded_keyboard_uses_each_shared_keymap_from_the_start() {
    use std::io::{Seek, SeekFrom};
    let fd = rustix::fs::memfd_create("keymap", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
    let mut file = std::fs::File::from(fd);
    let source = br#"xkb_keymap {
        xkb_keycodes "keys" { minimum=8; maximum=255; <AC01>=38; };
        xkb_types "types" { type "ONE_LEVEL" { modifiers=none; map[None]=Level1; }; };
        xkb_compatibility "compat" {};
        xkb_symbols "custom" { key <AC01> { [ z ] }; };
    };"#;
    file.write_all(source).unwrap();
    file.write_all(&[0]).unwrap();
    let size = (source.len() + 1) as u32;
    for offset in [u64::from(size), 0, 5] {
        file.seek(SeekFrom::Start(offset)).unwrap();
        let read = |size| keyboard::Keyboard::read(file.try_clone().unwrap().into(), size);
        assert!(read(size - 1).is_none());
        let map = read(size).unwrap();
        assert_eq!(map.translate(30).text, Some('z'));
        assert_eq!(file.stream_position().unwrap(), offset);
    }
}

#[test]
fn seeded_fields_keep_native_editing_requirements_on_gtk() {
    let field = |tag: &str| {
        let source = format!(
            r#"component Entry
  state draft = ""
  action edit(s: string)
    draft = s
  view
    {tag} value=draft input=edit aria-label="Draft"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut options = Options::default();
        options.prepare_direct(&plan);
        (options.direct, options.text_input)
    };
    assert_eq!(field("input"), (true, true));
    for tag in [
        r#"input type="password""#,
        "textarea",
        "input readonly=true",
        r#"input autocomplete="off""#,
    ] {
        assert_eq!(field(tag), (false, false), "{tag}");
    }
    let mut options = Options::default();
    options.prepare_direct(&contract::compile(LIST).unwrap());
    assert!(options.direct && !options.text_input);
}
