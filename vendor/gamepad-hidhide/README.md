# Gamepad HidHide v2 Rust client

This directory vendors the MIT-licensed Windows x64 Rust library from Gamepad HidHide 0.2.0, ABI 2. Studio links the library directly. There is no dependency on another checkout or a DLL. The independent driver is optional and is not distributed here.

To refresh the snapshot, copy client/src/{devices,lib,wire}.rs from the matching SDK, omit the private ffi module declaration from lib.rs and copy the license and notice. Keep the library name gamepad_hidhide_v2 and an rlib-only Cargo manifest. Recheck the protocol version and the one-device-per-session behavior before publishing. Do not import the CLI, driver binaries, original HidHide configuration, or a fallback control path.

Studio also maps a vanished endpoint during the initial handshake to an I/O error. Only an absent endpoint at open may permit the separate Studio compatibility adapter. Keep that distinction on SDK upgrades.
The Studio snapshot also re-exports devices::executable for identical path checks during recovery and classifies Windows error 55 as an offline device. Neither case enables a fallback on a failed operation.
