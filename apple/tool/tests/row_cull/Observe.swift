import XCTest

// Rows the list culls from the render tree stay in the accessibility tree, and every row in
// view is drawn, including rows a list that follows its end adds.
final class Observe: XCTestCase {
  func testCulledRowsStayReachable() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.skeleton.row-cull.release")
    app.launch()
    defer { app.terminate() }
    let row = { (i: Int) in app.descendants(matching: .any)["row-\(i)"] }
    // A row is drawn when the right end of its frame shows the row's blue.
    func drawn(_ i: Int) -> Bool {
      let frame = row(i).frame
      let shot = XCUIScreen.main.screenshot().image
      guard let image = shot.cgImage, let data = image.dataProvider?.data,
        let bytes = CFDataGetBytePtr(data)
      else { return false }
      let scale = CGFloat(image.width) / shot.size.width
      let (x, y) = (Int((frame.maxX - 6) * scale), Int(frame.midY * scale))
      let offset = y * image.bytesPerRow + x * image.bitsPerPixel / 8
      guard !frame.isEmpty, image.bitsPerPixel == 32, (0..<image.width).contains(x),
        (0..<image.height).contains(y), offset + 4 <= CFDataGetLength(data)
      else { return false }
      let p = bytes + offset
      let (r, b) = image.bitmapInfo.contains(.byteOrder32Little) ? (p[2], p[0]) : (p[0], p[2])
      return b > 150 && r < 90
    }
    XCTAssertTrue(row(79).waitForExistence(timeout: 10), app.debugDescription)
    XCTAssertTrue(
      row(0).exists, "a culled row left the accessibility tree: \(app.debugDescription)")
    XCTAssertFalse(row(0).isHittable, "the first row started on screen")
    for i in 80..<84 {
      app.buttons["Add"].tap()
      XCTAssertTrue(row(i).waitForExistence(timeout: 5), "row \(i) was not added")
      sleep(1)
      XCTAssertTrue(row(i).isHittable && drawn(i), "the added row \(i) is not drawn")
      XCTAssertTrue(drawn(i - 5), "row \(i - 5) above the added row is not drawn")
    }
    let list = app.descendants(matching: .any)["rows"]
    for _ in 0..<30 where !row(0).isHittable { list.swipeDown(velocity: .fast) }
    XCTAssertTrue(row(0).isHittable && drawn(0) && drawn(3), "the first rows are not drawn")
    XCTAssertTrue(row(83).exists, "a row scrolled away left the accessibility tree")
    row(0).tap()
    XCTAssertTrue(
      app.staticTexts["Picked 0"].waitForExistence(timeout: 5), "the first row missed its tap")
    print("ROW CULL ACCESS PASSED")
  }
}
