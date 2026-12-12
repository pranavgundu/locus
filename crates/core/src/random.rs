pub fn derive_seed(
    base_seed: u64,
    expression_id: &str,
    call_site: u64,
    call_path: &[u64],
    args: &[u64],
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut bytes = |value: &[u8]| {
        for byte in value {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    bytes(&base_seed.to_le_bytes());
    bytes(&(expression_id.len() as u64).to_le_bytes());
    bytes(expression_id.as_bytes());
    bytes(&call_site.to_le_bytes());
    bytes(&(call_path.len() as u64).to_le_bytes());
    for value in call_path {
        bytes(&value.to_le_bytes());
    }
    bytes(&(args.len() as u64).to_le_bytes());
    for value in args {
        bytes(&value.to_le_bytes());
    }
    let mut mixed = hash.wrapping_add(0x9e37_79b9_7f4a_7c15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_keys_separate_rows_sites_frames_and_arguments() {
        let base = derive_seed(7, "row", 3, &[1], &[2]);
        assert_eq!(base, derive_seed(7, "row", 3, &[1], &[2]));
        for key in [
            derive_seed(8, "row", 3, &[1], &[2]),
            derive_seed(7, "other", 3, &[1], &[2]),
            derive_seed(7, "row", 4, &[1], &[2]),
            derive_seed(7, "row", 3, &[2], &[2]),
            derive_seed(7, "row", 3, &[1], &[3]),
            derive_seed(7, "row", 3, &[], &[1, 2]),
        ] {
            assert_ne!(base, key);
        }
    }
}
