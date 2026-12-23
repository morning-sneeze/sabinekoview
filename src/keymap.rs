//! キーの割り当て（シート No.174）。既定は MassiGra 0.45 に合わせる（`command.rs` の表）。

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use egui::{Key, Modifiers};

use crate::command::{Action, COMMANDS, Command};

/// 設定ファイルに書く、直した割り当て：機能の名前と、キーの並び。直していない機能は書かない。
pub type KeySettings = BTreeMap<String, Vec<String>>;

/// 1つの機能に割り当てられるキーの数の上限（MassiGra と同じ）。
pub const MAX_KEYS: usize = 8;

/// キー。テンキーの数字は、上に並んだ数字キーと区別する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Key(Key),
    /// NumLock がオンのときの、テンキーの 0〜9。
    Numpad(u8),
    NumpadDecimal,
}

/// 修飾キーとの組み合わせ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shortcut {
    ctrl: bool,
    shift: bool,
    alt: bool,
    button: Button,
}

impl Shortcut {
    pub fn new(button: Button, m: Modifiers) -> Self {
        Self {
            ctrl: m.ctrl || m.command,
            // 記号は、Shift を押すかどうかがキーボードの種類で違うので、出てくる文字だけで決める。
            shift: m.shift && !matches!(button, Button::Key(k) if is_symbol(k)),
            alt: m.alt,
            button,
        }
    }

    /// 割り当てに使えるか。修飾キーや Lock 系のキーだけでは使えない。
    pub fn is_usable(self) -> bool {
        use Key::*;
        !matches!(
            self.button,
            Button::Key(
                ShiftLeft
                    | ShiftRight
                    | ControlLeft
                    | ControlRight
                    | AltLeft
                    | AltRight
                    | SuperLeft
                    | SuperRight
                    | CapsLock
                    | NumLock
                    | ScrollLock
                    | PrintScreen
                    | Fn
                    | Copy
                    | Cut
                    | Paste
            )
        )
    }

    /// 設定ファイルの書き方（`Ctrl+Shift+PageUp`、`Num7`、`Num.`）から読む。
    pub fn parse(text: &str) -> Option<Self> {
        let mut m = Modifiers::NONE;
        let mut rest = text;
        loop {
            if let Some(r) = rest.strip_prefix("Ctrl+") {
                m.ctrl = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                m.shift = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                m.alt = true;
                rest = r;
            } else {
                break;
            }
        }
        let button = match rest.strip_prefix("Num") {
            Some(".") => Button::NumpadDecimal,
            Some(n) if n.len() == 1 => Button::Numpad(n.parse().ok()?),
            _ => Button::Key(Key::from_name(rest)?),
        };
        Some(Self::new(button, m))
    }

    /// 画面に出す書き方。
    pub fn label(self) -> String {
        let key = match self.button {
            Button::Key(k) => match k {
                Key::ArrowUp => "↑",
                Key::ArrowDown => "↓",
                Key::ArrowLeft => "←",
                Key::ArrowRight => "→",
                Key::Escape => "Esc",
                Key::Backspace => "BackSpace",
                Key::Menu => "Application",
                Key::Minus => "-",
                k => k.symbol_or_name(),
            }
            .to_owned(),
            Button::Numpad(n) => format!("Num{n}"),
            Button::NumpadDecimal => "Num.".to_owned(),
        };
        format!("{}{key}", self.modifiers())
    }

    fn modifiers(self) -> String {
        [
            (self.ctrl, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ]
        .iter()
        .filter_map(|(on, name)| on.then_some(*name))
        .collect()
    }
}

/// 設定ファイルの書き方。
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.modifiers())?;
        match self.button {
            Button::Key(k) => f.write_str(k.name()),
            Button::Numpad(n) => write!(f, "Num{n}"),
            Button::NumpadDecimal => f.write_str("Num."),
        }
    }
}

fn is_symbol(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        Colon
            | Comma
            | Backslash
            | Slash
            | Pipe
            | Questionmark
            | Exclamationmark
            | OpenBracket
            | CloseBracket
            | OpenCurlyBracket
            | CloseCurlyBracket
            | Backtick
            | Minus
            | Period
            | Plus
            | Equals
            | Semicolon
            | Quote
    )
}

/// 機能に割り当てられているキー。読めない書き方のものは飛ばす。
pub fn keys_of(settings: &KeySettings, command: &Command) -> Vec<Shortcut> {
    match settings.get(command.id) {
        Some(keys) => keys.iter().filter_map(|k| Shortcut::parse(k)).collect(),
        None => default_keys(command),
    }
}

pub fn default_keys(command: &Command) -> Vec<Shortcut> {
    let parse = |k: &&str| Shortcut::parse(k).expect("default keys are valid");
    command.keys.iter().map(parse).collect()
}

/// 機能のキーを `keys` にする。既定と同じなら、設定から消す。
pub fn set_keys(settings: &mut KeySettings, command: &Command, keys: &[Shortcut]) {
    if keys == default_keys(command) {
        settings.remove(command.id);
    } else {
        let keys = keys.iter().map(Shortcut::to_string).collect();
        settings.insert(command.id.to_owned(), keys);
    }
}

/// 押されたキーから機能を引く表。
pub struct Keymap {
    actions: HashMap<Shortcut, Action>,
    /// 機能ごとの、メニューに出すキー。
    labels: Vec<(Action, String)>,
}

impl Keymap {
    pub fn new(settings: &KeySettings) -> Self {
        let mut actions = HashMap::new();
        let mut labels = Vec::new();
        // 直した割り当てを、既定より優先する（あとの版で既定のキーが増えて、重なることがある）。
        for customized in [false, true] {
            for c in COMMANDS {
                if settings.contains_key(c.id) != customized {
                    continue;
                }
                let keys = keys_of(settings, c);
                if let Some(first) = keys.first() {
                    labels.push((c.action, first.label()));
                }
                actions.extend(keys.into_iter().map(|k| (k, c.action)));
            }
        }
        Self { actions, labels }
    }

    pub fn action(&self, shortcut: Shortcut) -> Option<Action> {
        self.actions.get(&shortcut).copied()
    }

    /// メニューやボタンの説明に出すキー。無ければ空。
    pub fn label(&self, action: Action) -> &str {
        let found = self.labels.iter().find(|(a, _)| *a == action);
        found.map_or("", |(_, label)| label)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn key(text: &str) -> Shortcut {
        Shortcut::parse(text).unwrap()
    }

    #[test]
    fn defaults_are_valid_and_do_not_overlap() {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        for c in COMMANDS {
            assert!(ids.insert(c.id), "{}", c.id);
            for k in default_keys(c) {
                assert!(keys.insert(k), "{} {k}", c.id);
                assert_eq!(key(&k.to_string()), k);
            }
        }
    }

    #[test]
    fn numpad_digits_differ_from_the_row() {
        let map = Keymap::new(&KeySettings::new());
        assert_eq!(map.action(key("Num7")), Some(Action::ScrollTo(0, 0)));
        assert_eq!(map.action(key("Num3")), Some(Action::ScrollTo(2, 2)));
        assert_eq!(map.action(key("Num.")), Some(Action::Prev));
        assert_eq!(map.action(key("7")), None);
        assert_eq!(map.action(key("Period")), Some(Action::AnimNextFrame));
    }

    #[test]
    fn modifiers_must_match_except_shift_on_symbols() {
        let map = Keymap::new(&KeySettings::new());
        assert_eq!(map.action(key("Shift+Plus")), Some(Action::ZoomIn));
        assert_eq!(map.action(key("Alt+Space")), None);
        assert_eq!(map.action(key("Ctrl+Shift+M")), Some(Action::ToggleMenuBar));
    }

    /// 元に戻せない直接の削除は、Shift+Delete だけに割り当てる。
    #[test]
    fn only_shift_delete_deletes_forever() {
        let map = Keymap::new(&KeySettings::new());
        assert_eq!(map.action(key("Delete")), Some(Action::DeleteFile));
        assert_eq!(map.action(key("Shift+Delete")), Some(Action::DeleteForever));
        assert_eq!(
            map.actions
                .values()
                .filter(|a| **a == Action::DeleteForever)
                .count(),
            1
        );
        // 切り取りとは取り違えない。
        assert_eq!(map.action(key("Ctrl+X")), Some(Action::Cut));
        for k in ["Ctrl+Insert", "Shift+Insert"] {
            assert_eq!(map.action(key(k)), None, "{k}");
        }
    }

    #[test]
    fn changed_keys_win_and_defaults_are_not_stored() {
        let mut s = KeySettings::new();
        let by_id = |id| crate::command::by_id(id).unwrap();
        let (reload, jump) = (by_id("reload"), by_id("jump"));
        set_keys(&mut s, reload, &[key("J"), key("Ctrl+Num5")]);
        let map = Keymap::new(&s);
        assert_eq!(map.action(key("J")), Some(Action::Reload));
        assert_eq!(map.action(key("Shift+R")), None);
        assert_eq!(map.label(Action::Reload), "J");
        assert_eq!(keys_of(&s, reload).len(), 2);
        set_keys(&mut s, jump, &[]);
        assert_eq!(Keymap::new(&s).label(Action::ShowJump), "");
        set_keys(&mut s, reload, &default_keys(reload));
        assert!(!s.contains_key("reload"));
    }
}
