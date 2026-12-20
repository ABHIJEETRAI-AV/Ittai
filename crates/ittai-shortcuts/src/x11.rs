//! X11 key grab inside the daemon. Only used for X11 sessions; Wayland
//! sessions use the portal or a native desktop keybinding.

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
use x11rb::rust_connection::RustConnection;

use crate::combo::Combo;
use crate::method::Target;

const ENTER: u32 = 0xff0d;
const ESCAPE: u32 = 0xff1b;
const TAB: u32 = 0xff09;
const BACKSPACE: u32 = 0xff08;
const DELETE: u32 = 0xffff;
const INSERT: u32 = 0xff63;
const HOME: u32 = 0xff50;
const END: u32 = 0xff57;
const PAGE_UP: u32 = 0xff55;
const PAGE_DOWN: u32 = 0xff56;
const UP: u32 = 0xff52;
const DOWN: u32 = 0xff54;
const LEFT: u32 = 0xff51;
const RIGHT: u32 = 0xff53;
const PRINT: u32 = 0xff61;
const PAUSE: u32 = 0xff13;
const MENU: u32 = 0xff67;
const CAPS_LOCK: u32 = 0xffe5;
const NUM_LOCK: u32 = 0xff7f;
const SCROLL_LOCK: u32 = 0xff14;

fn keysym_for(key: &str) -> Option<u32> {
    if key.chars().count() == 1 {
        let ch = key.chars().next()?;
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u32);
        }
    }
    Some(match key {
        "Space" => 0x20,
        "Return" => ENTER,
        "Escape" => ESCAPE,
        "Tab" => TAB,
        "BackSpace" => BACKSPACE,
        "Delete" => DELETE,
        "Insert" => INSERT,
        "Home" => HOME,
        "End" => END,
        "Page_Up" => PAGE_UP,
        "Page_Down" => PAGE_DOWN,
        "Up" => UP,
        "Down" => DOWN,
        "Left" => LEFT,
        "Right" => RIGHT,
        "Print" => PRINT,
        "Pause" => PAUSE,
        "Menu" => MENU,
        "Caps_Lock" => CAPS_LOCK,
        "Num_Lock" => NUM_LOCK,
        "Scroll_Lock" => SCROLL_LOCK,
        "minus" => 0x2d,
        "equal" => 0x3d,
        "comma" => 0x2c,
        "period" => 0x2e,
        "slash" => 0x2f,
        "backslash" => 0x5c,
        "semicolon" => 0x3b,
        "apostrophe" => 0x27,
        "grave" => 0x60,
        "bracketleft" => 0x5b,
        "bracketright" => 0x5d,
        other => {
            if let Some(number) = other.strip_prefix('F') {
                let index: u32 = number.parse().ok()?;
                if (1..=24).contains(&index) {
                    return Some(0xffbe + index - 1);
                }
            }
            return None;
        }
    })
}

fn modifier_mask(combo: &Combo) -> u16 {
    let mut mask = 0u16;
    if combo.ctrl {
        mask |= u16::from(ModMask::CONTROL);
    }
    if combo.shift {
        mask |= u16::from(ModMask::SHIFT);
    }
    if combo.alt {
        mask |= u16::from(ModMask::M1);
    }
    if combo.super_key {
        mask |= u16::from(ModMask::M4);
    }
    mask
}

struct Grab {
    keycode: u8,
    modifiers: u16,
    target: Target,
}

/// An X11 connection with grabbed shortcut keys.
pub struct X11Grab {
    connection: RustConnection,
    root: u32,
    grabs: Vec<Grab>,
}

impl X11Grab {
    /// Open the display from `$DISPLAY`.
    pub fn connect() -> Result<Self, String> {
        let (connection, screen_number) = RustConnection::connect(None)
            .map_err(|error| format!("cannot open X11 display: {error}"))?;
        let screen = connection
            .setup()
            .roots
            .get(screen_number)
            .ok_or_else(|| "X11 display has no screen".to_string())?
            .clone();
        Ok(Self {
            connection,
            root: screen.root,
            grabs: Vec::new(),
        })
    }

    fn keycode_for(&self, key: &str) -> Result<u8, String> {
        let keysym =
            keysym_for(key).ok_or_else(|| format!("X11 key grab does not support `{key}`"))?;
        let setup = self.connection.setup();
        let min = setup.min_keycode;
        let max = setup.max_keycode;
        let count = max.saturating_sub(min).saturating_add(1);
        let mapping = self
            .connection
            .get_keyboard_mapping(min, count)
            .map_err(|error| format!("cannot read X11 keyboard mapping: {error}"))?
            .reply()
            .map_err(|error| format!("cannot read X11 keyboard mapping: {error}"))?;
        let per = mapping.keysyms_per_keycode as usize;
        if per == 0 {
            return Err("X11 keyboard mapping is empty".into());
        }
        for (index, keysyms) in mapping.keysyms.chunks(per).enumerate() {
            if keysyms.iter().any(|candidate| *candidate == keysym) {
                return Ok(min + index as u8);
            }
        }
        Err(format!("X11 keycode not found for `{key}`"))
    }

    /// Grab a combination for a target. Fails when another client already
    /// holds the combination.
    pub fn grab(&mut self, combo: &Combo, target: Target) -> Result<(), String> {
        if !combo.is_global() {
            return Err("X11 key grab needs Ctrl, Alt or Super".into());
        }
        let keycode = self.keycode_for(&combo.key)?;
        let base = modifier_mask(combo);
        let num_lock = u16::from(ModMask::M2);
        let caps_lock = u16::from(ModMask::LOCK);
        let variants = [
            base,
            base | num_lock,
            base | caps_lock,
            base | num_lock | caps_lock,
        ];
        for modifiers in variants {
            self.connection
                .grab_key(
                    false,
                    self.root,
                    ModMask::from(modifiers),
                    keycode,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .map_err(|error| format!("cannot grab key: {error}"))?
                .check()
                .map_err(|error| {
                    format!(
                        "{} is already grabbed by another application ({error})",
                        combo.display()
                    )
                })?;
        }
        self.connection
            .flush()
            .map_err(|error| format!("cannot flush X11 request: {error}"))?;
        self.grabs.push(Grab {
            keycode,
            modifiers: base,
            target,
        });
        Ok(())
    }

    /// Release all keys grabbed by this daemon.
    pub fn clear(&mut self) {
        let num_lock = u16::from(ModMask::M2);
        let caps_lock = u16::from(ModMask::LOCK);
        for grab in self.grabs.drain(..) {
            for modifiers in [
                grab.modifiers,
                grab.modifiers | num_lock,
                grab.modifiers | caps_lock,
                grab.modifiers | num_lock | caps_lock,
            ] {
                let _ =
                    self.connection
                        .ungrab_key(grab.keycode, self.root, ModMask::from(modifiers));
            }
        }
        let _ = self.connection.flush();
    }

    /// Collect key presses that match a grabbed shortcut.
    pub fn poll(&mut self) -> Vec<Target> {
        let mut pressed = Vec::new();
        loop {
            match self.connection.poll_for_event() {
                Ok(Some(Event::KeyPress(event))) => {
                    let lock_mask = u16::from(ModMask::M2) | u16::from(ModMask::LOCK);
                    let modifiers = u16::from(event.state) & !lock_mask;
                    for grab in &self.grabs {
                        if grab.keycode == event.detail && grab.modifiers == modifiers {
                            pressed.push(grab.target);
                        }
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => break,
            }
        }
        pressed
    }
}

impl Drop for X11Grab {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_keysyms_and_modifiers() {
        assert_eq!(keysym_for("k"), Some(0x6b));
        assert_eq!(keysym_for("Space"), Some(0x20));
        assert_eq!(keysym_for("F5"), Some(0xffbe + 4));
        assert_eq!(keysym_for("UnknownKey"), None);
        let combo = Combo::parse("Ctrl+Alt+Shift+Super+Space").unwrap();
        let mask = modifier_mask(&combo);
        assert_eq!(
            mask & u16::from(ModMask::CONTROL),
            u16::from(ModMask::CONTROL)
        );
        assert_eq!(mask & u16::from(ModMask::M1), u16::from(ModMask::M1));
        assert_eq!(mask & u16::from(ModMask::SHIFT), u16::from(ModMask::SHIFT));
        assert_eq!(mask & u16::from(ModMask::M4), u16::from(ModMask::M4));
    }
}
