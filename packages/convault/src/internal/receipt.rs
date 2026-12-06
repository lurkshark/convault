use crate::SequenceRange;

/// Metadata identifying an acknowledged successful mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MutationReceipt {
    pub request_id: String,
    pub operation: String,
    pub replayed: bool,
    pub changed: bool,
    pub commit_seq: Option<u64>,
    pub(crate) first_seq: Option<u64>,
}

pub(super) fn seq_range(receipt: &MutationReceipt) -> Option<SequenceRange> {
    Some(SequenceRange {
        first: receipt.first_seq?,
        last: receipt.commit_seq?,
    })
}
