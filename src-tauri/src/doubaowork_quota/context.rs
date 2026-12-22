//! Walk V8 structured clones, carrying only allowlisted metadata from parent
//! objects. An assistant message can be rewritten hundreds of times and span
//! several distinct context compositions. Count each composition once.
use crate::desktop_usage::{digest, Record};
use crate::token_usage::TokenTotals;
use std::collections::{HashMap, HashSet};
use v8_valueserializer::{Heap, HeapReference, HeapValue, PropertyKey, Value, ValueDeserializer};

fn scalar(value: &Value) -> Option<String> {
    let s = match value {
        Value::String(v) => v.to_string().into_owned(),
        Value::U32(v) => v.to_string(),
        Value::I32(v) => v.to_string(),
        Value::BigInt(v) => v.to_string(),
        Value::Double(v) if v.is_finite() => v.to_string(),
        _ => return None,
    };
    (!s.trim().is_empty() && s.len() <= 256).then_some(s)
}

fn timestamp(value: &Value) -> Option<i64> {
    let raw = scalar(value)?.parse::<f64>().ok()?;
    let ms = (if raw > 1e14 {
        raw / 1000.0
    } else if raw < 1e11 {
        raw * 1000.0
    } else {
        raw
    }) as i64;
    (1_672_531_200_000..=chrono::Utc::now().timestamp_millis() + 86_400_000)
        .contains(&ms)
        .then_some(ms)
}

fn field<'a, T>(
    fields: &'a [(PropertyKey, Value)],
    keys: &[&str],
    accept: impl Fn(&'a Value) -> Option<T>,
) -> Option<T> {
    keys.iter().find_map(|&key| {
        fields.iter().find_map(|(k, v)| {
            if matches!(k, PropertyKey::String(s) if s.to_string() == key) {
                accept(v)
            } else {
                None
            }
        })
    })
}

fn usage(value: &Value, heap: &Heap) -> Option<(u64, [u64; 4])> {
    let json;
    let fields = match value {
        Value::String(v) => {
            let s = v.to_string();
            if s.len() > 16384 {
                return None;
            }
            json = serde_json::from_str::<serde_json::Value>(&s).ok()?;
            json.as_object()?
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string()),
                    )
                })
                .collect::<HashMap<_, _>>()
        }
        Value::HeapReference(r) => {
            let HeapValue::Object(obj) = r.open(heap) else {
                return None;
            };
            obj.properties
                .iter()
                .filter_map(|(k, v)| {
                    let PropertyKey::String(k) = k else {
                        return None;
                    };
                    Some((k.to_string().into_owned(), scalar(v)?))
                })
                .collect()
        }
        _ => return None,
    };
    let mut parts = [0; 4];
    for (i, key) in ["system_prompt", "messages", "skills", "tools"]
        .iter()
        .enumerate()
    {
        if let Some(raw) = fields.get(*key) {
            parts[i] = raw.parse::<u64>().ok()?;
            if parts[i] > 1_000_000_000 {
                return None;
            }
        }
    }
    // total_window_size is the maximum capacity, never current usage.
    let input = match ["input_tokens", "used_tokens", "total_tokens"]
        .iter()
        .find_map(|k| fields.get(*k))
    {
        Some(n) => n.parse().ok()?,
        None => parts.iter().sum(),
    };
    (1..=1_000_000_000)
        .contains(&input)
        .then_some((input, parts))
}

#[derive(Clone, Copy, Default)]
struct Context<'a> {
    created: Option<i64>,
    updated: Option<i64>,
    in_messages: bool,
    message_key: Option<&'a PropertyKey>,
    session: Option<&'a Value>,
    message: Option<&'a Value>,
    model: Option<&'a Value>,
}

pub fn decode(data: &[u8], rows: &mut HashMap<String, Record>) {
    if !data.windows(20).any(|w| w == b"context_window_usage") {
        return;
    }
    let Ok((root, heap)) = ValueDeserializer::default().read(data) else {
        return;
    };
    let mut visited = HashSet::<HeapReference>::new();
    let mut pending = vec![(&root, Context::default())];
    while let Some((value, mut ctx)) = pending.pop() {
        let Value::HeapReference(r) = value else {
            continue;
        };
        if !visited.insert(*r) {
            continue;
        }
        let props = match r.open(&heap) {
            HeapValue::Object(o) => &o.properties,
            HeapValue::DenseArray(a) => {
                pending.extend(a.elements.iter().flatten().map(|v| (v, ctx)));
                &a.properties
            }
            HeapValue::SparseArray(a) => &a.properties,
            HeapValue::Map(m) => {
                pending.extend(m.entries.iter().map(|(_, v)| (v, ctx)));
                continue;
            }
            HeapValue::Set(s) => {
                pending.extend(s.values.iter().map(|v| (v, ctx)));
                continue;
            }
            _ => continue,
        };
        ctx.created = field(
            props,
            &[
                "create_time_ms",
                "create_time",
                "createTime",
                "querySendTimestamp",
            ],
            timestamp,
        )
        .or(ctx.created);
        ctx.updated = field(props, &["update_time_ms"], timestamp).or(ctx.updated);
        let identifier = |v| scalar(v).map(|_| v);
        ctx.session = field(
            props,
            &["conversation_id", "local_conversation_id", "conversationId"],
            identifier,
        )
        .or(ctx.session);
        ctx.message = field(
            props,
            &["local_message_id", "message_id", "uniqueId"],
            identifier,
        )
        .or(ctx.message);
        ctx.model = field(
            props,
            &["model_id", "llm_model_type", "model_type", "model_name"],
            identifier,
        )
        .or(ctx.model);
        pending.extend(props.iter().map(|(key, v)| {
            let mut child = ctx;
            if ctx.in_messages {
                child.message_key = Some(key);
            }
            child.in_messages =
                matches!(key, PropertyKey::String(s) if s.to_string() == "receivedMessages");
            (v, child)
        }));
        let Some((input, parts)) = field(props, &["context_window_usage"], |v| usage(v, &heap))
        else {
            continue;
        };
        let Some(ts_ms) = ctx.created.or(ctx.updated) else {
            continue;
        };
        let session = ctx.session.and_then(scalar);
        // A stream can be rewritten before the server assigns an ID.
        // The dictionary key stays stable even if the update timestamp changes.
        let msg = ctx.message.and_then(scalar).or_else(|| {
            Some(match ctx.message_key? {
                PropertyKey::String(k) => k.to_string().into_owned(),
                PropertyKey::I32(k) => k.to_string(),
                PropertyKey::U32(k) => k.to_string(),
                PropertyKey::Double(k) => k.to_string(),
            })
        });
        if msg.is_none() && session.is_none() {
            continue;
        }
        let session = digest(session.as_deref().or(msg.as_deref()).unwrap());
        let msg = msg.unwrap_or_else(|| ctx.created.unwrap_or_default().to_string());
        let id = digest(&format!("{session}:{msg}:{input}:{parts:?}"));
        let model = ctx
            .model
            .and_then(scalar)
            .map(|s| {
                if s.bytes().all(|b| b.is_ascii_digit()) {
                    format!("doubao-model-{s}")
                } else {
                    s
                }
            })
            .unwrap_or_else(|| "doubao-unknown".into());
        rows.entry(id.clone()).or_insert_with(|| Record {
            id,
            session,
            ts_ms,
            model,
            totals: TokenTotals {
                input_tokens: input,
                total_tokens: input,
                turns: 1,
                ..Default::default()
            },
        });
    }
}
