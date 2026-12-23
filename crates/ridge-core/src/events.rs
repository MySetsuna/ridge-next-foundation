/// Presentation-neutral envelope, not a transport protocol.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainEvent<T> {
    pub sequence: u64,
    pub payload: T,
}
