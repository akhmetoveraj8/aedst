//! Domain ↔ `aedst.tasks.v1` mapping (Go's `transport/taskproto`). Unknown or unspecified enum values map
//! to `None`; the handler turns that into `invalid_argument`, as protovalidate's `defined_only` +
//! `not_in: [0]` does in Go.

use buffa::{EnumValue, MessageField};
use buffa_types::google::protobuf::Timestamp;
use time::OffsetDateTime;

use crate::modules::tasks::api::{Direction, Priority, SortBy, Status, Task};
use crate::proto::aedst::tasks::v1 as pb;

/// A domain task as the wire message.
#[must_use]
pub fn task(t: &Task) -> pb::Task {
    pb::Task {
        id: t.id.to_string(),
        title: t.title.clone(),
        description: t.description.clone(),
        status: status(t.status),
        priority: priority(t.priority),
        due_date: optional_timestamp(t.due_date),
        created_at: MessageField::some(timestamp(t.created_at)),
        updated_at: MessageField::some(timestamp(t.updated_at)),
        completed_at: optional_timestamp(t.completed_at),
        created_by: t.user_id.to_string(),
        version: t.version,
        ..Default::default()
    }
}

/// `google.protobuf.Timestamp` of an instant (Go's `timestamppb.New`).
#[must_use]
pub fn timestamp(at: OffsetDateTime) -> Timestamp {
    Timestamp {
        seconds: at.unix_timestamp(),
        nanos: i32::try_from(at.nanosecond()).unwrap_or(0),
        ..Default::default()
    }
}

fn optional_timestamp<P: buffa::ProtoBox<Timestamp>>(at: Option<OffsetDateTime>) -> MessageField<Timestamp, P> {
    at.map_or_else(MessageField::none, |at| MessageField::some(timestamp(at)))
}

/// Status on the wire.
#[must_use]
pub fn status(s: Status) -> EnumValue<pb::TaskStatus> {
    EnumValue::from(match s {
        Status::Todo => pb::TaskStatus::TASK_STATUS_TODO,
        Status::InProgress => pb::TaskStatus::TASK_STATUS_IN_PROGRESS,
        Status::Done => pb::TaskStatus::TASK_STATUS_DONE,
    })
}

/// Status from the wire; `None` for unspecified or unknown values.
#[must_use]
pub fn status_from_proto(value: EnumValue<pb::TaskStatus>) -> Option<Status> {
    match value.as_known()? {
        pb::TaskStatus::TASK_STATUS_TODO => Some(Status::Todo),
        pb::TaskStatus::TASK_STATUS_IN_PROGRESS => Some(Status::InProgress),
        pb::TaskStatus::TASK_STATUS_DONE => Some(Status::Done),
        _ => None,
    }
}

/// Priority on the wire.
#[must_use]
pub fn priority(p: Priority) -> EnumValue<pb::TaskPriority> {
    EnumValue::from(match p {
        Priority::Low => pb::TaskPriority::TASK_PRIORITY_LOW,
        Priority::Medium => pb::TaskPriority::TASK_PRIORITY_MEDIUM,
        Priority::High => pb::TaskPriority::TASK_PRIORITY_HIGH,
        Priority::Urgent => pb::TaskPriority::TASK_PRIORITY_URGENT,
    })
}

/// Priority from the wire; `None` for unspecified or unknown values.
#[must_use]
pub fn priority_from_proto(value: EnumValue<pb::TaskPriority>) -> Option<Priority> {
    match value.as_known()? {
        pb::TaskPriority::TASK_PRIORITY_LOW => Some(Priority::Low),
        pb::TaskPriority::TASK_PRIORITY_MEDIUM => Some(Priority::Medium),
        pb::TaskPriority::TASK_PRIORITY_HIGH => Some(Priority::High),
        pb::TaskPriority::TASK_PRIORITY_URGENT => Some(Priority::Urgent),
        _ => None,
    }
}

/// Sort field; anything but `DUE_DATE` is `created_at`, exactly as Go's `fromProtoSortField`.
#[must_use]
pub fn sort_by(value: EnumValue<pb::TaskSortField>) -> SortBy {
    if value.as_known() == Some(pb::TaskSortField::TASK_SORT_FIELD_DUE_DATE) {
        SortBy::DueDate
    } else {
        SortBy::CreatedAt
    }
}

/// Direction; anything but `ASC` is descending, exactly as Go's `fromProtoSortDirection`.
#[must_use]
pub fn direction(value: EnumValue<pb::SortDirection>) -> Direction {
    if value.as_known() == Some(pb::SortDirection::SORT_DIRECTION_ASC) {
        Direction::Asc
    } else {
        Direction::Desc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enums_round_trip_and_unspecified_is_none() {
        for s in [Status::Todo, Status::InProgress, Status::Done] {
            assert_eq!(status_from_proto(status(s)), Some(s));
        }
        for p in [Priority::Low, Priority::Medium, Priority::High, Priority::Urgent] {
            assert_eq!(priority_from_proto(priority(p)), Some(p));
        }
        assert_eq!(status_from_proto(EnumValue::from(0)), None);
        assert_eq!(priority_from_proto(EnumValue::from(99)), None);
    }

    #[test]
    fn sort_defaults_match_go() {
        assert_eq!(sort_by(EnumValue::from(0)), SortBy::CreatedAt);
        assert_eq!(direction(EnumValue::from(0)), Direction::Desc);
        assert_eq!(direction(EnumValue::from(pb::SortDirection::SORT_DIRECTION_ASC)), Direction::Asc);
    }

    #[test]
    fn timestamps_keep_nanoseconds() {
        let at = OffsetDateTime::from_unix_timestamp_nanos(1_795_948_200_123_456_000).unwrap();
        let ts = timestamp(at);
        assert_eq!((ts.seconds, ts.nanos), (1_795_948_200, 123_456_000));
    }
}
