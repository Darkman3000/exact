//! The compositor supplies both the keymap and its modifier state.
use std::{ffi::c_void, os::fd::OwnedFd, os::unix::fs::FileExt};
// The three constructors may fail. A live XKB handle is never null.
type Handle = std::ptr::NonNull<c_void>;
#[link(name = "libxkbcommon.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn xkb_context_new(flags: u32) -> Option<Handle>;
    fn xkb_context_unref(context: Handle);
    fn xkb_keymap_new_from_string(
        context: Handle,
        map: *const u8,
        format: u32,
        flags: u32,
    ) -> Option<Handle>;
    fn xkb_keymap_unref(keymap: Handle);
    fn xkb_state_new(keymap: Handle) -> Option<Handle>;
    fn xkb_state_unref(state: Handle);
    fn xkb_state_update_mask(state: Handle, d: u32, l: u32, k: u32, a: u32, b: u32, c: u32) -> u32;
    fn xkb_state_key_get_one_sym(state: Handle, key: u32) -> u32;
    fn xkb_state_key_get_utf32(state: Handle, key: u32) -> u32;
    fn xkb_state_serialize_mods(state: Handle, which: u32) -> u32;
    fn xkb_state_key_get_consumed_mods2(state: Handle, key: u32, mode: u32) -> u32;
}

// The eight core XKB modifier slots are fixed. Ignore locks and
// distinguish the level switch from an application shortcut.
const SHIFT: u32 = 1;
pub(super) const CONTROL: u32 = 1 << 2;
pub(super) const ALT: u32 = 1 << 3;
const SUPER: u32 = 1 << 6;
const LEVEL: u32 = 1 << 7;

pub(super) struct Keyboard(Handle, u32);
impl Drop for Keyboard {
    fn drop(&mut self) {
        // SAFETY: the keyboard owns the only reference returned by xkb_state_new.
        unsafe {
            xkb_state_unref(self.0);
        }
    }
}
pub(super) struct Key {
    pub symbol: u32,
    pub text: Option<char>,
    pub shift: bool,
    pub control: bool,
    pub reserved: bool,
}

impl Keyboard {
    pub fn read(fd: OwnedFd, size: u32) -> Option<Self> {
        if size == 0 || size > 16 * 1024 * 1024 {
            return None;
        }
        let mut bytes = vec![0; size as usize];
        // The compositor may send descriptors sharing an open file description.
        // Reading must leave its offset unchanged for the next client.
        std::fs::File::from(fd).read_exact_at(&mut bytes, 0).ok()?;
        let data = std::ffi::CStr::from_bytes_with_nul(&bytes).ok()?;
        // SAFETY: XKB copies the string. Each dependent object retains its parent.
        unsafe {
            let context = xkb_context_new(0)?;
            let map = xkb_keymap_new_from_string(context, data.as_ptr().cast(), 1, 0);
            xkb_context_unref(context);
            let map = map?;
            let state = xkb_state_new(map);
            xkb_keymap_unref(map);
            state.map(|state| Self(state, 0))
        }
    }
    pub fn masks(&mut self, d: u32, l: u32, k: u32, g: u32) {
        // SAFETY: the state is owned and exclusively borrowed here.
        unsafe {
            xkb_state_update_mask(self.0, d, l, k, 0, 0, g);
            // Keep one effective mask for shortcuts, repeats and pointer selection.
            let active = xkb_state_serialize_mods(self.0, 8);
            self.1 = active & (SHIFT | CONTROL | ALT | SUPER | LEVEL);
        }
    }
    pub fn modifiers(&self) -> u32 {
        self.1
    }
    pub fn shift(&self) -> bool {
        self.modifiers() & SHIFT != 0
    }
    pub fn translate(&self, code: u32) -> Key {
        let key = code.saturating_add(8);
        let reserved = self.modifiers() & (ALT | SUPER);
        // SAFETY: the keyboard owns the state throughout the lookups.
        unsafe {
            Key {
                // XKB puts KP_Home through KP_End in the same order as Home through End.
                symbol: match xkb_state_key_get_one_sym(self.0, key) {
                    s @ 0xff95..=0xff9c => 0xff50 + (s - 0xff95),
                    0xff9f => 0xffff, // KP_Delete
                    s => s,
                },
                text: char::from_u32(xkb_state_key_get_utf32(self.0, key))
                    .filter(|c| !c.is_control()),
                shift: self.shift(),
                control: self.modifiers() & CONTROL != 0,
                // Keep a modifier that selected the actual character. Mode 1
                // considers the active combination, including layout-specific levels.
                reserved: reserved != 0
                    && reserved & !xkb_state_key_get_consumed_mods2(self.0, key, 1) != 0,
            }
        }
    }
}
