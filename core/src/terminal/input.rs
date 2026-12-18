//! Keyboard input, encoded the way the terminal's modes expect.

use alacritty_terminal::term::TermMode;
use bitflags::bitflags;

bitflags! {
    /// Modifier keys held during a key press.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Mods: u8 {
        const SHIFT = 1;
        const CTRL = 2;
        const ALT = 4;
        const SUPER = 8;
    }
}

/// A key that does not produce a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    Enter,
    Tab,
    Backspace,
    Escape,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Named(NamedKey),
    /// The character on the keycap, before Shift is applied.
    Char(char),
}

/// One key press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Mods,
    /// The text the press produced, if the toolkit reported one. It already
    /// includes Shift and the keyboard layout.
    pub text: Option<String>,
}

/// Encode a key press for a terminal in `mode`. `None` means the key sends
/// nothing.
pub fn encode(mode: TermMode, event: &KeyEvent) -> Option<Vec<u8>> {
    let mods = event.mods;
    let escape: &[u8] = if mods.contains(Mods::ALT) { b"\x1b" } else { b"" };

    match event.key {
        Key::Char(c) if mods.contains(Mods::CTRL) => {
            let byte = [control_byte(c.to_ascii_lowercase())?];
            Some([escape, &byte].concat())
        },
        Key::Char(c) if mods.contains(Mods::ALT) => {
            let text = event.text.clone().unwrap_or_else(|| c.to_string());
            let mut bytes = escape.to_vec();
            bytes.extend_from_slice(text.as_bytes());
            Some(bytes)
        },
        Key::Char(c) => Some(event.text.clone().unwrap_or_else(|| c.to_string()).into_bytes()),
        Key::Named(named) => named_sequence(mode, named, mods),
    }
}

/// Encode pasted text for a terminal in `mode`.
pub fn paste(mode: TermMode, text: &str) -> Vec<u8> {
    // Control characters are dropped, so a paste can never act as keystrokes;
    // `\r` is what a program reads as Enter.
    let mut bytes = Vec::with_capacity(text.len());
    let mut utf8 = [0u8; 4];
    for c in text.chars() {
        match c {
            '\n' | '\u{b}' | '\u{c}' => bytes.push(b'\r'),
            c if c.is_control() && c != '\t' => (),
            c => bytes.extend_from_slice(c.encode_utf8(&mut utf8).as_bytes()),
        }
    }
    if mode.contains(TermMode::BRACKETED_PASTE) {
        let mut wrapped = Vec::with_capacity(bytes.len() + 12);
        wrapped.extend_from_slice(b"\x1b[200~");
        wrapped.extend_from_slice(&bytes);
        wrapped.extend_from_slice(b"\x1b[201~");
        wrapped
    } else {
        bytes
    }
}

fn named_sequence(mode: TermMode, key: NamedKey, mods: Mods) -> Option<Vec<u8>> {
    let escape: &[u8] = if mods.contains(Mods::ALT) { b"\x1b" } else { b"" };
    let cursor = |letter: char| Some(cursor_key(mode, letter, mods));

    Some(match key {
        NamedKey::Enter if mods.contains(Mods::CTRL) => [escape, b"\n"].concat(),
        NamedKey::Enter if mode.contains(TermMode::LINE_FEED_NEW_LINE) => [escape, b"\r\n"].concat(),
        NamedKey::Enter => [escape, b"\r"].concat(),
        NamedKey::Tab if mods == Mods::SHIFT => b"\x1b[Z".to_vec(),
        NamedKey::Tab => [escape, b"\t"].concat(),
        NamedKey::Backspace if mods.contains(Mods::CTRL) => [escape, b"\x08"].concat(),
        NamedKey::Backspace => [escape, b"\x7f"].concat(),
        NamedKey::Escape => [escape, b"\x1b"].concat(),
        NamedKey::Insert => return Some(tilde_key(2, mods)),
        NamedKey::Delete => return Some(tilde_key(3, mods)),
        NamedKey::PageUp => return Some(tilde_key(5, mods)),
        NamedKey::PageDown => return Some(tilde_key(6, mods)),
        NamedKey::Home => return cursor('H'),
        NamedKey::End => return cursor('F'),
        NamedKey::Left => return cursor('D'),
        NamedKey::Right => return cursor('C'),
        NamedKey::Up => return cursor('A'),
        NamedKey::Down => return cursor('B'),
        // F1 to F4 send `SS3 P` to `SS3 S`; with a modifier they switch to the `CSI 1 ; m X` form.
        NamedKey::F(n) if (1..=4).contains(&n) => {
            let letter = (b'P' + n - 1) as char;
            match modifier_param(mods) {
                Some(m) => return Some(format!("\x1b[1;{m}{letter}").into_bytes()),
                None => return Some([b'\x1b', b'O', letter as u8].to_vec()),
            }
        },
        // The numbers xterm assigns to F5 to F12.
        NamedKey::F(n) if (5..=12).contains(&n) => {
            return Some(tilde_key([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)], mods));
        },
        NamedKey::F(_) => return None,
    })
}

/// `CSI number ~`, or `CSI number ; modifier ~` when a modifier is held.
fn tilde_key(number: u8, mods: Mods) -> Vec<u8> {
    match modifier_param(mods) {
        Some(m) => format!("\x1b[{number};{m}~"),
        None => format!("\x1b[{number}~"),
    }
    .into_bytes()
}

/// A cursor-position key: `CSI letter`, or `SS3 letter` in application cursor
/// mode, or `CSI 1 ; modifier letter` when a modifier is held.
fn cursor_key(mode: TermMode, letter: char, mods: Mods) -> Vec<u8> {
    match modifier_param(mods) {
        Some(m) => format!("\x1b[1;{m}{letter}"),
        None if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{letter}"),
        None => format!("\x1b[{letter}"),
    }
    .into_bytes()
}

/// The xterm modifier parameter: 1 plus 1 for Shift, 2 for Alt, 4 for Ctrl and
/// 8 for Super. `None` without modifiers.
fn modifier_param(mods: Mods) -> Option<u8> {
    let mut param = 1;
    param += 4 * mods.contains(Mods::CTRL) as u8;
    param += 2 * mods.contains(Mods::ALT) as u8;
    param += mods.contains(Mods::SHIFT) as u8;
    param += 8 * mods.contains(Mods::SUPER) as u8;
    (param > 1).then_some(param)
}

/// The control byte sent by Ctrl plus `c`, when there is one.
fn control_byte(c: char) -> Option<u8> {
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '7' | '-' | '/' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods, text: None }
    }

    fn plain(key: Key) -> Vec<u8> {
        encode(TermMode::default(), &press(key, Mods::empty())).expect("the key sends something")
    }

    fn char_key(c: char, mods: Mods, text: &str) -> KeyEvent {
        KeyEvent { key: Key::Char(c), mods, text: Some(text.to_owned()) }
    }

    #[test]
    fn text_keys_send_their_text() {
        let event = char_key('c', Mods::SHIFT, "C");
        assert_eq!(encode(TermMode::default(), &event), Some(b"C".to_vec()));

        // Text the toolkit reports wins over the keycap, so any layout works.
        let event = char_key('q', Mods::empty(), "é");
        assert_eq!(encode(TermMode::default(), &event), Some("é".as_bytes().to_vec()));
    }

    #[test]
    fn ctrl_turns_characters_into_control_bytes() {
        let mode = TermMode::default();
        assert_eq!(encode(mode, &press(Key::Char('c'), Mods::CTRL)), Some(vec![3]));
        // Shift does not change the control byte.
        assert_eq!(encode(mode, &press(Key::Char('c'), Mods::CTRL | Mods::SHIFT)), Some(vec![3]));
        assert_eq!(encode(mode, &press(Key::Char(' '), Mods::CTRL)), Some(vec![0]));
        assert_eq!(encode(mode, &press(Key::Char('['), Mods::CTRL)), Some(vec![0x1b]));
        assert_eq!(encode(mode, &press(Key::Char('6'), Mods::CTRL)), Some(vec![0x1e]));
        // Keys without a control byte send nothing.
        assert_eq!(encode(mode, &press(Key::Char('9'), Mods::CTRL)), None);
    }

    #[test]
    fn alt_prefixes_with_escape() {
        let mode = TermMode::default();
        let event = char_key('b', Mods::ALT, "b");
        assert_eq!(encode(mode, &event), Some(b"\x1bb".to_vec()));
        assert_eq!(encode(mode, &press(Key::Named(NamedKey::Enter), Mods::ALT)), Some(b"\x1b\r".to_vec()));
        // Ctrl and Alt together.
        assert_eq!(encode(mode, &press(Key::Char('b'), Mods::CTRL | Mods::ALT)), Some(b"\x1b\x02".to_vec()));
    }

    #[test]
    fn named_keys_follow_the_terminal_modes() {
        let mut mode = TermMode::default();
        assert_eq!(plain(Key::Named(NamedKey::Enter)), b"\r");
        assert_eq!(plain(Key::Named(NamedKey::Tab)), b"\t");
        assert_eq!(plain(Key::Named(NamedKey::Backspace)), b"\x7f");
        assert_eq!(plain(Key::Named(NamedKey::Up)), b"\x1b[A");
        assert_eq!(plain(Key::Named(NamedKey::Home)), b"\x1b[H");
        assert_eq!(plain(Key::Named(NamedKey::F(1))), b"\x1bOP");
        assert_eq!(plain(Key::Named(NamedKey::F(5))), b"\x1b[15~");

        // Application cursor keys and newline mode.
        mode.insert(TermMode::APP_CURSOR | TermMode::LINE_FEED_NEW_LINE);
        let in_mode = |key| encode(mode, &press(key, Mods::empty()));
        assert_eq!(in_mode(Key::Named(NamedKey::Up)), Some(b"\x1bOA".to_vec()));
        assert_eq!(in_mode(Key::Named(NamedKey::End)), Some(b"\x1bOF".to_vec()));
        assert_eq!(in_mode(Key::Named(NamedKey::Enter)), Some(b"\r\n".to_vec()));
        // ...and they leave keys alone that have no application form.
        assert_eq!(in_mode(Key::Named(NamedKey::PageUp)), Some(b"\x1b[5~".to_vec()));
    }

    #[test]
    fn modifiers_become_xterm_parameters() {
        let encode_with = |key, mods| encode(TermMode::default(), &press(key, mods));
        assert_eq!(encode_with(Key::Named(NamedKey::Up), Mods::CTRL), Some(b"\x1b[1;5A".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::Up), Mods::SHIFT | Mods::ALT), Some(b"\x1b[1;4A".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::F(5)), Mods::CTRL), Some(b"\x1b[15;5~".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::F(2)), Mods::ALT), Some(b"\x1b[1;3Q".to_vec()));
        // Alt is part of the parameter here, so there is no extra escape.
        assert_eq!(encode_with(Key::Named(NamedKey::Left), Mods::ALT), Some(b"\x1b[1;3D".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::Delete), Mods::ALT), Some(b"\x1b[3;3~".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::F(5)), Mods::ALT), Some(b"\x1b[15;3~".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::Tab), Mods::SHIFT), Some(b"\x1b[Z".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::Enter), Mods::CTRL), Some(b"\n".to_vec()));
        assert_eq!(encode_with(Key::Named(NamedKey::Backspace), Mods::CTRL), Some(b"\x08".to_vec()));
    }

    #[test]
    fn paste_brackets_and_sanitizes() {
        let text = "a\nb\u{3}\tc\u{7f}";
        assert_eq!(paste(TermMode::default(), text), b"a\rb\tc".to_vec());

        let mode = TermMode::BRACKETED_PASTE;
        assert_eq!(paste(mode, text), b"\x1b[200~a\rb\tc\x1b[201~".to_vec());
    }
}
