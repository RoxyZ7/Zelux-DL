//! Persistent download statistics aggregation.

use crate::model::{DownloadItem, ItemKind};
use chrono::{DateTime, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatTotal {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DailyStat {
    pub date: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SiteStat {
    pub host: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub category: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Statistics {
    pub today: StatTotal,
    pub last7_days: StatTotal,
    pub last30_days: StatTotal,
    pub all_time: StatTotal,
    pub daily: Vec<DailyStat>,
    pub top_sites: Vec<SiteStat>,
    pub top_categories: Vec<CategoryStat>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatRow {
    pub finished_at: i64,
    pub bytes: u64,
    pub host: String,
    pub category: String,
}

pub fn host_from_url(raw: &str, kind: ItemKind) -> String {
    if raw.starts_with("magnet:") {
        return "BitTorrent".into();
    }
    if let Ok(parsed) = url::Url::parse(raw)
        && let Some(host) = parsed.host_str()
    {
        let clean = host.trim_start_matches("www.").to_ascii_lowercase();
        if !clean.is_empty() {
            return clean;
        }
    }
    if kind == ItemKind::Torrent {
        "BitTorrent".into()
    } else {
        "other".into()
    }
}

pub fn extract_host(item: &DownloadItem) -> String {
    let source = item
        .media
        .as_ref()
        .and_then(|m| m.page_url.as_deref())
        .filter(|u| !u.starts_with("zelux://"))
        .unwrap_or(&item.url);
    host_from_url(source, item.kind)
}

pub fn completed_bytes(item: &DownloadItem) -> u64 {
    if item.downloaded > 0 {
        item.downloaded
    } else {
        item.size.unwrap_or(0)
    }
}

pub fn aggregate(rows: &[StatRow]) -> Statistics {
    let today = Local::now().date_naive();
    aggregate_at(rows, today, |ms| {
        DateTime::from_timestamp_millis(ms).map(|dt| dt.with_timezone(&Local).date_naive())
    })
}

pub fn aggregate_at(
    rows: &[StatRow],
    today: NaiveDate,
    to_date: impl Fn(i64) -> Option<NaiveDate>,
) -> Statistics {
    let start_7 = today - Duration::days(6);
    let start_30 = today - Duration::days(29);

    let mut daily: Vec<DailyStat> = (0..30)
        .map(|offset| DailyStat {
            date: (start_30 + Duration::days(offset))
                .format("%Y-%m-%d")
                .to_string(),
            files: 0,
            bytes: 0,
        })
        .collect();

    let mut today_total = StatTotal::default();
    let mut last7_days = StatTotal::default();
    let mut last30_days = StatTotal::default();
    let mut all_time = StatTotal::default();
    let mut by_site: HashMap<&str, StatTotal> = HashMap::new();
    let mut by_category: HashMap<&str, StatTotal> = HashMap::new();

    for row in rows {
        all_time.files += 1;
        all_time.bytes = all_time.bytes.saturating_add(row.bytes);

        let site = by_site.entry(row.host.as_str()).or_default();
        site.files += 1;
        site.bytes = site.bytes.saturating_add(row.bytes);

        let cat = by_category.entry(row.category.as_str()).or_default();
        cat.files += 1;
        cat.bytes = cat.bytes.saturating_add(row.bytes);

        if let Some(day) = to_date(row.finished_at) {
            if day == today {
                today_total.files += 1;
                today_total.bytes = today_total.bytes.saturating_add(row.bytes);
            }
            if day >= start_7 && day <= today {
                last7_days.files += 1;
                last7_days.bytes = last7_days.bytes.saturating_add(row.bytes);
            }
            if day >= start_30 && day <= today {
                last30_days.files += 1;
                last30_days.bytes = last30_days.bytes.saturating_add(row.bytes);
                let idx = (day - start_30).num_days() as usize;
                if let Some(bucket) = daily.get_mut(idx) {
                    bucket.files += 1;
                    bucket.bytes = bucket.bytes.saturating_add(row.bytes);
                }
            }
        }
    }

    let mut top_sites: Vec<SiteStat> = by_site
        .into_iter()
        .map(|(host, t)| SiteStat {
            host: host.to_string(),
            files: t.files,
            bytes: t.bytes,
        })
        .collect();
    top_sites.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| b.files.cmp(&a.files))
            .then_with(|| a.host.cmp(&b.host))
    });
    top_sites.truncate(6);

    let mut top_categories: Vec<CategoryStat> = by_category
        .into_iter()
        .map(|(category, t)| CategoryStat {
            category: category.to_string(),
            files: t.files,
            bytes: t.bytes,
        })
        .collect();
    top_categories.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| b.files.cmp(&a.files))
            .then_with(|| a.category.cmp(&b.category))
    });

    Statistics {
        today: today_total,
        last7_days,
        last30_days,
        all_time,
        daily,
        top_sites,
        top_categories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn aggregates_windows_top_sites_and_categories() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let ts = |days_ago: i64| {
            let d = today - Duration::days(days_ago);
            chrono::Utc
                .from_utc_datetime(&d.and_hms_opt(12, 0, 0).unwrap())
                .timestamp_millis()
        };
        let mut rows = vec![
            StatRow {
                finished_at: ts(0),
                bytes: 1_000,
                host: "github.com".into(),
                category: "programs".into(),
            },
            StatRow {
                finished_at: ts(3),
                bytes: 2_000,
                host: "youtube.com".into(),
                category: "video".into(),
            },
            StatRow {
                finished_at: ts(15),
                bytes: 3_000,
                host: "github.com".into(),
                category: "compressed".into(),
            },
            StatRow {
                finished_at: ts(45),
                bytes: 10_000,
                host: "archive.org".into(),
                category: "documents".into(),
            },
        ];
        // Add 5 more hosts so top_sites tests the 6-site cap.
        for i in 1..=5 {
            rows.push(StatRow {
                finished_at: ts(1),
                bytes: i * 100,
                host: format!("site{i}.example"),
                category: "other".into(),
            });
        }

        let s = aggregate_at(&rows, today, |ms| {
            DateTime::from_timestamp_millis(ms).map(|dt| dt.date_naive())
        });
        assert_eq!(
            s.today,
            StatTotal {
                files: 1,
                bytes: 1_000
            }
        );
        assert_eq!(
            s.last7_days,
            StatTotal {
                files: 7,
                bytes: 4_500
            }
        );
        assert_eq!(
            s.last30_days,
            StatTotal {
                files: 8,
                bytes: 7_500
            }
        );
        assert_eq!(
            s.all_time,
            StatTotal {
                files: 9,
                bytes: 17_500
            }
        );
        assert_eq!(s.daily.len(), 30);
        assert_eq!(s.daily[29].date, "2026-12-14");
        assert_eq!(s.daily[29].bytes, 1_000);
        assert_eq!(s.daily[0].date, "2026-11-15");
        assert_eq!(s.top_sites.len(), 6);
        assert_eq!(s.top_sites[0].host, "archive.org");
        assert_eq!(s.top_sites[1].host, "github.com");
        assert_eq!(s.top_sites[1].bytes, 4_000);
    }

    #[test]
    fn host_extraction_normalizes_www_and_magnet() {
        assert_eq!(
            host_from_url("https://www.YouTube.com/watch?v=1", ItemKind::Video),
            "youtube.com"
        );
        assert_eq!(
            host_from_url("magnet:?xt=urn:btih:abc", ItemKind::Torrent),
            "BitTorrent"
        );
    }
}
