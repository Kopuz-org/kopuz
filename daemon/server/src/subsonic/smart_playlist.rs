//! Navidrome / OpenSubsonic smart playlist (`.nsp`) rule model, Classical Work/Movement
//! grouping, and playlist join-date sorting helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Matchable fields supported by Navidrome `.nsp` smart playlists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleField {
    Title,
    Artist,
    Album,
    Genre,
    Mood,
    Composer,
    Grouping,
    ReleaseType,
    RecordLabel,
    Year,
    Bitrate,
    Rating,
    Loved,
    DateAdded,
    LastPlayed,
    PlayCount,
    CustomTag(String),
}

impl RuleField {
    pub fn nsp_key(&self) -> String {
        match self {
            Self::Title => "title".into(),
            Self::Artist => "artist".into(),
            Self::Album => "album".into(),
            Self::Genre => "genre".into(),
            Self::Mood => "mood".into(),
            Self::Composer => "composer".into(),
            Self::Grouping => "grouping".into(),
            Self::ReleaseType => "releasetype".into(),
            Self::RecordLabel => "recordlabel".into(),
            Self::Year => "year".into(),
            Self::Bitrate => "bitrate".into(),
            Self::Rating => "rating".into(),
            Self::Loved => "loved".into(),
            Self::DateAdded => "dateAdded".into(),
            Self::LastPlayed => "lastPlayed".into(),
            Self::PlayCount => "playCount".into(),
            Self::CustomTag(tag) => tag.clone(),
        }
    }
}

/// Comparison operators in `.nsp` smart playlist rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleOp {
    Is,
    IsNot,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    Gt,
    Lt,
    InTheLast,
    NotInTheLast,
}

impl RuleOp {
    pub fn nsp_key(self) -> &'static str {
        match self {
            Self::Is => "is",
            Self::IsNot => "isNot",
            Self::Contains => "contains",
            Self::NotContains => "notContains",
            Self::StartsWith => "startsWith",
            Self::EndsWith => "endsWith",
            Self::Gt => "gt",
            Self::Lt => "lt",
            Self::InTheLast => "inTheLast",
            Self::NotInTheLast => "notInTheLast",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartRule {
    pub field: RuleField,
    pub op: RuleOp,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RuleGroup {
    All(Vec<SmartNode>),
    Any(Vec<SmartNode>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SmartNode {
    Rule(SmartRule),
    Group(RuleGroup),
}

/// A Navidrome `.nsp` smart playlist specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartPlaylistSpec {
    pub name: String,
    #[serde(default)]
    pub comment: String,
    pub root: RuleGroup,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub order: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

fn serialize_group(group: &RuleGroup) -> Value {
    let (key, nodes) = match group {
        RuleGroup::All(nodes) => ("all", nodes),
        RuleGroup::Any(nodes) => ("any", nodes),
    };
    let arr: Vec<Value> = nodes
        .iter()
        .map(|node| match node {
            SmartNode::Group(inner) => serialize_group(inner),
            SmartNode::Rule(rule) => {
                let mut inner = Map::new();
                inner.insert(rule.field.nsp_key(), rule.value.clone());
                let mut outer = Map::new();
                outer.insert(rule.op.nsp_key().to_string(), Value::Object(inner));
                Value::Object(outer)
            }
        })
        .collect();
    let mut obj = Map::new();
    obj.insert(key.to_string(), Value::Array(arr));
    Value::Object(obj)
}

impl SmartPlaylistSpec {
    /// Serialize to Navidrome's `.nsp` JSON wire format.
    pub fn to_nsp_json(&self) -> Value {
        let mut obj = match serialize_group(&self.root) {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        obj.insert("name".into(), Value::String(self.name.clone()));
        if !self.comment.is_empty() {
            obj.insert("comment".into(), Value::String(self.comment.clone()));
        }
        if let Some(sort) = &self.sort {
            obj.insert("sort".into(), Value::String(sort.clone()));
        }
        if let Some(order) = &self.order {
            obj.insert("order".into(), Value::String(order.clone()));
        }
        if let Some(limit) = self.limit {
            obj.insert("limit".into(), Value::Number(limit.into()));
        }
        Value::Object(obj)
    }
}

/// Classical Work/Movement metadata for grouping multi-movement recordings on an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassicalMovement {
    pub track_id: String,
    pub work: String,
    pub movement_name: String,
    pub movement_number: Option<u32>,
    pub movement_total: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassicalWorkGroup {
    pub work: String,
    pub movements: Vec<ClassicalMovement>,
}

/// Group tracks carrying classical work tags into ordered work groups while preserving
/// first-seen work order and sorting movements by `movement_number`.
pub fn group_classical_works(items: Vec<ClassicalMovement>) -> Vec<ClassicalWorkGroup> {
    let mut groups: Vec<ClassicalWorkGroup> = Vec::new();
    for item in items {
        let work_key = item.work.trim();
        if work_key.is_empty() {
            continue;
        }
        if let Some(group) = groups
            .iter_mut()
            .find(|g| g.work.eq_ignore_ascii_case(work_key))
        {
            group.movements.push(item);
        } else {
            groups.push(ClassicalWorkGroup {
                work: work_key.to_string(),
                movements: vec![item],
            });
        }
    }
    for group in &mut groups {
        group
            .movements
            .sort_by_key(|m| m.movement_number.unwrap_or(u32::MAX));
    }
    groups
}

/// When `raw` was, as seconds and their fraction, which servers write in any precision and time zone.
fn instant(raw: &str) -> Option<(i64, &str)> {
    let seconds = crate::source::parse_iso8601_unix(raw)?;
    let fraction = raw.split_once('.').map_or("", |(_, rest)| {
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        rest[..end].trim_end_matches('0')
    });
    Some((seconds, fraction))
}

/// Sort playlist rows by their server-side creation/join timestamp (newest first when `descending`).
/// Entries missing a timestamp are always placed last.
pub fn sort_playlists_by_join_date<T>(
    items: &mut [T],
    created_at: impl Fn(&T) -> Option<&str>,
    descending: bool,
) {
    items.sort_by(|a, b| {
        let ta = created_at(a).and_then(instant);
        let tb = created_at(b).and_then(instant);
        match (ta, tb) {
            (Some(a), Some(b)) => {
                let ord = a.cmp(&b);
                if descending { ord.reverse() } else { ord }
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serializes_navidrome_nsp_smart_playlist_rules() {
        let spec = SmartPlaylistSpec {
            name: "Late Night Jazz".into(),
            comment: "FLAC jazz tracks".into(),
            root: RuleGroup::All(vec![
                SmartNode::Rule(SmartRule {
                    field: RuleField::Genre,
                    op: RuleOp::Contains,
                    value: json!("Jazz"),
                }),
                SmartNode::Group(RuleGroup::Any(vec![
                    SmartNode::Rule(SmartRule {
                        field: RuleField::Mood,
                        op: RuleOp::Is,
                        value: json!("Chill"),
                    }),
                    SmartNode::Rule(SmartRule {
                        field: RuleField::RecordLabel,
                        op: RuleOp::Is,
                        value: json!("Blue Note"),
                    }),
                ])),
                SmartNode::Rule(SmartRule {
                    field: RuleField::CustomTag("grouping".into()),
                    op: RuleOp::NotContains,
                    value: json!("Live"),
                }),
            ]),
            sort: Some("lastPlayed".into()),
            order: Some("desc".into()),
            limit: Some(50),
        };
        let nsp = spec.to_nsp_json();
        assert_eq!(nsp["name"], "Late Night Jazz");
        assert_eq!(nsp["limit"], 50);
        assert_eq!(nsp["all"][0]["contains"]["genre"], "Jazz");
        assert_eq!(nsp["all"][1]["any"][1]["is"]["recordlabel"], "Blue Note");
    }

    #[test]
    fn playlists_sort_by_the_moment_not_the_text() {
        let mut dates = [
            None,
            Some("2024-01-01T10:00:00.5Z"),
            Some("2024-01-01T12:30:00+03:00"),
            Some("2024-01-01T10:00:00.25Z"),
            Some("2024-01-01T10:00:00Z"),
        ];
        sort_playlists_by_join_date(&mut dates, |date| *date, false);
        assert_eq!(
            dates,
            [
                Some("2024-01-01T12:30:00+03:00"),
                Some("2024-01-01T10:00:00Z"),
                Some("2024-01-01T10:00:00.25Z"),
                Some("2024-01-01T10:00:00.5Z"),
                None,
            ]
        );
    }

    #[test]
    fn groups_classical_movements_by_work_in_movement_order() {
        let groups = group_classical_works(vec![
            ClassicalMovement {
                track_id: "t2".into(),
                work: "Symphony No. 9 in D minor".into(),
                movement_name: "II. Molto vivace".into(),
                movement_number: Some(2),
                movement_total: Some(4),
            },
            ClassicalMovement {
                track_id: "t1".into(),
                work: "Symphony No. 9 in D minor".into(),
                movement_name: "I. Allegro ma non troppo".into(),
                movement_number: Some(1),
                movement_total: Some(4),
            },
        ]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].movements[0].track_id, "t1");
        assert_eq!(groups[0].movements[1].track_id, "t2");
    }
}
