use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedSearch {
    pub from: Option<String>,
    pub to: Option<String>,
    pub cc: Option<String>,
    pub subject: Option<String>,
    pub has_attachment: bool,
    pub has_keywords: Vec<String>,
    pub not_keywords: Vec<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub text: Option<String>,
    pub exclude_text: Vec<String>,
    pub not_from: Vec<String>,
    pub not_subject: Vec<String>,
}

pub fn sanitize_category_slug(raw: &str) -> Option<String> {
    let slug: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(32)
        .collect();
    (!slug.is_empty()).then_some(slug)
}

fn push_unique(list: &mut Vec<String>, val: &str) {
    if !list.iter().any(|x| x == val) {
        list.push(val.to_string());
    }
}

fn normalize_date_bound(raw: &str, end_of_day: bool) -> Option<String> {
    let s = raw.trim();
    if s.len() == 10 && s.as_bytes().get(4) == Some(&b'-') && s.as_bytes().get(7) == Some(&b'-') {
        let valid_digits = s
            .bytes()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
        if valid_digits {
            return Some(if end_of_day {
                format!("{s}T23:59:59Z")
            } else {
                format!("{s}T00:00:00Z")
            });
        }
    }
    None
}

fn tokenize_query(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

pub fn parse_query(raw: &str, quick_filter: Option<&str>) -> ParsedSearch {
    let mut parsed = ParsedSearch::default();
    let mut free_text = Vec::new();

    for tok in tokenize_query(raw) {
        if let Some(neg) = tok.strip_prefix('-').filter(|s| !s.is_empty()) {
            if let Some((k, v)) = neg.split_once(':') {
                let val = v.trim();
                if val.is_empty() {
                    continue;
                }
                match k.to_ascii_lowercase().as_str() {
                    "from" => push_unique(&mut parsed.not_from, val),
                    "subject" => push_unique(&mut parsed.not_subject, val),
                    "is" => match val.to_ascii_lowercase().as_str() {
                        "unread" => push_unique(&mut parsed.has_keywords, "$seen"),
                        "read" => push_unique(&mut parsed.not_keywords, "$seen"),
                        "flagged" | "starred" => push_unique(&mut parsed.not_keywords, "$flagged"),
                        "pinned" => push_unique(&mut parsed.not_keywords, "$pinned"),
                        "draft" => push_unique(&mut parsed.not_keywords, "$draft"),
                        _ => push_unique(&mut parsed.exclude_text, neg),
                    },
                    "cat" | "category" => {
                        if let Some(slug) = sanitize_category_slug(val) {
                            push_unique(&mut parsed.not_keywords, &format!("$cat:{slug}"));
                        }
                    }
                    _ => push_unique(&mut parsed.exclude_text, neg),
                }
            } else {
                push_unique(&mut parsed.exclude_text, neg);
            }
            continue;
        }
        if let Some((k, v)) = tok.split_once(':') {
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match k.to_ascii_lowercase().as_str() {
                "from" => parsed.from = Some(val.to_string()),
                "to" => parsed.to = Some(val.to_string()),
                "cc" => parsed.cc = Some(val.to_string()),
                "subject" => parsed.subject = Some(val.to_string()),
                "has" if matches!(val.to_ascii_lowercase().as_str(), "attachment" | "attachments") => {
                    parsed.has_attachment = true;
                }
                "is" => match val.to_ascii_lowercase().as_str() {
                    "unread" => push_unique(&mut parsed.not_keywords, "$seen"),
                    "read" => push_unique(&mut parsed.has_keywords, "$seen"),
                    "flagged" | "starred" => push_unique(&mut parsed.has_keywords, "$flagged"),
                    "pinned" => push_unique(&mut parsed.has_keywords, "$pinned"),
                    "draft" => push_unique(&mut parsed.has_keywords, "$draft"),
                    _ => free_text.push(tok),
                },
                "cat" | "category" => {
                    if let Some(slug) = sanitize_category_slug(val) {
                        push_unique(&mut parsed.has_keywords, &format!("$cat:{slug}"));
                    }
                }
                "before" => {
                    if let Some(dt) = normalize_date_bound(val, true) {
                        parsed.before = Some(dt);
                    }
                }
                "after" => {
                    if let Some(dt) = normalize_date_bound(val, false) {
                        parsed.after = Some(dt);
                    }
                }
                _ => free_text.push(tok),
            }
        } else {
            free_text.push(tok);
        }
    }

    if !free_text.is_empty() {
        parsed.text = Some(free_text.join(" "));
    }

    if let Some(qf) = quick_filter.map(str::trim).filter(|s| !s.is_empty()) {
        match qf.to_ascii_lowercase().as_str() {
            "unread" => push_unique(&mut parsed.not_keywords, "$seen"),
            "flagged" => push_unique(&mut parsed.has_keywords, "$flagged"),
            "attachments" => parsed.has_attachment = true,
            "pinned" => push_unique(&mut parsed.has_keywords, "$pinned"),
            other => {
                if let Some(raw_slug) = other.strip_prefix("cat:")
                    && let Some(slug) = sanitize_category_slug(raw_slug)
                {
                    push_unique(&mut parsed.has_keywords, &format!("$cat:{slug}"));
                }
            }
        }
    }

    parsed
}

pub fn to_jmap_filter(parsed: &ParsedSearch, mailbox_id: Option<&str>, include_text: bool) -> Value {
    let mut base = serde_json::Map::new();
    if let Some(mb) = mailbox_id.map(str::trim).filter(|s| !s.is_empty()) {
        base.insert("inMailbox".to_string(), Value::String(mb.to_string()));
    }
    if let Some(from) = &parsed.from {
        base.insert("from".to_string(), Value::String(from.clone()));
    }
    if let Some(to) = &parsed.to {
        base.insert("to".to_string(), Value::String(to.clone()));
    }
    if let Some(cc) = &parsed.cc {
        base.insert("cc".to_string(), Value::String(cc.clone()));
    }
    if let Some(subject) = &parsed.subject {
        base.insert("subject".to_string(), Value::String(subject.clone()));
    }
    if parsed.has_attachment {
        base.insert("hasAttachment".to_string(), Value::Bool(true));
    }
    if let Some(before) = &parsed.before {
        base.insert("before".to_string(), Value::String(before.clone()));
    }
    if let Some(after) = &parsed.after {
        base.insert("after".to_string(), Value::String(after.clone()));
    }
    if include_text && let Some(text) = &parsed.text {
        base.insert("text".to_string(), Value::String(text.clone()));
    }

    let has_negations =
        !parsed.exclude_text.is_empty() || !parsed.not_from.is_empty() || !parsed.not_subject.is_empty();
    if parsed.has_keywords.len() <= 1 && parsed.not_keywords.len() <= 1 && !has_negations {
        if let Some(kw) = parsed.has_keywords.first() {
            base.insert("hasKeyword".to_string(), Value::String(kw.clone()));
        }
        if let Some(kw) = parsed.not_keywords.first() {
            base.insert("notKeyword".to_string(), Value::String(kw.clone()));
        }
        return Value::Object(base);
    }

    let mut conditions: Vec<Value> = Vec::new();
    if !base.is_empty() {
        conditions.push(Value::Object(base));
    }
    for kw in &parsed.has_keywords {
        conditions.push(json!({ "hasKeyword": kw }));
    }
    for kw in &parsed.not_keywords {
        conditions.push(json!({ "notKeyword": kw }));
    }
    for f in &parsed.not_from {
        conditions.push(json!({ "operator": "NOT", "conditions": [{ "from": f }] }));
    }
    for s in &parsed.not_subject {
        conditions.push(json!({ "operator": "NOT", "conditions": [{ "subject": s }] }));
    }
    if include_text {
        for t in &parsed.exclude_text {
            conditions.push(json!({ "operator": "NOT", "conditions": [{ "text": t }] }));
        }
    }
    json!({
        "operator": "AND",
        "conditions": conditions
    })
}

pub fn matches_text_fallback(msg: &crate::jmap::MessageSummary, needle: &str) -> bool {
    let mut include_tokens: Vec<String> = Vec::new();
    let mut exclude_tokens: Vec<String> = Vec::new();
    for raw in tokenize_query(needle) {
        if let Some(neg) = raw.strip_prefix('-').filter(|s| !s.is_empty()) {
            exclude_tokens.push(neg.to_ascii_lowercase());
        } else if !raw.is_empty() {
            include_tokens.push(raw.to_ascii_lowercase());
        }
    }
    if include_tokens.is_empty() && exclude_tokens.is_empty() {
        return true;
    }

    let mut haystack = String::with_capacity(256);
    haystack.push_str(&msg.subject.to_ascii_lowercase());
    haystack.push('\n');
    haystack.push_str(&msg.preview.to_ascii_lowercase());
    for a in msg.from.iter().chain(msg.to.iter()) {
        haystack.push('\n');
        haystack.push_str(&a.name.to_ascii_lowercase());
        haystack.push(' ');
        haystack.push_str(&a.email.to_ascii_lowercase());
    }

    include_tokens.iter().all(|tok| haystack.contains(tok)) && exclude_tokens.iter().all(|tok| !haystack.contains(tok))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jmap::{AddressItem, MessageSummary};

    #[test]
    fn parses_operators_and_quoted_phrases() {
        let p = parse_query(
            r#"from:billing@acme.dev subject:"Monthly Invoice" has:attachment is:unread is:flagged cat:Keuangan! after:2026-11-01 before:2026-12-04 urgent"#,
            Some("pinned"),
        );
        assert_eq!(p.from.as_deref(), Some("billing@acme.dev"));
        assert_eq!(p.subject.as_deref(), Some("Monthly Invoice"));
        assert!(p.has_attachment);
        assert_eq!(p.not_keywords, vec!["$seen"]);
        assert_eq!(p.has_keywords, vec!["$flagged", "$cat:keuangan", "$pinned"]);
        assert_eq!(p.after.as_deref(), Some("2026-11-01T00:00:00Z"));
        assert_eq!(p.before.as_deref(), Some("2026-12-04T23:59:59Z"));
        assert_eq!(p.text.as_deref(), Some("urgent"));

        let jmap_filter = to_jmap_filter(&p, Some("mb1"), true);
        assert_eq!(jmap_filter["operator"], "AND");
        assert!(jmap_filter["conditions"].as_array().unwrap().len() >= 4);
    }

    #[test]
    fn single_keyword_uses_flat_filter_condition() {
        let p = parse_query("", Some("unread"));
        let f = to_jmap_filter(&p, Some("inbox-id"), true);
        assert_eq!(f["inMailbox"], "inbox-id");
        assert_eq!(f["notKeyword"], "$seen");
        assert!(f.get("operator").is_none());
    }

    #[test]
    fn validates_category_slugs_and_fallback_matching() {
        assert_eq!(sanitize_category_slug(" Follow-Up "), Some("follow-up".into()));
        assert_eq!(sanitize_category_slug("!!!"), None);

        let msg = MessageSummary {
            id: "1".into(),
            thread_id: "t1".into(),
            subject: "Invoice #42".into(),
            from: vec![AddressItem {
                name: "Finance Desk".into(),
                email: "finance@example.invalid".into(),
            }],
            to: vec![],
            received_at: "2026-12-01T00:00:00Z".into(),
            preview: "Please pay before Friday".into(),
            size: 120,
            unread: true,
            flagged: false,
            pinned: false,
            is_draft: false,
            categories: vec![],
            thread_count: 1,
            has_attachment: false,
            mailbox_ids: vec!["mb1".into()],
        };
        assert!(matches_text_fallback(&msg, "invoice example.invalid"));
        assert!(!matches_text_fallback(&msg, "invoice nonexistent"));
        assert!(!matches_text_fallback(&msg, "invoice -friday"));
        assert!(matches_text_fallback(&msg, "invoice -monday"));
    }

    #[test]
    fn parses_negated_terms_and_builds_not_jmap_conditions() {
        let p = parse_query(
            r#"budget -draft -from:noreply@acme.dev -subject:"auto reply" -is:draft -cat:spam"#,
            None,
        );
        assert_eq!(p.text.as_deref(), Some("budget"));
        assert_eq!(p.exclude_text, vec!["draft"]);
        assert_eq!(p.not_from, vec!["noreply@acme.dev"]);
        assert_eq!(p.not_subject, vec!["auto reply"]);
        assert_eq!(p.not_keywords, vec!["$draft", "$cat:spam"]);

        let f = to_jmap_filter(&p, Some("mb1"), true);
        assert_eq!(f["operator"], "AND");
        let conds = f["conditions"].as_array().unwrap();
        assert!(
            conds
                .iter()
                .any(|c| c == &json!({ "operator": "NOT", "conditions": [{ "from": "noreply@acme.dev" }] }))
        );
        assert!(
            conds
                .iter()
                .any(|c| c == &json!({ "operator": "NOT", "conditions": [{ "subject": "auto reply" }] }))
        );
        assert!(
            conds
                .iter()
                .any(|c| c == &json!({ "operator": "NOT", "conditions": [{ "text": "draft" }] }))
        );
        assert!(conds.iter().any(|c| c == &json!({ "notKeyword": "$draft" })));
    }
}
