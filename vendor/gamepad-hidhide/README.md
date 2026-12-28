# Gamepad HidHide v2 Rust client

Studio compiles its adapted [client](../../src/hid/hidhide/) directly as a Rust module. The code is based on Gamepad HidHide 0.2.0 for Windows x64, ABI 2. This directory retains the [MIT license](LICENSE) and [third-party notice](NOTICE). The separate driver is optional and is not distributed here.

When updating the client, check the protocol version and one-device-per-session behavior. A missing endpoint at open can permit the compatibility adapter. A failed handshake or operation must remain an error.
