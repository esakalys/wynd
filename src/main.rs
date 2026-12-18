use objc2::{
    class, msg_send,
    runtime::{AnyObject, Bool},
};
use std::{
    ffi::CString,
    ptr::null_mut as nil,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
type Id = *mut AnyObject;
macro_rules! obj {($($arg:tt)*)=>{{let x:Id=msg_send![$($arg)*];x}}}
macro_rules! call {($($arg:tt)*)=>{{let _:()=msg_send![$($arg)*];}}}
mod hid;
mod keys;
mod windows;
use keys::*;
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(v: Id);
    fn CFRetain(v: Id) -> Id;
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: Id) -> bool;
    static kAXTrustedCheckOptionPrompt: Id;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGEventTapCreate(
        location: u32,
        placement: u32,
        options: u32,
        mask: u64,
        cb: extern "C" fn(Id, u32, Id, *mut std::ffi::c_void) -> Id,
        data: *mut std::ffi::c_void,
    ) -> Id;
    fn CGEventTapEnable(tap: Id, on: bool);
    fn CGEventGetIntegerValueField(e: Id, field: u32) -> i64;
    fn CGEventGetTimestamp(e: Id) -> u64;
    fn CGEventGetFlags(e: Id) -> u64;
    fn CGEventSetFlags(e: Id, flags: u64);
    fn CGEventSetIntegerValueField(e: Id, field: u32, value: i64);
    fn CGEventSetType(e: Id, kind: u32);
    fn CGEventCreateKeyboardEvent(src: Id, key: u16, down: bool) -> Id;
    fn CGEventTapPostEvent(proxy: Id, e: Id);
    fn CFMachPortCreateRunLoopSource(allocator: Id, port: Id, order: isize) -> Id;
    fn CFRunLoopGetCurrent() -> Id;
    static kCFRunLoopDefaultMode: Id;
    fn CFRunLoopAddSource(loop_: Id, source: Id, mode: Id);
    fn CFRunLoopRunInMode(mode: Id, seconds: f64, return_after: bool) -> i32;
    fn CFMachPortInvalidate(port: Id);
}
struct Owned(Id);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}
fn ns(s: &str) -> Id {
    let c = CString::new(s).unwrap();
    unsafe { obj![class!(NSString),stringWithUTF8String:c.as_ptr()] }
}
type Work = (Action, Vec<windows::Frame>);
struct State {
    keys: Keys,
    tap: Id,
    tx: mpsc::SyncSender<Work>,
}
const KEYCODE: u32 = 9;
const REPEAT: u32 = 8;
const VIRTUAL_FLAGS: u64 = HYPER | 0x2b;
extern "C" fn callback(proxy: Id, kind: u32, event: Id, data: *mut std::ffi::c_void) -> Id {
    unsafe {
        let state = &mut *data.cast::<State>();
        if kind >= 0xfffffffe {
            state.keys = Keys::default();
            CGEventTapEnable(state.tap, true);
            return event;
        }
        let flags = CGEventGetFlags(event);
        let key = if matches!(kind, DOWN | UP | FLAGS) {
            CGEventGetIntegerValueField(event, KEYCODE) as u16
        } else {
            0
        };
        let repeat = kind == DOWN && CGEventGetIntegerValueField(event, REPEAT) != 0;
        let physical = flags & !(1 << 23); // F18 adds the secondary Fn flag
        match state
            .keys
            .handle(kind, key, flags, CGEventGetTimestamp(event), repeat)
        {
            Effect::Pass => event,
            Effect::Modified => {
                CGEventSetFlags(event, flags | VIRTUAL_FLAGS);
                event
            }
            Effect::Window(action) => {
                let _ = state.tx.try_send((action, windows::screens()));
                nil()
            }
            Effect::Block => nil(),
            Effect::ToggleLock => {
                hid::toggle_caps();
                event
            }
            effect @ (Effect::HyperDown | Effect::HyperUp | Effect::Escape) => {
                CGEventSetType(event, FLAGS);
                CGEventSetIntegerValueField(event, KEYCODE, 55);
                CGEventSetFlags(
                    event,
                    if effect == Effect::HyperDown {
                        physical | VIRTUAL_FLAGS
                    } else {
                        physical
                    },
                );
                if effect == Effect::Escape {
                    CGEventTapPostEvent(proxy, event);
                    for down in [true, false] {
                        let escape = Owned(CGEventCreateKeyboardEvent(nil(), 53, down));
                        if !escape.0.is_null() {
                            CGEventSetFlags(escape.0, physical);
                            CGEventTapPostEvent(proxy, escape.0);
                        }
                    }
                    nil()
                } else {
                    event
                }
            }
        }
    }
}
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}
fn conflicts() -> bool {
    // Karabiner leaves its root daemon idle after Quit. The user agent
    // controls whether it actually grabs this session's keyboard.
    let uid = unsafe { libc::getuid() }.to_string();
    [
        "Rectangle",
        "Karabiner-Core-Service",
        "Karabiner-Console-User-Server",
    ]
    .iter()
    .any(|name| {
        std::process::Command::new("/usr/bin/pgrep")
            .args(["-u", &uid, "-x", name])
            .stdout(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}
fn lock_instance() -> Result<std::fs::File, &'static str> {
    use std::os::fd::AsRawFd;
    let path = std::env::temp_dir().join("wynd.lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|_| "Cannot open instance lock")?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("Already running");
    }
    Ok(file)
}

fn run() -> Result<(), &'static str> {
    let check = std::env::args().any(|s| s == "--check");
    let ask = std::env::args().any(|s| s == "--authorize");
    unsafe {
        let _ = obj![class!(NSApplication), sharedApplication];
        let mut keyboards = hid::Keyboards::new().ok_or("Cannot enumerate keyboard services")?;
        let ax = AXIsProcessTrusted();
        let listen = CGPreflightListenEventAccess();
        if check
            || ask
            || ((!ax || !listen) && !std::env::args().any(|s| s == "--no-login" || s == "--login"))
        {
            let screens = windows::screens();
            println!(
                "Accessibility: {ax}, input monitoring: {listen}, keyboards: {}, displays: {}, conflicts: {}",
                keyboards.count(),
                screens.len(),
                conflicts()
            );
            if ax {
                println!(
                    "Focused window readable: {}",
                    windows::focused(None, &screens).is_some()
                );
            }
            let defaults = obj![class!(NSUserDefaults), standardUserDefaults];
            let key = ns("RequestedPermissions");
            let requested: Bool = msg_send![defaults, boolForKey:key];
            if !check && (ask || !requested.as_bool()) && (!ax || !listen) {
                call![defaults, setBool:Bool::YES, forKey:key];
                if !ax {
                    let yes = obj![class!(NSNumber),numberWithBool:Bool::YES];
                    let options = obj![class!(NSDictionary),dictionaryWithObject:yes,forKey:kAXTrustedCheckOptionPrompt];
                    AXIsProcessTrustedWithOptions(options);
                }
                if !listen {
                    CGRequestListenEventAccess();
                }
            }
            return Ok(());
        }
        if std::env::args().any(|a| a == "--login" || a == "--no-login") {
            let service = obj![class!(SMAppService), mainAppService];
            let mut err: Id = nil();
            let ok: Bool = if std::env::args().any(|a| a == "--login") {
                msg_send![service,registerAndReturnError:&mut err]
            } else {
                msg_send![service,unregisterAndReturnError:&mut err]
            };
            return if ok.as_bool() {
                Ok(())
            } else {
                Err("Check Login Items in System Settings")
            };
        }
        if conflicts() {
            return Err("Quit Rectangle and Karabiner-Elements before starting");
        }
        let _lock = lock_instance()?;
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(sig, stop as *const () as usize);
        }
        let (tx, rx) = mpsc::sync_channel::<Work>(8);
        std::thread::spawn(move || {
            while let Ok((action, frames)) = rx.recv() {
                objc2::rc::autoreleasepool(|_| {
                    windows::focused(Some(action), &frames);
                });
            }
        });
        let mut state = Box::new(State {
            keys: Keys::default(),
            tap: nil(),
            tx,
        });
        let mask = [DOWN, UP, FLAGS, 1, 2, 3, 4, 6, 7, 22, 25, 26, 27]
            .iter()
            .fold(0u64, |m, k| m | (1 << k));
        let tap = Owned(CGEventTapCreate(
            1,
            0,
            0,
            mask,
            callback,
            (&raw mut *state).cast(),
        ));
        if tap.0.is_null() {
            return Err("Could not create keyboard event tap");
        }
        state.tap = tap.0;
        let source = Owned(CFMachPortCreateRunLoopSource(nil(), tap.0, 0));
        if source.0.is_null() {
            return Err("Cannot schedule keyboard service");
        }
        CFRunLoopAddSource(CFRunLoopGetCurrent(), source.0, kCFRunLoopDefaultMode);
        CGEventTapEnable(tap.0, true);
        let count = keyboards.refresh();
        if count == 0 {
            CFMachPortInvalidate(tap.0);
            return Err("No compatible keyboard or conflicting user key mapping");
        }
        println!("Active on {count} keyboard services");
        let mut last = std::time::Instant::now();
        while !STOP.load(Ordering::Relaxed) {
            objc2::rc::autoreleasepool(|_| {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1., true);
                if last.elapsed() >= Duration::from_secs(5) {
                    keyboards.refresh();
                    last = std::time::Instant::now();
                }
            });
        }
        drop(keyboards);
        CFMachPortInvalidate(tap.0);
    }
    Ok(())
}
fn main() {
    if let Err(message) = objc2::rc::autoreleasepool(|_| run()) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_events_without_posting() {
        // Exercise the real callback with private event objects only. Never post
        // events to the session, apply HID mappings, or resize a real window.
        objc2::rc::autoreleasepool(|_| unsafe {
            let (tx, rx) = mpsc::sync_channel(2);
            let mut state = State {
                keys: Keys::default(),
                tap: nil(),
                tx,
            };
            let mut route = |key, down| {
                let e = Owned(CGEventCreateKeyboardEvent(nil(), key, down));
                assert!(!e.0.is_null());
                CGEventSetFlags(e.0, 0);
                let result = callback(
                    nil(),
                    if down { DOWN } else { UP },
                    e.0,
                    (&raw mut state).cast(),
                );
                if result.is_null() {
                    None
                } else {
                    Some(CGEventGetFlags(result))
                }
            };
            assert_eq!(route(F18, true), Some(VIRTUAL_FLAGS));
            assert_eq!(route(43, true), None);
            assert_eq!(route(43, false), None);
            assert_eq!(route(0, true), Some(VIRTUAL_FLAGS));
            assert_eq!(route(0, false), Some(VIRTUAL_FLAGS));
            assert_eq!(route(F18, false), Some(0));
            assert_eq!(route(0, true), Some(0));
            assert!(rx.try_recv().is_err());
        })
    }
}
