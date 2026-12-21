use exact_android_symbols::encode_symbol;

#[test]
fn a_template_preserves_the_hole_in_the_hwui_payload() {
    let ring = "icon||0 0 8 8|evenodd:M0 0H8V8H0Z M2 2H6V6H2Z|";
    let expected = "exact-vec:0,0,8,8,3:M0,0;L8,0;L8,8;L0,8;Z;M2,2;L6,2;L6,6;L2,6;Z;";
    for asset in ["", "frame.svg"] {
        assert_eq!(
            encode_symbol(&format!("{ring}{asset}")).as_deref(),
            Some(expected)
        );
    }
}
