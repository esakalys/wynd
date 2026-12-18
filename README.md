# Wynd

A small macOS background app for Caps Lock shortcuts and window placement. Written in Rust. No Dock icon or settings window.

## Keys

| Input | Action |
| --- | --- |
| Tap Caps Lock | Escape |
| Hold Caps Lock | Hyper (Control + Option + Shift + Command) |
| Hyper + J / K | Left / right half |
| Hyper + H / L | Previous / next display |
| Hyper + I | Maximize within the work area |
| Hyper + U | Center at 90% width and height |
| Both Shift keys | Toggle Caps Lock |
| Right Command | Right Control |

Repeat a half-screen shortcut to move across to the facing half of the adjacent display. Displays are ordered left to right, then top to bottom. Fullscreen windows are skipped. Hyper with comma, period or slash is swallowed.

## Build

On macOS with Xcode and Rust installed, run the following from the repository root.

```sh
./build.sh
cargo test --locked --release
build/Wynd.app/Contents/MacOS/Wynd --check
```

Move the app to Applications before granting permissions. The build uses the first Apple Development identity available, falling back to ad hoc signing. Set `SIGN_IDENTITY` to choose a specific identity. Ad hoc builds can lose permissions after an update.

## First run

1. Open Wynd. Grant Accessibility for window control and Input Monitoring for keyboard remapping in System Settings → Privacy & Security. Wynd asks once and exits. To request permissions again, run `open -n /Applications/Wynd.app --args --authorize`.
2. Quit Rectangle and Karabiner-Elements before opening Wynd again. Wynd refuses to start while Rectangle or a Karabiner remapping agent is running in your session.
3. Try a short Caps Lock tap in a text editor, then hold Caps Lock and press J or K. Test both Shift keys and Right Command before removing your previous utilities.

Use these commands to check access, manage launch at login, or quit.

```sh
open -n -W --stdout /dev/tty /Applications/Wynd.app --args --check
open -n /Applications/Wynd.app --args --login
open -n /Applications/Wynd.app --args --no-login
pkill -TERM -x Wynd
```

## Limitations

Wynd reserves F18 as an intermediate key for Caps Lock. It skips keyboards with other user mappings. A tap must finish within one second. Secure input can interrupt shortcuts, and some apps restrict window resizing.

Keyboard events are handled locally. The app does not record typed text or use the network. A normal quit restores its keyboard mappings. After a force quit, reopen and quit normally, reconnect the keyboard or restart macOS.
