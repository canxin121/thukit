//! Strict read-only INFO subscription rules and favorite pages. The reference
//! uses one fixed subscription route and a paged favorite route; neither
//! parser treats a failed or unfamiliar response as an empty collection.
use super::*;
use std::collections::HashSet;

const MAX_PERSONAL_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_SUBSCRIPTIONS: usize = 1000;
pub const MAX_FAVORITE_PAGES: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsSubscriptionRule {
    /// Server identity remains in Rust; the Flutter bridge exposes only text.
    pub id: String,
    pub title: String,
    pub order: i64,
    pub sources: Vec<String>,
    pub channels: Vec<String>,
    pub keyword: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsFavoritePage {
    pub items: Vec<NewsItem>,
    pub total_pages: u32,
}

fn invalid(kind: &'static str) -> NewsParseError {
    NewsParseError::CatalogMalformedPayload { kind }
}

fn personal_root(body: &str, kind: &'static str) -> Result<Value, NewsParseError> {
    match classify_html(body) {
        Some(NewsHtmlClassification::LoginPage) => return Err(NewsParseError::HtmlLoginPage),
        Some(NewsHtmlClassification::OtherHtml) => return Err(NewsParseError::HtmlPage),
        None => {}
    }
    if body.len() > MAX_PERSONAL_BODY_BYTES {
        return Err(invalid(kind));
    }
    let value: Value =
        serde_json::from_str(body.trim_start_matches('\u{feff}')).map_err(|_| invalid(kind))?;
    let root = value.as_object().ok_or_else(|| invalid(kind))?;
    match inspect_news_envelope(root) {
        Ok(()) => {}
        Err(NewsEnvelopeError::LoginRequired) => return Err(NewsParseError::LoginRequired),
        Err(NewsEnvelopeError::BusinessFailure { message }) => {
            return Err(NewsParseError::BusinessFailure { message });
        }
        Err(NewsEnvelopeError::Malformed(_)) => return Err(invalid(kind)),
    }
    root.get("object").cloned().ok_or_else(|| invalid(kind))
}

fn text(value: &Value, kind: &'static str) -> Result<String, NewsParseError> {
    let raw = value.as_str().ok_or_else(|| invalid(kind))?;
    let clean = normalize_plain_text(raw, kind).map_err(|_| invalid(kind))?;
    if clean.len() > 512 || clean.contains(['<', '>']) {
        return Err(invalid(kind));
    }
    Ok(clean)
}

fn optional_labels(row: &Map<String, Value>, field: &str) -> Result<Vec<String>, NewsParseError> {
    const KIND: &str = "subscriptions";
    let Some(value) = row.get(field) else {
        return Ok(Vec::new());
    };
    match value {
        Value::Null => Ok(Vec::new()),
        Value::String(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(Vec::new());
            }
            let parts: Vec<&str> = trimmed
                .split([',', '，'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if parts.len() > 100 {
                return Err(invalid(KIND));
            }
            parts
                .into_iter()
                .map(|part| text(&Value::String(part.to_owned()), KIND))
                .collect()
        }
        Value::Array(labels) => {
            if labels.len() > 100 {
                return Err(invalid(KIND));
            }
            let mut out = Vec::with_capacity(labels.len());
            for item in labels {
                match item {
                    Value::Null => continue,
                    Value::String(s) if s.trim().is_empty() => continue,
                    other => out.push(text(other, KIND)?),
                }
            }
            Ok(out)
        }
        _ => Err(invalid(KIND)),
    }
}

fn parse_subscription_order(row: &Map<String, Value>) -> Result<i64, NewsParseError> {
    const KIND: &str = "subscriptions";
    let Some(value) = row.get("pxz") else {
        return Ok(0);
    };
    let parsed = match value {
        Value::Null => return Ok(0),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                i
            } else if let Some(f) = num.as_f64() {
                if !f.is_finite() || f.fract() != 0.0 {
                    return Err(invalid(KIND));
                }
                f as i64
            } else {
                return Err(invalid(KIND));
            }
        }
        Value::String(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(0);
            }
            trimmed.parse::<i64>().map_err(|_| invalid(KIND))?
        }
        _ => return Err(invalid(KIND)),
    };
    if !(0..=1_000_000).contains(&parsed) {
        return Err(invalid(KIND));
    }
    Ok(parsed)
}

/// Reference shape: `object: [{id, titile|title, pxz, fbdwmcList, lmmcList, bt}]`.
/// Preserves the upstream spelling `titile` while also accepting `title`,
/// nullable arrays, and numeric/string/null `pxz`.
pub fn parse_news_subscriptions(body: &str) -> Result<Vec<NewsSubscriptionRule>, NewsParseError> {
    const KIND: &str = "subscriptions";
    let object = personal_root(body, KIND)?;
    if object.is_null() {
        return Ok(Vec::new());
    }
    let rows = object.as_array().ok_or_else(|| invalid(KIND))?;
    if rows.len() > MAX_SUBSCRIPTIONS {
        return Err(invalid(KIND));
    }
    let mut seen = HashSet::new();
    let mut rules = Vec::with_capacity(rows.len());
    for value in rows {
        let row = value.as_object().ok_or_else(|| invalid(KIND))?;
        let raw_id = match row.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => return Err(invalid(KIND)),
        };
        let id = normalize_identifier(&raw_id, "id").map_err(|_| invalid(KIND))?;
        if id.len() > 128
            || id.chars().any(|character| {
                character.is_whitespace() || matches!(character, '/' | '\\' | '?' | '#' | '&' | '=')
            })
        {
            return Err(invalid(KIND));
        }
        if !seen.insert(id.clone()) {
            return Err(invalid(KIND));
        }
        let title_value = row
            .get("titile")
            .filter(|v| !v.is_null())
            .or_else(|| row.get("title").filter(|v| !v.is_null()));
        let title = match title_value {
            Some(Value::String(raw)) if raw.trim().is_empty() => String::new(),
            Some(value) => text(value, KIND)?,
            None => String::new(),
        };
        let order = parse_subscription_order(row)?;
        let sources = optional_labels(row, "fbdwmcList")?;
        let channels = optional_labels(row, "lmmcList")?;
        let keyword = match row.get("bt") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) if value.trim().is_empty() => String::new(),
            Some(value) => text(value, KIND)?,
        };
        rules.push(NewsSubscriptionRule {
            id,
            title,
            order,
            sources,
            channels,
            keyword,
        });
    }
    rules.sort_by(|left, right| left.order.cmp(&right.order).then(left.id.cmp(&right.id)));
    Ok(rules)
}

/// Reference shape: `object: {totalPages, resultList}`. Each page must carry
/// a total so the caller can prove that all pages were read.
pub fn parse_news_favorite_page(body: &str) -> Result<NewsFavoritePage, NewsParseError> {
    const KIND: &str = "favorites";
    let object = personal_root(body, KIND)?;
    let total_pages = object
        .as_object()
        .and_then(|object| object.get("totalPages"))
        .and_then(Value::as_u64)
        .filter(|pages| *pages <= u64::from(MAX_FAVORITE_PAGES))
        .ok_or_else(|| invalid(KIND))? as u32;
    let rows = object
        .as_object()
        .and_then(|object| object.get("resultList"))
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(KIND))?;
    if rows.len() > 5_000 {
        return Err(invalid(KIND));
    }
    let items = rows
        .iter()
        .enumerate()
        .map(|(index, row)| parse_news_item(row, index, NewsFeedKind::Favorite))
        .collect::<Result<Vec<_>, _>>()
        .map_err(malformed)?;
    if total_pages == 0 && !items.is_empty() {
        return Err(invalid(KIND));
    }
    if items.iter().any(|item| !item.favorited) {
        return Err(invalid(KIND));
    }
    Ok(NewsFavoritePage { items, total_pages })
}

/// Reference shape: `object.resultList` for one selected rule and page.
/// This endpoint has no documented total page count, so an empty response is
/// only the end of this individual page request, not proof of a full archive.
pub fn parse_news_subscription_page(body: &str) -> Result<NewsPage, NewsParseError> {
    const KIND: &str = "subscription_page";
    let object = personal_root(body, KIND)?;
    let rows = object
        .as_object()
        .and_then(|object| object.get("resultList"))
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(KIND))?;
    if rows.len() > 500 {
        return Err(invalid(KIND));
    }
    let items = rows
        .iter()
        .enumerate()
        .map(|(index, row)| parse_news_item(row, index, NewsFeedKind::Subscription))
        .collect::<Result<Vec<_>, _>>()
        .map_err(malformed)?;
    if items
        .iter()
        .map(|item| &item.id)
        .collect::<HashSet<_>>()
        .len()
        != items.len()
    {
        return Err(invalid(KIND));
    }
    Ok(NewsPage {
        feed: NewsFeedKind::Subscription,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_news_subscriptions_handles_null_arrays_title_spelling_and_pxz_variants() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "id": "sub-2",
                    "titile": "教务通知",
                    "pxz": "2",
                    "fbdwmcList": null,
                    "lmmcList": ["本科生", null, ""],
                    "bt": null
                },
                {
                    "id": "sub-1",
                    "title": "科研动态",
                    "pxz": null,
                    "fbdwmcList": ["科研院"],
                    "lmmcList": null
                },
                {
                    "id": "sub-3",
                    "titile": "全校公告",
                    "pxz": 1,
                    "fbdwmcList": "教务处, 研究生院",
                    "bt": "选课"
                }
            ]
        }"#;

        let rules = parse_news_subscriptions(body).expect("should parse real-world subscription shapes");
        assert_eq!(rules.len(), 3);
        assert_eq!(rules[0].id, "sub-1");
        assert_eq!(rules[0].title, "科研动态");
        assert_eq!(rules[0].order, 0);
        assert_eq!(rules[0].sources, vec!["科研院"]);
        assert!(rules[0].channels.is_empty());
        assert_eq!(rules[0].keyword, "");

        assert_eq!(rules[1].id, "sub-3");
        assert_eq!(rules[1].title, "全校公告");
        assert_eq!(rules[1].order, 1);
        assert_eq!(rules[1].sources, vec!["教务处", "研究生院"]);
        assert_eq!(rules[1].keyword, "选课");

        assert_eq!(rules[2].id, "sub-2");
        assert_eq!(rules[2].title, "教务通知");
        assert_eq!(rules[2].order, 2);
        assert!(rules[2].sources.is_empty());
        assert_eq!(rules[2].channels, vec!["本科生"]);
    }

    #[test]
    fn parse_news_subscriptions_handles_null_object_and_rejects_bad_pxz() {
        let empty = parse_news_subscriptions(r#"{"result":"success","object":null}"#)
            .expect("null object should yield empty list");
        assert!(empty.is_empty());

        let bad_pxz = parse_news_subscriptions(
            r#"{"result":"success","object":[{"id":"sub-1","titile":"x","pxz":"abc"}]}"#,
        );
        assert!(matches!(
            bad_pxz,
            Err(NewsParseError::CatalogMalformedPayload {
                kind: "subscriptions"
            })
        ));
    }
}
