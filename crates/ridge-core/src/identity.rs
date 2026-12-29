use core::fmt;
macro_rules! opaque_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(u128);
        impl $name {
            pub const fn from_u128(value: u128) -> Self {
                Self(value)
            }
            pub const fn as_u128(self) -> u128 {
                self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{:032x}", self.0)
            }
        }
    };
}
opaque_id!(WorkspaceId);
opaque_id!(PaneId);
opaque_id!(SessionId);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_ids_round_trip_and_display_as_zero_padded_hex() {
        let id = WorkspaceId::from_u128(0x2a);
        assert_eq!(id.as_u128(), 0x2a);
        assert_eq!(id.to_string(), "0000000000000000000000000000002a");
        assert_eq!(PaneId::from_u128(u128::MAX).to_string().len(), 32);
    }

    #[test]
    fn opaque_ids_order_by_value_within_their_type() {
        assert!(SessionId::from_u128(1) < SessionId::from_u128(2));
        assert_eq!(SessionId::from_u128(7), SessionId::from_u128(7));
        assert_ne!(SessionId::from_u128(7), SessionId::from_u128(8));
    }
}
