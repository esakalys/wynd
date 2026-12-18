use super::*;
use std::collections::BTreeMap;
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDEventSystemClientCreateSimpleClient(allocator: Id) -> Id;
    fn IOHIDEventSystemClientCopyServices(client: Id) -> Id;
    fn IOHIDServiceClientConformsTo(service: Id, page: u32, usage: u32) -> u32;
    fn IOHIDServiceClientCopyProperty(service: Id, key: Id) -> Id;
    fn IOHIDServiceClientSetProperty(service: Id, key: Id, value: Id) -> u8;
    fn IOHIDServiceClientGetRegistryID(service: Id) -> Id;
    fn CFArrayGetCount(array: Id) -> isize;
    fn CFArrayGetValueAtIndex(array: Id, index: isize) -> Id;
    fn IOServiceMatching(name: *const i8) -> Id;
    fn IOServiceGetMatchingService(port: u32, matching: Id) -> u32;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, connect: *mut u32) -> i32;
    fn IOHIDGetModifierLockState(connect: u32, selector: i32, out: *mut bool) -> i32;
    fn IOHIDSetModifierLockState(connect: u32, selector: i32, on: bool) -> i32;
    fn IOObjectRelease(service: u32) -> i32;
    fn IOServiceClose(connect: u32) -> i32;
    static mach_task_self_: u32;
}
pub fn toggle_caps() {
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
        if service == 0 {
            return;
        }
        let mut conn = 0;
        if IOServiceOpen(service, mach_task_self_, 1, &mut conn) == 0 {
            let mut state = false;
            if IOHIDGetModifierLockState(conn, 1, &mut state) == 0 {
                IOHIDSetModifierLockState(conn, 1, !state);
            }
            IOServiceClose(conn);
        }
        IOObjectRelease(service);
    }
}

// HID usage page 7: Caps Lock -> F18, Right Command -> Right Control.
const PAIRS: [(u64, u64); 2] = [(0x700000039, 0x70000006d), (0x7000000e7, 0x7000000e4)];
fn mapping() -> Id {
    unsafe {
        let array = obj![class!(NSMutableArray), array];
        for (src, dst) in PAIRS {
            let pair = obj![class!(NSMutableDictionary), dictionary];
            for (key, value) in [
                ("HIDKeyboardModifierMappingSrc", src),
                ("HIDKeyboardModifierMappingDst", dst),
            ] {
                let number = obj![class!(NSNumber),numberWithUnsignedLongLong:value];
                call![pair,setObject:number,forKey:ns(key)];
            }
            call![array,addObject:pair];
        }
        array
    }
}
pub struct Keyboards {
    client: Owned,
    active: BTreeMap<u64, Owned>,
}
impl Keyboards {
    pub fn new() -> Option<Self> {
        let client = Owned(unsafe { IOHIDEventSystemClientCreateSimpleClient(nil()) });
        (!client.0.is_null()).then_some(Self {
            client,
            active: BTreeMap::new(),
        })
    }
    fn services(&self, mut visit: impl FnMut(u64, Id)) {
        unsafe {
            let services = Owned(IOHIDEventSystemClientCopyServices(self.client.0));
            if services.0.is_null() {
                return;
            }
            for i in 0..CFArrayGetCount(services.0) {
                let device = CFArrayGetValueAtIndex(services.0, i);
                if IOHIDServiceClientConformsTo(device, 1, 6) == 0 {
                    continue;
                }
                let id = IOHIDServiceClientGetRegistryID(device);
                if !id.is_null() {
                    visit(msg_send![id, unsignedLongLongValue], device);
                }
            }
        }
    }
    pub fn count(&self) -> usize {
        let mut n = 0;
        self.services(|_, _| n += 1);
        n
    }
    pub fn refresh(&mut self) -> usize {
        let map = mapping();
        let key = ns("UserKeyMapping");
        let mut next = BTreeMap::new();
        self.services(|id, device| unsafe {
            let existing = Owned(IOHIDServiceClientCopyProperty(device, key));
            let empty = existing.0.is_null() || CFArrayGetCount(existing.0) == 0;
            // Do not replace an unrelated user mapping.
            let ours = !empty && {
                let same: Bool = msg_send![map,isEqual:existing.0];
                same.as_bool()
            };
            let applied = if empty && IOHIDServiceClientSetProperty(device, key, map) != 0 {
                let readback = Owned(IOHIDServiceClientCopyProperty(device, key));
                let same: Bool = msg_send![map,isEqual:readback.0];
                same.as_bool()
            } else {
                false
            };
            if ours || applied {
                next.insert(id, Owned(CFRetain(device)));
            }
        });
        self.active = next;
        self.active.len()
    }
}
impl Drop for Keyboards {
    fn drop(&mut self) {
        let map = mapping();
        let key = ns("UserKeyMapping");
        for device in self.active.values() {
            unsafe {
                let current = Owned(IOHIDServiceClientCopyProperty(device.0, key));
                let same: Bool = msg_send![map,isEqual:current.0];
                if same.as_bool() {
                    IOHIDServiceClientSetProperty(device.0, key, obj![class!(NSArray), array]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_mapping_payload() {
        objc2::rc::autoreleasepool(|_| unsafe {
            let array = mapping();
            assert_eq!(CFArrayGetCount(array), 2);
            for (i, (from, to)) in [(0x39u64, 0x6du64), (0xe7, 0xe4)].into_iter().enumerate() {
                let pair = CFArrayGetValueAtIndex(array, i as isize);
                for (field, usage) in [
                    ("HIDKeyboardModifierMappingSrc", from),
                    ("HIDKeyboardModifierMappingDst", to),
                ] {
                    let n = obj![pair,objectForKey:ns(field)];
                    let v: u64 = msg_send![n, unsignedLongLongValue];
                    assert_eq!(v, (7u64 << 32) | usage);
                }
            }
        });
    }
}
