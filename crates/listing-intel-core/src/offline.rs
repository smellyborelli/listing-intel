//! The 15-item "not on the net" checklist.
//!
//! The list lives in `data/offline-checklist.toml`, embedded in the binary with
//! [`include_str!`]. The same 15 items apply to every property; the town office
//! and the people to call change with the address.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The embedded checklist. No runtime file path.
pub const OFFLINE_CHECKLIST_TOML: &str = include_str!("../data/offline-checklist.toml");

/// The primary route for one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Automated,
    FormOrCall,
    Licensed,
}

impl Bucket {
    /// The three buckets in display order.
    pub fn all() -> [Self; 3] {
        [Self::Automated, Self::FormOrCall, Self::Licensed]
    }

    /// Human label for a group heading.
    pub fn label(self) -> &'static str {
        match self {
            Self::Automated => "Automated",
            Self::FormOrCall => "Form or call",
            Self::Licensed => "Licensed professional",
        }
    }

    /// Stable key used in JSON and TOML.
    pub fn key(self) -> &'static str {
        match self {
            Self::Automated => "automated",
            Self::FormOrCall => "form_or_call",
            Self::Licensed => "licensed",
        }
    }
}

/// One checklist item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineItem {
    pub number: u8,
    pub item: String,
    #[serde(rename = "where")]
    pub where_: String,
    pub route: String,
    pub bucket: Bucket,
}

/// One state portal printed once for the whole list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Portal {
    pub name: String,
    pub url: String,
    pub purpose: String,
}

/// The parsed checklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineChecklist {
    pub retrieved_at: String,
    pub same_for_every_property: bool,
    pub note: String,
    pub items: Vec<OfflineItem>,
    pub portals: Vec<Portal>,
}

/// Item counts per bucket.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BucketCounts {
    pub automated: usize,
    pub form_or_call: usize,
    pub licensed: usize,
}

impl BucketCounts {
    fn from_items(items: &[OfflineItem]) -> Self {
        let mut counts = Self::default();
        for item in items {
            match item.bucket {
                Bucket::Automated => counts.automated += 1,
                Bucket::FormOrCall => counts.form_or_call += 1,
                Bucket::Licensed => counts.licensed += 1,
            }
        }
        counts
    }

    /// The count for one bucket.
    pub fn get(&self, bucket: Bucket) -> usize {
        match bucket {
            Bucket::Automated => self.automated,
            Bucket::FormOrCall => self.form_or_call,
            Bucket::Licensed => self.licensed,
        }
    }
}

/// The stable JSON object for one `offline` run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineReport {
    pub address: String,
    pub note: String,
    pub retrieved_at: String,
    pub buckets: BucketCounts,
    pub items: Vec<OfflineItem>,
    pub portals: Vec<Portal>,
}

impl OfflineReport {
    /// Items in one bucket, in source order.
    pub fn items_in(&self, bucket: Bucket) -> Vec<&OfflineItem> {
        self.items
            .iter()
            .filter(|item| item.bucket == bucket)
            .collect()
    }

    /// Render the report as stable, pretty JSON.
    pub fn to_json_pretty(&self) -> std::result::Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Parse the embedded checklist.
pub fn load_offline_checklist() -> Result<OfflineChecklist> {
    toml::from_str(OFFLINE_CHECKLIST_TOML).map_err(|error| Error::Toml(error.to_string()))
}

/// Build the offline report for one address.
pub fn offline_report(address: &str) -> Result<OfflineReport> {
    let address = address.trim();
    if address.is_empty() {
        return Err(Error::BadInput("--address is empty".to_string()));
    }

    let checklist = load_offline_checklist()?;
    let buckets = BucketCounts::from_items(&checklist.items);

    Ok(OfflineReport {
        address: address.to_string(),
        note: checklist.note,
        retrieved_at: checklist.retrieved_at,
        buckets,
        items: checklist.items,
        portals: checklist.portals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checklist() -> OfflineChecklist {
        load_offline_checklist().expect("embedded checklist parses")
    }

    #[test]
    fn embedded_toml_loads_exactly_15_items() {
        let checklist = checklist();

        assert_eq!(checklist.items.len(), 15);
        assert!(checklist.same_for_every_property);
        assert_eq!(checklist.retrieved_at, "2026-11-30");
    }

    #[test]
    fn buckets_are_3_automated_9_form_or_call_3_licensed() {
        let checklist = checklist();
        let counts = BucketCounts::from_items(&checklist.items);

        assert_eq!(counts.automated, 3);
        assert_eq!(counts.form_or_call, 9);
        assert_eq!(counts.licensed, 3);
        assert_eq!(
            counts.automated + counts.form_or_call + counts.licensed,
            checklist.items.len()
        );
    }

    #[test]
    fn the_three_automated_and_three_licensed_items_are_the_named_ones() {
        let checklist = checklist();
        let automated: Vec<&str> = checklist
            .items
            .iter()
            .filter(|item| item.bucket == Bucket::Automated)
            .map(|item| item.item.as_str())
            .collect();
        let licensed: Vec<&str> = checklist
            .items
            .iter()
            .filter(|item| item.bucket == Bucket::Licensed)
            .map(|item| item.item.as_str())
            .collect();

        assert_eq!(
            automated,
            [
                "Well records and water tests",
                "Oil tank status",
                "Road class and maintenance"
            ]
        );
        assert_eq!(
            licensed,
            [
                "Survey and boundary",
                "Flood elevation certificate",
                "Radon and mold tests"
            ]
        );
    }

    #[test]
    fn every_item_has_a_where_a_route_and_a_bucket() {
        let checklist = checklist();
        for (index, item) in checklist.items.iter().enumerate() {
            assert_eq!(usize::from(item.number), index + 1);
            assert!(!item.item.is_empty());
            assert!(!item.where_.is_empty(), "{} has no where", item.item);
            assert!(!item.route.is_empty(), "{} has no route", item.item);
        }
    }

    #[test]
    fn five_portals_are_carried_once() {
        let checklist = checklist();
        let names: Vec<&str> = checklist
            .portals
            .iter()
            .map(|portal| portal.name.as_str())
            .collect();

        assert_eq!(checklist.portals.len(), 5);
        assert_eq!(
            names,
            [
                "WWDocs",
                "Well log database",
                "VCGI",
                "AOT town maps",
                "Vermont town lister"
            ]
        );
        assert!(
            checklist
                .portals
                .iter()
                .all(|portal| portal.url.starts_with("https://"))
        );
    }

    #[test]
    fn report_echoes_the_address_and_counts_the_buckets() {
        let report = offline_report("1 Test Road, Killington, VT 05751").unwrap();

        assert_eq!(report.address, "1 Test Road, Killington, VT 05751");
        assert_eq!(report.items.len(), 15);
        assert_eq!(
            report.buckets,
            BucketCounts {
                automated: 3,
                form_or_call: 9,
                licensed: 3,
            }
        );
        assert_eq!(report.items_in(Bucket::Automated).len(), 3);
        assert_eq!(report.items_in(Bucket::FormOrCall).len(), 9);
        assert_eq!(report.items_in(Bucket::Licensed).len(), 3);
    }

    #[test]
    fn empty_address_is_bad_input() {
        let error = offline_report("   ").unwrap_err();

        assert!(matches!(error, Error::BadInput(_)));
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn json_shape_uses_the_bucket_keys_and_where_field() {
        let report = offline_report("1 Test Ln").unwrap();
        let value: serde_json::Value = serde_json::to_value(&report).unwrap();

        assert_eq!(value["items"].as_array().unwrap().len(), 15);
        assert_eq!(value["buckets"]["automated"], 3);
        assert_eq!(value["buckets"]["form_or_call"], 9);
        assert_eq!(value["buckets"]["licensed"], 3);
        assert!(value["items"][0].get("where").is_some());
        assert_eq!(value["items"][0]["bucket"], "form_or_call");
    }
}
