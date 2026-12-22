//! Optional user-message timeline. Never return text, message IDs or paths.
use super::{ReadProblem, Scan};
use chrono::{DateTime, Local, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::LazyLock,
};

// Large tool results and repeated compacted history can contain strings that
// look like prompts. Only skip a known non-prompt envelope at the root.
static CODEX_NON_PROMPT: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(
        r#"(?x) ^\s*\{\s* (?:"timestamp"\s*:\s*"[^"\\]{1,64}"\s*,\s*)?
            "type"\s*:\s* (?:
                "(?:response_item|compacted|turn_context|token_usage_record)"
                | "event_msg"\s*,\s*"payload"\s*:\s*\{\s*"type"\s*:\s*
                    "(?:item_completed|agent_message|exec_command_end|token_count)"
            )"#,
    )
    .unwrap()
});
const FIRST_PASS: usize = 2 * 1024 * 1024;
// A user turn with several embedded images can exceed 40 MiB. Keep a
// per-line ceiling and deserialize only the fields used by the timeline.
const MAX_STORY_ROW: usize = 64 * 1024 * 1024;

#[derive(Default, Serialize)]
pub(crate) struct Moments {
    night: Option<Night>,
    longest: Option<Thread>,
}
#[derive(Serialize)]
struct Night {
    source: &'static str,
    time: String,
    date: String,
}
#[derive(Serialize)]
struct Thread {
    source: &'static str,
    messages: usize,
}

#[derive(Deserialize)]
struct CodexEvent {
    r#type: String,
    timestamp: Option<String>,
    payload: CodexPayload,
}

#[derive(Deserialize)]
struct CodexPayload {
    r#type: Option<String>,
    source: Option<Value>,
    forked_from_id: Option<serde::de::IgnoredAny>,
    forked_from_thread_id: Option<serde::de::IgnoredAny>,
    forked_from: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeEvent {
    r#type: String,
    timestamp: String,
    is_sidechain: Option<bool>,
    is_meta: Option<bool>,
    message: ClaudeMessage,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    role: String,
    #[serde(deserialize_with = "has_prompt")]
    content: bool,
}

// Inspect just the block types, skipping tool results and image data without
// copying each base64 attachment into a second, owned JSON tree.
fn has_prompt<'de, D: serde::Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    struct Block {
        r#type: Option<String>,
    }
    struct Content;
    impl<'de> serde::de::Visitor<'de> for Content {
        type Value = bool;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a message string or content blocks")
        }

        fn visit_str<E>(self, text: &str) -> Result<bool, E> {
            Ok(!text.trim().is_empty())
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<bool, A::Error> {
            let (mut text, mut tool) = (false, false);
            while let Some(block) = seq.next_element::<Block>()? {
                text |= block.r#type.as_deref() == Some("text");
                tool |= block.r#type.as_deref() == Some("tool_result");
            }
            Ok(text && !tool)
        }
    }
    de.deserialize_any(Content)
}

impl Scan {
    pub fn read_moments(&mut self, source: &'static str, path: &Path) -> Result<(), String> {
        if source == "claude"
            && path
                .components()
                .any(|part| part.as_os_str() == "subagents")
        {
            return Ok(());
        }
        let Ok(file) = File::open(path) else {
            self.note_issue(source, ReadProblem::StoryFile);
            return Ok(());
        };
        let compressed = crate::codex_quota::is_zstd_rollout_file(path)
            || (source == "dsh" && path.extension().is_some_and(|ext| ext == "zstd"));
        let reader: Box<dyn Read> = if compressed {
            let Ok(decoder) = zstd::stream::read::Decoder::new(file) else {
                self.note_issue(source, ReadProblem::StoryFile);
                return Ok(());
            };
            Box::new(decoder)
        } else {
            Box::new(file)
        };
        self.count_messages(source, BufReader::with_capacity(64 * 1024, reader))
    }

    fn count_messages(
        &mut self,
        source: &'static str,
        mut reader: impl BufRead,
    ) -> Result<(), String> {
        let mut messages = 0;
        let mut night: Option<Night> = None;
        let mut seed_length = 0;
        let mut awaiting_seed = false;
        let mut buf = Vec::new();
        loop {
            self.check()?;
            buf.clear();
            // Only grow beyond the first buffer for potential user events.
            let Ok(n) = (&mut reader)
                .take(FIRST_PASS as u64)
                .read_until(b'\n', &mut buf)
            else {
                self.note_issue(source, ReadProblem::StoryFile);
                break;
            };
            if n == 0 {
                break;
            }
            let more = n == FIRST_PASS && !buf.ends_with(b"\n");
            if source == "codex" && CODEX_NON_PROMPT.is_match(&buf) {
                if more && reader.skip_until(b'\n').is_err() {
                    self.note_issue(source, ReadProblem::StoryFile);
                    break;
                }
                continue;
            }
            if more
                && (&mut reader)
                    .take((MAX_STORY_ROW - FIRST_PASS + 1) as u64)
                    .read_until(b'\n', &mut buf)
                    .is_err()
            {
                self.note_issue(source, ReadProblem::StoryFile);
                break;
            }
            if buf.len() > MAX_STORY_ROW && !buf.ends_with(b"\n") {
                self.note_issue(source, ReadProblem::StoryLine);
                if reader.skip_until(b'\n').is_err() {
                    self.note_issue(source, ReadProblem::StoryFile);
                    break;
                }
                continue;
            }
            if source == "dsh" {
                if let Some(kind) = buf.strip_prefix(br#"{"type":""#) {
                    if !kind.starts_with(b"user/message")
                        && !kind.starts_with(b"session\"")
                        && !kind.starts_with(b"session/end-seed")
                        && !kind.starts_with(b"subagent/descriptor")
                    {
                        continue;
                    }
                }
            } else if !buf.windows(4).any(|s| s == b"user" || s == b"sess") {
                continue;
            }

            // Forks can replay inherited history. A task assigned by a parent
            // agent isn't evidence the user was awake at that time.
            let local = if source == "dsh" {
                let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
                    continue;
                };
                if v["type"] == "subagent/descriptor"
                    || (v["type"] == "session"
                        && (v["origin"] == "subagent"
                            || v["delegationDepth"].as_u64().unwrap_or(0) > 0))
                {
                    return Ok(());
                }
                // A user fork has a parent too. Legacy headers give the length
                // of the copied prefix. Newer logs delimit it with a marker,
                // and a nested fork may carry several inherited markers.
                if v["type"] == "session" {
                    let length = v["seedLength"].as_u64();
                    seed_length = length.unwrap_or(0);
                    awaiting_seed = length.is_none() && v["isSeeded"] == true;
                }
                if v["type"] == "session/end-seed" && v["data"]["inherited"] == true {
                    awaiting_seed = false;
                    messages = 0;
                    night = None;
                }
                // Plugin notifications and agent reports can use the user role.
                if awaiting_seed
                    || v["seq"].as_u64().unwrap_or(0) < seed_length
                    || v["type"] != "user/message"
                    || v["data"]["role"] != "user"
                    || v["data"]["source"]["kind"] != "user"
                {
                    continue;
                }
                v["time"]
                    .as_i64()
                    .and_then(DateTime::from_timestamp_millis)
                    .map(|ts| ts.with_timezone(&Local))
            } else {
                let timestamp = if source == "codex" {
                    let Ok(event) = serde_json::from_slice::<CodexEvent>(&buf) else {
                        continue;
                    };
                    let meta = event.payload;
                    if event.r#type == "session_meta"
                        && (meta
                            .source
                            .as_ref()
                            .is_some_and(|s| !s["subagent"].is_null() || s == "subagent")
                            || meta.forked_from_id.is_some()
                            || meta.forked_from_thread_id.is_some()
                            || meta.forked_from.is_some())
                    {
                        return Ok(());
                    }
                    if event.r#type != "event_msg" || meta.r#type.as_deref() != Some("user_message")
                    {
                        continue;
                    }
                    event.timestamp
                } else {
                    let Ok(event) = serde_json::from_slice::<ClaudeEvent>(&buf) else {
                        continue;
                    };
                    if event.r#type != "user"
                        || event.message.role != "user"
                        || !event.message.content
                        || event.is_sidechain == Some(true)
                        || event.is_meta == Some(true)
                    {
                        continue;
                    }
                    Some(event.timestamp)
                };
                timestamp
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|ts| ts.with_timezone(&Local))
            };
            let Some(local) = local else {
                continue;
            };
            if !(self.start..=self.end).contains(&local.date_naive()) {
                continue;
            }
            messages += 1;
            if local.hour() < 5 {
                let time = local.format("%H:%M").to_string();
                if night.as_ref().is_none_or(|n| time > n.time) {
                    night = Some(Night {
                        source,
                        time,
                        date: local.format("%m/%d").to_string(),
                    });
                }
            }
        }
        if let Some(candidate) = night {
            if self
                .moments
                .night
                .as_ref()
                .is_none_or(|n| candidate.time > n.time)
            {
                self.moments.night = Some(candidate);
            }
        }
        if messages > 0
            && self
                .moments
                .longest
                .as_ref()
                .is_none_or(|t| messages > t.messages)
        {
            self.moments.longest = Some(Thread { source, messages });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn large_codex_events_preserve_real_prompts_and_ignore_nested_tool_text() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut scan = Scan::new(2026, today, true, Default::default()).unwrap();
        let blob = "a".repeat(FIRST_PASS);
        let data = format!(
            r#"{{"timestamp":"2026-06-12T12:00:00Z","type":"response_item","payload":{{"type":"user_message","data":"{blob}"}}}}
{{"timestamp":"2026-06-12T12:00:01Z","type":"event_msg","payload":{{"type":"user_message","images":["{blob}"]}}}}
"#
        );
        scan.count_messages("codex", data.as_bytes()).unwrap();
        assert_eq!(scan.moments.longest.unwrap().messages, 1);
        assert!(scan.read_issues.is_empty());
    }

    #[test]
    fn claude_content_blocks_ignore_images_and_exclude_tool_results() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut scan = Scan::new(2026, today, true, Default::default()).unwrap();
        let blob = "x".repeat(FIRST_PASS);
        let data = format!(
            r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"text"}},{{"type":"image","data":"{blob}"}}]}},"timestamp":"2026-06-12T12:00:00Z"}}
{{"type":"user","message":{{"role":"user","content":[{{"type":"text"}},{{"type":"tool_result"}}]}},"timestamp":"2026-06-12T12:00:01Z"}}
"#
        );
        scan.count_messages("claude", data.as_bytes()).unwrap();
        assert_eq!(scan.moments.longest.unwrap().messages, 1);
        assert!(scan.read_issues.is_empty());
    }

    #[test]
    fn story_limit_is_reported_separately_from_unreadable_usage() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut scan = Scan::new(2026, today, true, Default::default()).unwrap();
        let data = std::io::repeat(b'a').take(MAX_STORY_ROW as u64 + 2).chain(
            &br#"
{"timestamp":"2026-06-12T12:00:00Z","type":"user","message":{"role":"user","content":"hi"}}
"#[..],
        );
        scan.count_messages("claude", BufReader::new(data)).unwrap();
        let report = scan.finish();
        assert_eq!(report.moments.longest.unwrap().messages, 1);
        assert!(!report.incomplete);
        assert_eq!(report.read_issues.len(), 1);
        assert!(matches!(report.read_issues[0].kind, ReadProblem::StoryLine));
        let mut scan = Scan::new(2026, today, false, Default::default()).unwrap();
        scan.note_issue("codex", ReadProblem::UsageFile);
        scan.note_issue("codex", ReadProblem::UsageFile);
        let report = scan.finish();
        assert!(report.incomplete);
        assert_eq!(report.read_issues[0].count, 2);
    }
}
