use aws_sdk_sts::primitives::DateTime as AwsDateTime;
use chrono::{DateTime, Local, TimeZone, Utc};

pub fn aws_datetime_to_local(dt: &AwsDateTime) -> Option<DateTime<Local>> {
    Utc.timestamp_opt(dt.secs(), dt.subsec_nanos())
        .single()
        .map(|d| d.with_timezone(&Local))
}
