use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use sqlx::PgPool;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportType {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl ReportType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReportType::Daily => "daily",
            ReportType::Weekly => "weekly",
            ReportType::Monthly => "monthly",
            ReportType::Quarterly => "quarterly",
            ReportType::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "quarterly" => Some(Self::Quarterly),
            "yearly" => Some(Self::Yearly),
            _ => None,
        }
    }
}

pub async fn get_user_tz(pool: &PgPool, org_id: &str, user_id: &str) -> Tz {
    let row: Option<(String,)> = sqlx::query_as(
        r#"
        SELECT tz
        FROM user_settings
        WHERE org_id = $1 AND user_id = $2
        "#,
    )
    .bind(org_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let tz_s = row
        .map(|(v,)| v)
        .unwrap_or_else(|| "UTC".to_string());
    tz_s.parse::<Tz>().unwrap_or(chrono_tz::UTC)
}

#[derive(Debug, Clone)]
pub struct Period {
    pub start_utc: DateTime<Utc>,
    pub end_utc: DateTime<Utc>,
    pub key: String,
}

pub fn period_bounds_daily(anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    let local = anchor_utc.with_timezone(&tz);
    let date = local.date_naive();
    let start_local = tz
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap()));
    let end_local = start_local + Duration::days(1);
    Period {
        start_utc: start_local.with_timezone(&Utc),
        end_utc: end_local.with_timezone(&Utc),
        key: format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day()),
    }
}

pub fn period_bounds_weekly(anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    let local = anchor_utc.with_timezone(&tz);
    let date = local.date_naive();
    let weekday = date.weekday();
    let days_from_monday = weekday.num_days_from_monday() as i64;
    let monday = date - Duration::days(days_from_monday);

    let start_local = tz
        .from_local_datetime(&monday.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&monday.and_hms_opt(0, 0, 0).unwrap()));
    let end_local = start_local + Duration::days(7);

    let iso = monday.iso_week();
    Period {
        start_utc: start_local.with_timezone(&Utc),
        end_utc: end_local.with_timezone(&Utc),
        key: format!("{:04}-W{:02}", iso.year(), iso.week()),
    }
}

pub fn period_bounds_monthly(anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    let local = anchor_utc.with_timezone(&tz);
    let y = local.year();
    let m = local.month();
    let start_date = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
    let next_month = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1).unwrap()
    };
    let start_local = tz
        .from_local_datetime(&start_date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&start_date.and_hms_opt(0, 0, 0).unwrap()));
    let end_local = tz
        .from_local_datetime(&next_month.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&next_month.and_hms_opt(0, 0, 0).unwrap()));

    Period {
        start_utc: start_local.with_timezone(&Utc),
        end_utc: end_local.with_timezone(&Utc),
        key: format!("{:04}-{:02}", y, m),
    }
}

pub fn period_bounds_quarterly(anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    let local = anchor_utc.with_timezone(&tz);
    let y = local.year();
    let m = local.month();
    let q = ((m - 1) / 3) + 1;
    let q_start_month = (q - 1) * 3 + 1;
    let start_date = NaiveDate::from_ymd_opt(y, q_start_month, 1).unwrap();
    let (ny, nm) = if q == 4 { (y + 1, 1) } else { (y, q_start_month + 3) };
    let next_date = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();

    let start_local = tz
        .from_local_datetime(&start_date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&start_date.and_hms_opt(0, 0, 0).unwrap()));
    let end_local = tz
        .from_local_datetime(&next_date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&next_date.and_hms_opt(0, 0, 0).unwrap()));

    Period {
        start_utc: start_local.with_timezone(&Utc),
        end_utc: end_local.with_timezone(&Utc),
        key: format!("{:04}-Q{}", y, q),
    }
}

pub fn period_bounds_yearly(anchor_utc: DateTime<Utc>, tz: Tz) -> Period {
    let local = anchor_utc.with_timezone(&tz);
    let y = local.year();
    let start_date = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
    let next_date = NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap();
    let start_local = tz
        .from_local_datetime(&start_date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&start_date.and_hms_opt(0, 0, 0).unwrap()));
    let end_local = tz
        .from_local_datetime(&next_date.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap_or_else(|| tz.from_utc_datetime(&next_date.and_hms_opt(0, 0, 0).unwrap()));

    Period {
        start_utc: start_local.with_timezone(&Utc),
        end_utc: end_local.with_timezone(&Utc),
        key: format!("{:04}", y),
    }
}

pub fn is_expired(now_utc: DateTime<Utc>, period: &Period) -> bool {
    now_utc >= period.end_utc
}

pub fn align_to_15m_slot_index(window_start_utc: DateTime<Utc>, tz: Tz, day_start_utc: DateTime<Utc>) -> Option<usize> {
    let local = window_start_utc.with_timezone(&tz);
    let day_local = day_start_utc.with_timezone(&tz);

    if local.date_naive() != day_local.date_naive() {
        return None;
    }
    let mins = local.hour() as i64 * 60 + local.minute() as i64;
    let idx = mins / 15;
    if idx < 0 || idx >= 96 {
        None
    } else {
        Some(idx as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;

    #[test]
    fn daily_bounds_key_and_length() {
        let tz: Tz = "America/New_York".parse().unwrap();
        let anchor = DateTime::parse_from_rfc3339("2026-02-07T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let p = period_bounds_daily(anchor, tz);
        assert_eq!(p.key, "2026-02-07");
        assert!(p.end_utc > p.start_utc);
    }

    #[test]
    fn weekly_is_monday_start_iso_key() {
        let tz: Tz = "UTC".parse().unwrap();
        // Saturday Feb 7, 2026 is ISO week 6.
        let anchor = DateTime::parse_from_rfc3339("2026-02-07T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let p = period_bounds_weekly(anchor, tz);
        assert_eq!(p.key, "2026-W06");
        assert_eq!(p.start_utc.weekday(), Weekday::Mon);
    }
}
