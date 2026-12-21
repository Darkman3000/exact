use std::fmt::Write;

// Keep the native superclass (and its editor) when sharing inset behavior.
pub(crate) fn emit(swift: &mut String, recipients: bool) {
    let mut cell = |types, accessibility, editor| {
        writeln!(swift, "final class {types}, MacInsetCell {{").unwrap();
        swift.extend([FIELDS, accessibility, END_EDITING, editor, DRAWING]);
    };
    cell("SceneTextFieldCell: NSTextFieldCell", ACCESSIBILITY, EDITOR);
    cell(
        "SceneSecureTextFieldCell: NSSecureTextFieldCell",
        ACCESSIBILITY,
        "",
    );
    if recipients {
        cell("SceneRecipientCell: NSTokenFieldCell", "", "");
    }
}

const FIELDS: &str = r#"  var edges = NSEdgeInsets()
  var pendingAlignment: NSTextAlignment?
  var placeholderCache: MacPlaceholderCache?

"#;

const ACCESSIBILITY: &str = r#"  override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {
    if selector == #selector(setAccessibilityValue(_:)) { return isEnabled && isEditable }
    return super.isAccessibilitySelectorAllowed(selector)
  }

  override func setAccessibilityValue(_ value: Any?) {
    setAccessibleText(value, using: super.setAccessibilityValue)
  }

"#;

const END_EDITING: &str = r#"  override func endEditing(_ textObj: NSText) {
    super.endEditing(textObj)
    finishAlignment()
  }

"#;

const EDITOR: &str = r#"  // The first keystroke can precede controlTextDidBeginEditing.
  override func setUpFieldEditorAttributes(_ textObj: NSText) -> NSText {
    let editor = super.setUpFieldEditorAttributes(textObj)
    if let field = controlView as? SceneTextField, let view = editor as? NSTextView {
      MacWritingSettings(field.fieldHints).apply(to: view)
    }
    return editor
  }

"#;

const DRAWING: &str = r#"  override func drawingRect(forBounds rect: NSRect) -> NSRect {
    let box = contentRect(rect)
    return isBezeled || isBordered ? super.drawingRect(forBounds: box) : box
  }

  override func edit(
    withFrame rect: NSRect, in controlView: NSView, editor textObj: NSText, delegate: Any?,
    event: NSEvent?
  ) {
    super.edit(
      withFrame: contentRect(rect), in: controlView, editor: textObj, delegate: delegate,
      event: event)
  }

  override func select(
    withFrame rect: NSRect, in controlView: NSView, editor textObj: NSText, delegate: Any?,
    start selStart: Int, length selLength: Int
  ) {
    super.select(
      withFrame: contentRect(rect), in: controlView, editor: textObj, delegate: delegate,
      start: selStart, length: selLength)
  }
}
"#;
