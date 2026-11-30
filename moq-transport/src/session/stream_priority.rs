// SPDX-FileCopyrightText: 2026 Cloudflare Inc. and contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::coding::DecodeError;
use crate::message::{GroupOrder, TrackExtensions};

pub(super) const CONTROL_STREAM: i32 = i32::MAX;
pub(super) const REQUEST_STREAM: i32 = CONTROL_STREAM - 1;

pub(super) fn group_order(
    requested: GroupOrder,
    track: &TrackExtensions,
) -> Result<GroupOrder, DecodeError> {
    if requested == GroupOrder::Publisher {
        return Ok(track
            .default_publisher_group_order()?
            .unwrap_or(GroupOrder::Ascending));
    }
    Ok(requested)
}

pub(super) fn subgroup(
    subscriber: u8,
    publisher: u8,
    group_order: GroupOrder,
    group_id: u64,
) -> i32 {
    // The Group ID folds into a 16-bit slot within each priority band, as in
    // MOQtail's stream priority mapping. The order wraps every 65,536 groups.
    let slot = group_id as u16;
    let rank = match group_order {
        GroupOrder::Descending => !slot,
        GroupOrder::Ascending | GroupOrder::Publisher => slot,
    };
    let [hi, lo] = rank.to_be_bytes();
    // Quinn prefers larger values. Reserve the top two values for control
    // traffic and clamp the lowest group slots of the least important band.
    let rank = u32::from_be_bytes([subscriber, publisher, hi, lo]);
    let order = i64::from(REQUEST_STREAM - 1) - i64::from(rank);
    order.max(i64::from(i32::MIN)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_requested_and_inherited_group_order() {
        let mut track = TrackExtensions::default();
        assert_eq!(
            group_order(GroupOrder::Publisher, &track).unwrap(),
            GroupOrder::Ascending
        );
        track
            .set_default_publisher_group_order(GroupOrder::Descending)
            .unwrap();
        assert_eq!(
            group_order(GroupOrder::Publisher, &track).unwrap(),
            GroupOrder::Descending
        );
        assert_eq!(
            group_order(GroupOrder::Ascending, &track).unwrap(),
            GroupOrder::Ascending
        );
    }

    #[test]
    fn group_slot_respects_group_order_and_wraps() {
        for order in [GroupOrder::Ascending, GroupOrder::Descending] {
            let first = subgroup(0, 0, order, 0);
            let second = subgroup(0, 0, order, 1);
            let last = subgroup(0, 0, order, u16::MAX.into());
            assert_eq!(subgroup(0, 0, order, 1 << 16), first);
            assert_eq!(subgroup(0, 0, order, u64::MAX), last);
            if order == GroupOrder::Ascending {
                assert!(first > second && second > last);
            } else {
                assert!(last > second && second > first);
            }
        }
    }

    #[test]
    fn group_order_never_crosses_a_priority_band() {
        for (order, best, worst) in [
            (GroupOrder::Ascending, 0, u16::MAX.into()),
            (GroupOrder::Descending, u16::MAX.into(), 0),
        ] {
            assert!(subgroup(0, 255, order, worst) > subgroup(1, 0, order, best));
            assert!(subgroup(128, 0, order, worst) > subgroup(128, 1, order, best));
            assert!(subgroup(0, 0, order, best) < REQUEST_STREAM);
            assert_eq!(subgroup(255, 255, order, worst), i32::MIN);
        }
    }
}
