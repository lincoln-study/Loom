use std::collections::VecDeque;

const LEFT: &str = "key left by the page ";
const SHORTCUTS: &str = "0123456789DEFGHJKLMNOPQRSTW";
const SHIFT: u32 = 1;
const CONTROL: u32 = 2;
const CONTROL_OR_ALT: u32 = 6;
const MAX_PENDING: usize = 64;

struct Press {
    key: u32,
    modifiers: u32,
    ticket: Option<String>,
}

#[derive(Default)]
pub struct PageKeys {
    pending: VecDeque<Press>,
    channel: Option<String>,
    reset: u64,
    waiting: bool,
}

pub fn script(channel: &str) -> String {
    format!(
        r#"(() => {{
    const channel = {channel};
    if (!channel) return;
    const send = channel.postMessage.bind(channel), later = setTimeout;
    const frame = Math.random().toString(36).slice(2);
    let next = 0;
    addEventListener("keydown", event => {{
        if (!event.isTrusted || !event.ctrlKey || event.altKey || !"{SHORTCUTS}".includes(String.fromCodePoint(event.keyCode))) return;
        const ticket = frame + "." + ++next;
        send("{LEFT}down " + event.keyCode + " " + Number(event.shiftKey) + " " + ticket);
        later(() => send("{LEFT}" + (event.defaultPrevented ? "kept " : "offer ") + ticket));
    }}, true);
}})();"#
    )
}

fn shortcut(key: u32) -> Option<String> {
    SHORTCUTS.chars().find(|name| u32::from(*name) == key).map(|name| name.to_ascii_lowercase().to_string())
}

#[cfg(any(target_os = "windows", test))]
pub fn name(key: u32) -> Option<String> {
    if key == 27 { Some("escape".into()) } else { shortcut(key) }
}

impl PageKeys {
    pub fn new(channel: String) -> Self {
        Self { channel: Some(channel), ..Self::default() }
    }

    pub fn clear(&mut self) -> Option<String> {
        let in_flight = self.pending.iter().any(|press| press.ticket.is_none());
        self.pending.clear();
        let channel = self.channel.as_ref()?;
        if !self.waiting && !in_flight {
            return None;
        }
        self.reset += 1;
        self.waiting = true;
        Some(format!("({channel}).postMessage('{LEFT}reset {}')", self.reset))
    }

    pub fn asks_first(&mut self, name: &str, modifiers: u32) -> bool {
        if modifiers & CONTROL_OR_ALT == CONTROL && let [key @ (b'a'..=b'z' | b'0'..=b'9')] = name.as_bytes() {
            let key = key.to_ascii_uppercase();
            if SHORTCUTS.as_bytes().contains(&key) {
                if self.pending.len() == MAX_PENDING {
                    self.pending.pop_front();
                }
                self.pending.push_back(Press { key: key.into(), modifiers, ticket: None });
            }
        }
        modifiers & CONTROL_OR_ALT == 0 && name == "escape"
    }

    pub fn left(&mut self, message: &str) -> Option<Option<(String, u32)>> {
        Some(self.decision(message.strip_prefix(LEFT)?))
    }

    fn decision(&mut self, message: &str) -> Option<(String, u32)> {
        if let Some(reset) = message.strip_prefix("reset ") {
            if reset.parse::<u64>().ok()? == self.reset {
                self.waiting = false;
            }
            return None;
        }
        if self.waiting {
            return None;
        }
        if let Some(down) = message.strip_prefix("down ") {
            let (key, rest) = down.split_once(' ')?;
            let (shift, ticket) = rest.split_once(' ')?;
            let key = key.parse::<u32>().ok()?;
            let shift = shift.parse::<u32>().ok()?;
            if ticket.is_empty() || ticket.len() > 64 || self.pending.iter().any(|press| press.ticket.as_deref() == Some(ticket)) {
                return None;
            }
            let press = self.pending.iter_mut().find(|p| p.key == key && p.modifiers & SHIFT == shift && p.ticket.is_none())?;
            press.ticket = Some(ticket.to_owned());
            return None;
        }
        let index = if let Some((action @ ("offer" | "kept"), ticket)) = message.split_once(' ') {
            let index = self.pending.iter().position(|press| press.ticket.as_deref() == Some(ticket))?;
            if action == "kept" {
                self.pending.remove(index);
                return None;
            }
            index
        } else {
            let key = message.parse::<u32>().ok()?;
            self.pending.iter().position(|press| press.key == key && press.ticket.is_none())?
        };
        let press = self.pending.remove(index)?;
        Some((shortcut(press.key)?, press.modifiers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_leaves_only_a_key_that_was_pressed_and_only_once() {
        let mut keys = PageKeys::default();
        let left = "key left by the page 71";
        assert_eq!(keys.left(left), Some(None));
        assert!(!keys.asks_first("g", 51));
        assert_eq!([keys.left(left), keys.left(left)], [Some(Some(("g".into(), 51))), Some(None)]);
        assert_eq!(keys.left("71"), None);
        assert_eq!(keys.left("key left by the page x"), Some(None));
    }

    #[test]
    fn only_escape_alone_is_offered_before_the_page() {
        let mut keys = PageKeys::default();
        assert!(keys.asks_first("escape", 33));
        for (name, modifiers) in [("escape", 18), ("escape", 4), ("tab", 0), ("f", 0)] {
            assert!(!keys.asks_first(name, modifiers), "{name}");
        }
        assert_eq!([27, 70, 48, 65, 116].map(name), [Some("escape".into()), Some("f".into()), Some("0".into()), None, None]);
    }

    #[test]
    fn find_previous_then_next_before_either_reply() {
        let mut keys = PageKeys::default();
        assert!(!keys.asks_first("g", 19));
        assert!(!keys.asks_first("g", 18));
        let reply = "key left by the page 71";
        assert_eq!([keys.left(reply), keys.left(reply)], [Some(Some(("g".into(), 19))), Some(Some(("g".into(), 18)))]);
        assert_eq!(keys.left(reply), Some(None));
    }

    #[test]
    fn find_keeps_the_modifiers_of_each_press_when_the_page_answers_later() {
        for (first, second, outcomes, expected) in [
            (19, 18, ["offer a.1", "offer a.2"], vec![19, 18]),
            (19, 18, ["offer a.2", "offer a.1"], vec![18, 19]),
            (19, 18, ["kept a.2", "offer a.1"], vec![19]),
            (19, 18, ["kept a.1", "offer a.2"], vec![18]),
            (19, 18, ["offer a.1", "kept a.2"], vec![19]),
            (18, 50, ["offer a.1", "offer a.2"], vec![18, 50]),
            (18, 50, ["offer a.2", "offer a.2"], vec![50]),
        ] {
            let mut keys = PageKeys::default();
            let key = name(71).unwrap();
            assert!(!keys.asks_first(&key, first));
            assert!(!keys.asks_first(&key, second));
            for (ticket, mask) in [(1, first), (2, second)] {
                assert_eq!(keys.left(&format!("key left by the page down 71 {} a.{ticket}", mask & 1)), Some(None));
            }
            let heard: Vec<_> = outcomes.into_iter().filter_map(|reply| keys.left(&format!("key left by the page {reply}")).unwrap()).collect();
            assert_eq!(heard, expected.into_iter().map(|mask| (key.clone(), mask)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_find_reply_after_focus_loss_cannot_take_the_next_press() {
        let mut keys = PageKeys::default();
        assert!(!keys.asks_first("g", 19));
        assert_eq!(keys.left("key left by the page down 71 1 a.1"), Some(None));
        assert_eq!(keys.clear(), None);
        assert!(!keys.asks_first("g", 18));
        assert_eq!(keys.left("key left by the page offer a.1"), Some(None));
        assert_eq!(keys.left("key left by the page down 71 0 b.1"), Some(None));
        assert_eq!(keys.left("key left by the page offer b.1"), Some(Some(("g".into(), 18))));
    }

    #[test]
    fn rapid_refocus_separates_identical_presses_even_in_one_clock_tick() {
        let mut keys = PageKeys::new("channel".into());
        keys.asks_first("g", 18);
        assert_eq!(keys.clear().as_deref(), Some("(channel).postMessage('key left by the page reset 1')"));
        keys.asks_first("g", 18);
        for message in ["down 71 0 f.1", "offer f.1", "reset 1", "down 71 0 f.2", "offer f.1"] {
            assert_eq!(keys.left(&format!("{LEFT}{message}")), Some(None));
        }
        assert_eq!(keys.left("key left by the page offer f.2"), Some(Some(("g".into(), 18))));
    }

    #[test]
    fn a_previous_reset_cannot_admit_an_old_capture_after_a_second_focus_change() {
        let mut keys = PageKeys::new("channel".into());
        keys.asks_first("g", 18);
        assert!(keys.clear().is_some());
        keys.asks_first("g", 18);
        assert!(keys.clear().is_some());
        keys.asks_first("g", 18);
        for message in ["reset 1", "down 71 0 a.1", "offer a.1", "reset 2", "down 71 0 b.1", "kept b.1"] {
            assert_eq!(keys.left(&format!("{LEFT}{message}")), Some(None));
        }
        assert!(keys.pending.is_empty());
    }
}
