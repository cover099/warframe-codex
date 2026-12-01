//! Incremental EE.log parser for incoming in-game whisper (direct message) chat tabs.
//!
//! Warframe does not write chat message contents to `EE.log`, but it logs every newly opened chat
//! tab with `ChatRedux::AddTab: Adding tab with channel name: <channel> to index <n>`. Direct
//! whisper tabs start with `F` followed by the sender's username (optionally suffixed by a
//! crossplay platform glyph encoded as a non-ASCII UTF-8 character).

const TAB_MARKER: &str = "ChatRedux::AddTab: Adding tab with channel name: ";
const INDEX_MARKER: &str = " to index";

#[derive(Default)]
pub struct ChatLogMachine {
    pending: Vec<u8>,
}

impl ChatLogMachine {
    /// Reset any buffered partial line (e.g. when the game exits or `EE.log` rotates).
    pub fn reset(&mut self) {
        self.pending.clear();
    }

    /// Feed incremental `EE.log` bytes and return any newly opened whisper sender names.
    pub fn observe_bytes(&mut self, bytes: &[u8]) -> Vec<String> {
        if bytes.is_empty() {
            return Vec::new();
        }
        self.pending.extend_from_slice(bytes);
        let Some(last_newline) = self.pending.iter().rposition(|&b| b == b'\n') else {
            return Vec::new();
        };
        let complete = self.pending[..=last_newline].to_vec();
        self.pending.drain(..=last_newline);

        let text = String::from_utf8_lossy(&complete);
        let mut whispers = Vec::new();
        for line in text.lines() {
            if let Some(player) = parse_whisper_line(line)
                && !whispers.contains(&player)
            {
                whispers.push(player);
            }
        }
        whispers
    }
}

/// Extract the sender name from a single `EE.log` line if it opens a direct whisper (`F...`) tab.
pub fn parse_whisper_line(line: &str) -> Option<String> {
    let start = line.find(TAB_MARKER)? + TAB_MARKER.len();
    let rest = line.get(start..)?;
    let end = rest.find(INDEX_MARKER)?;
    let channel = rest.get(..end)?.trim();
    let mut name = channel.strip_prefix('F')?.to_owned();
    // Crossplay handles append a trailing private-use platform glyph (multi-byte UTF-8).
    while name.chars().last().is_some_and(|ch| ch.len_utf8() > 1) {
        name.pop();
    }
    let trimmed = name.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pc_and_crossplay_whisper_tabs_only() {
        let log = concat!(
            "17.920 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: C59a875316b02fd4c38606b8b to index 1\r\n",
            "17.921 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: A66f8d18f761547dc870d9f0c to index 2\r\n",
            "17.921 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: G_EN_EU to index 3\r\n",
            "17.922 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: T_EN_EU to index 6\r\n",
            "82.100 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: FTennogen42 to index 7\r\n",
            "95.420 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: FCrossplayTenno\u{E000} to index 8\r\n",
        );
        let mut machine = ChatLogMachine::default();
        let found = machine.observe_bytes(log.as_bytes());
        assert_eq!(found, vec!["Tennogen42", "CrossplayTenno"]);
    }

    #[test]
    fn handles_split_chunks_across_reads() {
        let mut machine = ChatLogMachine::default();
        let part1 =
            b"101.0 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel ";
        let part2 = b"name: FSplitPlayer to index 9\r\n";
        assert!(machine.observe_bytes(part1).is_empty());
        assert_eq!(machine.observe_bytes(part2), vec!["SplitPlayer"]);
    }

    #[test]
    fn ignores_empty_f_channel_and_resets_cleanly() {
        let mut machine = ChatLogMachine::default();
        assert!(
            machine
                .observe_bytes(
                    b"10.0 Script [Info]: ChatRedux::AddTab: Adding tab with channel name: F\xEE\x80\x80 to index 7\n"
                )
                .is_empty()
        );
        assert!(
            machine
                .observe_bytes(b"partial line without newline")
                .is_empty()
        );
        machine.reset();
        assert!(machine.observe_bytes(b"still not a match\n").is_empty());
    }
}
