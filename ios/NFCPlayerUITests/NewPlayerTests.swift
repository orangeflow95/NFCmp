import XCTest

/// Walks the new-player setup against a fake player (TEST_RUNNER_SETUP_ADDRESS, e.g. http://127.0.0.1:8099/).
/// The fake accepts Wi-Fi password "right", lists a Roku and a Google TV, and pairs with code ABC123.
/// The README's setup screenshots (docs/images/app-new-*.png) come from this test.
final class NewPlayerTests: XCTestCase {
    func testNewPlayerSetup() throws {
        guard let address = ProcessInfo.processInfo.environment["SETUP_ADDRESS"] else {
            throw XCTSkip("Set TEST_RUNNER_SETUP_ADDRESS to a fake player")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-setupAddress", address, "-playerAddress", address, "-hasSeenPlayer", "NO"]
        app.launch()
        func shot(_ name: String) {
            let a = XCTAttachment(screenshot: app.screenshot()); a.name = name; a.lifetime = .keepAlways; add(a)
        }
        func wait(_ e: XCUIElement, _ t: TimeInterval = 20, file: StaticString = #filePath, line: UInt = #line) {
            XCTAssertTrue(e.waitForExistence(timeout: t), "Missing \(e)", file: file, line: line)
        }

        wait(app.buttons["Connect to the player"]); shot("1-intro")
        app.buttons["Connect to the player"].tap()
        wait(app.buttons["I've joined it"]); shot("2-join")
        app.buttons["I've joined it"].tap()
        wait(app.staticTexts["Home Wi-Fi"]); shot("3-wifi")
        app.staticTexts["Home Wi-Fi"].tap()
        let password = app.secureTextFields["Password"]
        wait(password); password.tap(); password.typeText("wrong")
        app.buttons["Connect"].tap()
        let error = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "didn't work")).firstMatch
        wait(error, 30); shot("4-wrong-password")
        password.tap(); password.typeText("right")  // The field was cleared? Type over whatever is there
        app.buttons["Connect"].tap()
        wait(app.staticTexts["What kind of TV do you have?"], 60); shot("5-tv-kind")
        app.staticTexts["Google TV"].tap()
        wait(app.staticTexts["Living Room TV"], 30); shot("6-choose")
        XCTAssertFalse(app.staticTexts["Bedroom Roku"].exists, "Roku listed under Google TV")
        app.staticTexts["Living Room TV"].tap()
        wait(app.buttons["Show code on TV"]); app.buttons["Show code on TV"].tap()
        let code = app.textFields.firstMatch
        wait(code); code.typeText("ABC123"); shot("7-code")
        app.buttons["Pair"].tap()
        wait(app.buttons["Done"]); app.buttons["Done"].tap()
        wait(app.staticTexts["Your player is ready"]); shot("8-ready")
        app.buttons["Start making cards"].tap()
        wait(app.staticTexts["Online"], 15); shot("9-home")
        app.staticTexts["Online"].tap() // The badge opens Player settings
        wait(app.buttons["Turn on the TV"]); shot("10-settings")
    }
}
