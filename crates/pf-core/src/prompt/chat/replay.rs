//! The replay (#77, FR-PRM-60, R145): when a fresh backend session sends its first turn on a
//! thread that already has turns, the user message starts (after the host note) with an
//! `[Earlier in this chat]` block: the earlier turns' text, oldest first, no images and no
//! context blocks, capped at [`REPLAY_CAP_CHARS`] by dropping the oldest turns first.

use super::thread::{Role, Turn, TurnState};

/// FR-PRM-60: the whole block, markers included, is at most this many chars.
pub const REPLAY_CAP_CHARS: usize = 24_000;
pub const REPLAY_OPEN: &str = "[Earlier in this chat]";
pub const REPLAY_CLOSE: &str = "[/Earlier in this chat]";

/// One earlier turn as a `User:` / `Assistant:` line, or `None` when it is left out: a reply
/// that failed (or never started) with no text. A reply that was stopped (canceled, or
/// interrupted by a quit) is marked `(stopped)`.
fn message(t: &Turn) -> Option<String> {
    let text = t.text.trim();
    match t.role {
        Role::User => (!text.is_empty()).then(|| format!("User: {text}")),
        Role::Assistant => {
            let stopped = matches!(t.state, TurnState::Canceled | TurnState::Interrupted);
            match (text.is_empty(), stopped) {
                (true, true) => Some("Assistant: (stopped)".into()),
                (true, false) => None,
                (false, true) => Some(format!("Assistant: {text} (stopped)")),
                (false, false) => Some(format!("Assistant: {text}")),
            }
        }
    }
}

fn left_out(n: usize) -> String {
    format!(
        "({n} earlier message{} left out)",
        if n == 1 { "" } else { "s" }
    )
}

/// The block for `earlier` (the thread's turns before the one being sent), or `None` when no
/// turn has text to replay. The newest messages that fit in [`REPLAY_CAP_CHARS`] are kept and
/// the others counted; a newest message that alone is over the cap is counted too.
pub fn block(earlier: &[Turn]) -> Option<String> {
    let messages: Vec<String> = earlier.iter().filter_map(message).collect();
    if messages.is_empty() {
        return None;
    }
    let n = messages.len();
    let chars = |s: &str| s.chars().count();
    // The markers and their line breaks.
    let frame = chars(REPLAY_OPEN) + 1 + chars(REPLAY_CLOSE);
    // `kept[k]`: the chars of the newest `k` messages, one line break each.
    let mut kept = vec![0usize; n + 1];
    for k in 1..=n {
        kept[k] = kept[k - 1] + chars(&messages[n - k]) + 1;
    }
    let size = |k: usize| {
        let dropped = n - k;
        frame
            + kept[k]
            + if dropped > 0 {
                chars(&left_out(dropped)) + 1
            } else {
                0
            }
    };
    let k = (0..=n)
        .rev()
        .find(|&k| size(k) <= REPLAY_CAP_CHARS)
        .unwrap_or(0);
    let mut out = String::from(REPLAY_OPEN);
    out.push('\n');
    if k < n {
        out.push_str(&left_out(n - k));
        out.push('\n');
    }
    for m in &messages[n - k..] {
        out.push_str(m);
        out.push('\n');
    }
    out.push_str(REPLAY_CLOSE);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Extra;
    use crate::prompt::context::ChatHost;
    use crate::time::Timestamp;
    use ulid::Ulid;

    fn turn(role: Role, state: TurnState, text: &str) -> Turn {
        Turn {
            id: Ulid::nil(),
            at: Timestamp(0),
            role,
            host: ChatHost::Rgn,
            text: text.into(),
            state,
            error: None,
            context: None,
            proposals: Vec::new(),
            usage: None,
            fresh_session: false,
            extra: Extra::new(),
        }
    }

    fn user(text: &str) -> Turn {
        turn(Role::User, TurnState::Done, text)
    }

    fn reply(state: TurnState, text: &str) -> Turn {
        turn(Role::Assistant, state, text)
    }

    #[test]
    fn fr_prm_60_the_block_holds_the_earlier_texts_oldest_first() {
        let turns = [
            user("a flooded crypt"),
            reply(TurnState::Done, "Try:\n```prompt\nwet stones\n```"),
            user("darker"),
            reply(TurnState::Failed, ""),
            user("again"),
            reply(TurnState::Canceled, "half a rep"),
            user("once more"),
            reply(TurnState::Canceled, ""),
        ];
        assert_eq!(
            block(&turns).unwrap(),
            "[Earlier in this chat]\n\
             User: a flooded crypt\n\
             Assistant: Try:\n```prompt\nwet stones\n```\n\
             User: darker\n\
             User: again\n\
             Assistant: half a rep (stopped)\n\
             User: once more\n\
             Assistant: (stopped)\n\
             [/Earlier in this chat]"
        );
        assert_eq!(block(&[]), None);
        assert_eq!(block(&[reply(TurnState::Failed, "  ")]), None);
    }

    #[test]
    fn fr_prm_60_the_cap_drops_the_oldest_messages_and_counts_them() {
        // 10 messages of 3000 chars ("User: " + 2994): 7 fit with the frame and the count.
        let turns: Vec<Turn> = (0..10)
            .map(|i| user(&format!("{i}{}", "x".repeat(2993))))
            .collect();
        let b = block(&turns).unwrap();
        assert!(b.chars().count() <= REPLAY_CAP_CHARS);
        assert!(b.starts_with("[Earlier in this chat]\n(3 earlier messages left out)\nUser: 3x"));
        assert!(b.ends_with("x\n[/Earlier in this chat]"));
        assert_eq!(b.matches("User: ").count(), 7);

        // Exactly at the cap: nothing dropped.
        let frame = REPLAY_OPEN.len() + 1 + REPLAY_CLOSE.len();
        let fits = user(&"y".repeat(REPLAY_CAP_CHARS - frame - 1 - "User: ".len()));
        let b = block(std::slice::from_ref(&fits)).unwrap();
        assert_eq!(b.chars().count(), REPLAY_CAP_CHARS);
        assert!(!b.contains("left out"));

        // One char over: the only message is counted, not cut.
        let over = user(&"y".repeat(REPLAY_CAP_CHARS - frame - "User: ".len()));
        assert_eq!(
            block(&[over]).unwrap(),
            "[Earlier in this chat]\n(1 earlier message left out)\n[/Earlier in this chat]"
        );
        // Chars, not bytes: 4-byte letters still fit by count.
        let wide = user(&"😀".repeat(REPLAY_CAP_CHARS - frame - 1 - "User: ".len()));
        assert!(!block(&[wide]).unwrap().contains("left out"));
    }
}
