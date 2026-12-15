use ark_ff::{BigInteger256, Field, Zero};
use mina_curves::pasta::Fp;

use crate::{PlonkSpongeConstantsKimchi, Sponge, SpongeParamsForField};

pub enum Item {
    Bool(bool),
    U2(u8),
    U8(u8),
    U32(u32),
    U48([u8; 6]),
    U64(u64),
}

impl core::fmt::Debug for Item {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bool(arg0) => f.write_fmt(format_args!("{}_bool", i32::from(*arg0))),
            Self::U2(arg0) => f.write_fmt(format_args!("{}_u2", arg0)),
            Self::U8(arg0) => f.write_fmt(format_args!("{}_u8", arg0)),
            Self::U32(arg0) => f.write_fmt(format_args!("{}_u32", arg0)),
            Self::U48(arg0) => f.write_fmt(format_args!("{:?}_u48", arg0)),
            Self::U64(arg0) => f.write_fmt(format_args!("{}_u64", arg0)),
        }
    }
}

impl Item {
    pub fn nbits(&self) -> u32 {
        match self {
            Item::Bool(_) => 1,
            Item::U2(_) => 2,
            Item::U8(_) => 8,
            Item::U32(_) => 32,
            Item::U48(_) => 48,
            Item::U64(_) => 64,
        }
    }

    pub fn as_bigint(&self) -> u64 {
        match self {
            Item::Bool(v) => *v as u64,
            Item::U2(v) => *v as u64,
            Item::U8(v) => *v as u64,
            Item::U32(v) => *v as u64,
            Item::U48(v) => {
                let mut bytes = [0u8; 8];
                bytes[..6].copy_from_slice(&v[..]);
                u64::from_le_bytes(bytes[..8].try_into().unwrap())
            }
            Item::U64(v) => *v,
        }
    }
}

const INLINE_FIELDS: usize = 16;
const INLINE_PACKED: usize = 4;

pub struct Inputs {
    fields_inline: [Fp; INLINE_FIELDS],
    fields_len: usize,
    fields_overflow: Vec<Fp>,
    packed_inline: [Fp; INLINE_PACKED],
    packed_len: usize,
    packed_overflow: Vec<Fp>,
    current: [u64; 4],
    nbits: u32,
}

impl Default for Inputs {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for Inputs {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let nfields = self.fields_len + self.fields_overflow.len();
        let npacked = self.packed_len + self.packed_overflow.len() + usize::from(self.nbits > 0);
        f.debug_struct("Inputs")
            .field("fields_len", &nfields)
            .field("packed_fields_len", &npacked)
            .finish()
    }
}

#[inline(always)]
fn shl_le64(bigint: &mut [u64; 4], n: u32) {
    if n == 64 {
        bigint[3] = bigint[2];
        bigint[2] = bigint[1];
        bigint[1] = bigint[0];
        bigint[0] = 0;
    } else if n > 0 {
        let shift = 64 - n;
        bigint[3] = (bigint[3] << n) | (bigint[2] >> shift);
        bigint[2] = (bigint[2] << n) | (bigint[1] >> shift);
        bigint[1] = (bigint[1] << n) | (bigint[0] >> shift);
        bigint[0] <<= n;
    }
}

impl Inputs {
    #[inline]
    pub fn new() -> Self {
        Self {
            fields_inline: [Fp::zero(); INLINE_FIELDS],
            fields_len: 0,
            fields_overflow: Vec::new(),
            packed_inline: [Fp::zero(); INLINE_PACKED],
            packed_len: 0,
            packed_overflow: Vec::new(),
            current: [0, 0, 0, 0],
            nbits: 0,
        }
    }

    #[inline(always)]
    fn push_packed_field(&mut self, fp: Fp) {
        if self.packed_len < INLINE_PACKED {
            self.packed_inline[self.packed_len] = fp;
            self.packed_len += 1;
        } else {
            self.packed_overflow.push(fp);
        }
    }

    #[inline(always)]
    fn append_packed(&mut self, item: u64, item_nbits: u32) {
        self.nbits += item_nbits;
        if self.nbits < 255 {
            shl_le64(&mut self.current, item_nbits);
            // Bitwise OR because the low `item_nbits` bits were just shifted to zero.
            self.current[0] |= item;
        } else {
            let fp: Fp = BigInteger256::new(self.current).into(); // Never fails (< 2^254)
            self.push_packed_field(fp);
            self.current = [item, 0, 0, 0];
            self.nbits = item_nbits;
        }
    }

    #[inline(always)]
    pub fn append_bool(&mut self, value: bool) {
        self.append_packed(value as u64, 1);
    }

    #[inline(always)]
    pub fn append_u2(&mut self, value: u8) {
        self.append_packed(value as u64, 2);
    }

    #[inline(always)]
    pub fn append_u8(&mut self, value: u8) {
        self.append_packed(value as u64, 8);
    }

    #[inline(always)]
    pub fn append_u32(&mut self, value: u32) {
        self.append_packed(value as u64, 32);
    }

    #[inline(always)]
    pub fn append_u64(&mut self, value: u64) {
        self.append_packed(value, 64);
    }

    #[inline(always)]
    pub fn append_u48(&mut self, value: [u8; 6]) {
        let mut bytes = [0u8; 8];
        bytes[..6].copy_from_slice(&value[..]);
        self.append_packed(u64::from_le_bytes(bytes), 48);
    }

    #[inline(always)]
    pub fn append_field(&mut self, value: Fp) {
        if self.fields_len < INLINE_FIELDS {
            self.fields_inline[self.fields_len] = value;
            self.fields_len += 1;
        } else {
            self.fields_overflow.push(value);
        }
    }

    pub fn append_bytes(&mut self, value: &[u8]) {
        const BITS: [u8; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

        for &byte in value {
            if self.nbits <= 246 {
                self.append_packed(byte.reverse_bits() as u64, 8);
            } else {
                for bit in BITS {
                    self.append_bool(byte & bit != 0);
                }
            }
        }
    }

    /// Absorbs all fields and packed bits directly into a Kimchi Poseidon
    /// sponge without allocating an intermediate `Vec<Fp>`.
    pub fn hash_with_kimchi(mut self, param: &LazyParam) -> Fp {
        if self.nbits > 0 {
            let fp: Fp = BigInteger256::new(self.current).into();
            self.push_packed_field(fp);
            self.nbits = 0;
        }

        let LazyParam {
            sponge_state,
            state,
            ..
        } = param;

        let mut sponge = Sponge {
            sponge_state: sponge_state.clone(),
            state: *state,
            ..Sponge::<Fp, PlonkSpongeConstantsKimchi>::default()
        };

        let total = self.fields_len
            + self.fields_overflow.len()
            + self.packed_len
            + self.packed_overflow.len();
        if total == 0 {
            sponge.absorb(&[]);
        } else {
            if self.fields_len > 0 {
                sponge.absorb(&self.fields_inline[..self.fields_len]);
            }
            if !self.fields_overflow.is_empty() {
                sponge.absorb(&self.fields_overflow);
            }
            if self.packed_len > 0 {
                sponge.absorb(&self.packed_inline[..self.packed_len]);
            }
            if !self.packed_overflow.is_empty() {
                sponge.absorb(&self.packed_overflow);
            }
        }
        sponge.squeeze()
    }

    #[allow(clippy::wrong_self_convention)]
    pub fn to_fields(mut self) -> Vec<Fp> {
        if self.nbits > 0 {
            let fp: Fp = BigInteger256::new(self.current).into();
            self.push_packed_field(fp);
            self.nbits = 0;
        }

        let total = self.fields_len
            + self.fields_overflow.len()
            + self.packed_len
            + self.packed_overflow.len();
        let mut fields = Vec::with_capacity(total);
        fields.extend_from_slice(&self.fields_inline[..self.fields_len]);
        fields.extend_from_slice(&self.fields_overflow);
        fields.extend_from_slice(&self.packed_inline[..self.packed_len]);
        fields.extend_from_slice(&self.packed_overflow);
        fields
    }
}

fn param_to_field_impl(param: &str, default: &[u8; 32]) -> Fp {
    let param_bytes = param.as_bytes();
    let len = param_bytes.len();

    let mut fp = *default;
    fp[..len].copy_from_slice(param_bytes);

    Fp::from_random_bytes(&fp).expect("Must be a valid field element")
}

pub fn param_to_field(param: &str) -> Fp {
    const DEFAULT: &[u8; 32] = b"********************\0\0\0\0\0\0\0\0\0\0\0\0";

    if param.len() > 20 {
        panic!("must be 20 byte maximum");
    }

    param_to_field_impl(param, DEFAULT)
}

fn param_to_field_noinputs(param: &str) -> Fp {
    const DEFAULT: &[u8; 32] = &[0; 32];

    if param.len() > 32 {
        panic!("must be 32 byte maximum");
    }

    param_to_field_impl(param, DEFAULT)
}

pub fn hash_with_kimchi(param: &LazyParam, fields: &[Fp]) -> Fp {
    let LazyParam {
        sponge_state,
        state,
        ..
    } = param;

    let mut sponge = Sponge {
        sponge_state: sponge_state.clone(),
        state: *state,
        ..Sponge::<Fp, PlonkSpongeConstantsKimchi>::default()
    };

    sponge.absorb(fields);
    sponge.squeeze()
}

/// Fast path for hashing two field elements with a domain `LazyParam` (such as
/// Merkle tree inner nodes). Every `LazyParam` ends in `SpongeState::Squeezed`,
/// so absorbing `[a, b]` and squeezing is one direct Poseidon permutation.
#[inline]
pub fn hash_two_with_kimchi(param: &LazyParam, a: Fp, b: Fp) -> Fp {
    debug_assert!(matches!(
        param.sponge_state,
        crate::SpongeState::Squeezed(_)
    ));
    let mut state = param.state;
    state[0] += a;
    state[1] += b;
    crate::poseidon_block_cipher::<Fp, PlonkSpongeConstantsKimchi>(crate::fp::params(), &mut state);
    state[0]
}

pub fn hash_fields<F: Field + SpongeParamsForField<F>>(fields: &[F]) -> F {
    let mut sponge = Sponge::<F>::default();

    sponge.absorb(fields);
    sponge.squeeze()
}

pub fn hash_noinputs(param: &LazyParam) -> Fp {
    let LazyParam { last_squeezed, .. } = param;

    *last_squeezed
}

#[derive(Debug)]
pub struct LazyParam {
    sponge_state: crate::SpongeState,
    state: [Fp; 3],
    last_squeezed: Fp,
    string: &'static str,
}

impl LazyParam {
    pub fn state(&self) -> [Fp; 3] {
        self.state
    }

    /// The domain string the sponge absorbed, such as `"MinaAccount"`.
    pub fn string(&self) -> &'static str {
        self.string
    }
}

pub mod params {
    use once_cell::sync::Lazy;

    use super::*;

    macro_rules! impl_params {
        ($({$name:tt, $string:tt}),*) => ($(
            pub static $name: Lazy<Box<LazyParam>> = Lazy::new(|| {
                let mut sponge = Sponge::<Fp>::default();
                sponge.absorb(&[param_to_field($string)]);
                let last_squeezed = sponge.squeeze();
                Box::new(LazyParam {
                    sponge_state: sponge.sponge_state,
                    state: sponge.state,
                    last_squeezed,
                    string: $string,
                })
            });
        )*

        /// Every parameter above, for tests that cover them all.
        pub static ALL_PARAMS: &[&Lazy<Box<LazyParam>>] = &[$(&$name),*];
        )
    }

    impl_params!(
        {MINA_ACCOUNT, "MinaAccount"},
        {MINA_PROTO_STATE, "MinaProtoState"},
        {MINA_PROTO_STATE_BODY, "MinaProtoStateBody"},
        {MINA_DERIVE_TOKEN_ID, "MinaDeriveTokenId"},
        {MINA_EPOCH_SEED, "MinaEpochSeed"},
        {MINA_SIDELOADED_VK, "MinaSideLoadedVk"},
        {MINA_VRF_MESSAGE, "MinaVrfMessage"},
        {MINA_VRF_OUTPUT, "MinaVrfOutput"},

        {CODA_RECEIPT_UC, "CodaReceiptUC"},
        {COINBASE_STACK, "CoinbaseStack"},

        {MINA_ACCOUNT_UPDATE_CONS, "MinaAcctUpdateCons"},
        {MINA_ACCOUNT_UPDATE_NODE, "MinaAcctUpdateNode"},
        {MINA_ACCOUNT_UPDATE_STACK_FRAME, "MinaAcctUpdStckFrm"},
        {MINA_ACCOUNT_UPDATE_STACK_FRAME_CONS, "MinaActUpStckFrmCons"},

        {MINA_ZKAPP_ACCOUNT, "MinaZkappAccount"},
        {MINA_ZKAPP_MEMO, "MinaZkappMemo"},
        {MINA_ZKAPP_URI, "MinaZkappUri"},
        {MINA_ZKAPP_EVENT, "MinaZkappEvent"},
        {MINA_ZKAPP_EVENTS, "MinaZkappEvents"},
        {MINA_ZKAPP_SEQ_EVENTS, "MinaZkappSeqEvents"},

        // devnet
        {CODA_SIGNATURE, "CodaSignature"},
        {TESTNET_ZKAPP_BODY, "TestnetZkappBody"},
        // mainnet
        {MINA_SIGNATURE_MAINNET, "MinaSignatureMainnet"},
        {MAINNET_ZKAPP_BODY, "MainnetZkappBody"},

        {MINA_MERKLE_TREE_0, "MinaMklTree000"},
        {MINA_MERKLE_TREE_1, "MinaMklTree001"},
        {MINA_MERKLE_TREE_2, "MinaMklTree002"},
        {MINA_MERKLE_TREE_3, "MinaMklTree003"},
        {MINA_MERKLE_TREE_4, "MinaMklTree004"},
        {MINA_MERKLE_TREE_5, "MinaMklTree005"},
        {MINA_MERKLE_TREE_6, "MinaMklTree006"},
        {MINA_MERKLE_TREE_7, "MinaMklTree007"},
        {MINA_MERKLE_TREE_8, "MinaMklTree008"},
        {MINA_MERKLE_TREE_9, "MinaMklTree009"},
        {MINA_MERKLE_TREE_10, "MinaMklTree010"},
        {MINA_MERKLE_TREE_11, "MinaMklTree011"},
        {MINA_MERKLE_TREE_12, "MinaMklTree012"},
        {MINA_MERKLE_TREE_13, "MinaMklTree013"},
        {MINA_MERKLE_TREE_14, "MinaMklTree014"},
        {MINA_MERKLE_TREE_15, "MinaMklTree015"},
        {MINA_MERKLE_TREE_16, "MinaMklTree016"},
        {MINA_MERKLE_TREE_17, "MinaMklTree017"},
        {MINA_MERKLE_TREE_18, "MinaMklTree018"},
        {MINA_MERKLE_TREE_19, "MinaMklTree019"},
        {MINA_MERKLE_TREE_20, "MinaMklTree020"},
        {MINA_MERKLE_TREE_21, "MinaMklTree021"},
        {MINA_MERKLE_TREE_22, "MinaMklTree022"},
        {MINA_MERKLE_TREE_23, "MinaMklTree023"},
        {MINA_MERKLE_TREE_24, "MinaMklTree024"},
        {MINA_MERKLE_TREE_25, "MinaMklTree025"},
        {MINA_MERKLE_TREE_26, "MinaMklTree026"},
        {MINA_MERKLE_TREE_27, "MinaMklTree027"},
        {MINA_MERKLE_TREE_28, "MinaMklTree028"},
        {MINA_MERKLE_TREE_29, "MinaMklTree029"},
        {MINA_MERKLE_TREE_30, "MinaMklTree030"},
        {MINA_MERKLE_TREE_31, "MinaMklTree031"},
        {MINA_MERKLE_TREE_32, "MinaMklTree032"},
        {MINA_MERKLE_TREE_33, "MinaMklTree033"},
        {MINA_MERKLE_TREE_34, "MinaMklTree034"},
        {MINA_MERKLE_TREE_35, "MinaMklTree035"},

        {MINA_CB_MERKLE_TREE_0, "MinaCbMklTree000"},
        {MINA_CB_MERKLE_TREE_1, "MinaCbMklTree001"},
        {MINA_CB_MERKLE_TREE_2, "MinaCbMklTree002"},
        {MINA_CB_MERKLE_TREE_3, "MinaCbMklTree003"},
        {MINA_CB_MERKLE_TREE_4, "MinaCbMklTree004"},
        {MINA_CB_MERKLE_TREE_5, "MinaCbMklTree005"}
    );

    pub fn get_coinbase_param_for_height(height: usize) -> &'static LazyParam {
        static ARRAY: [&Lazy<Box<LazyParam>>; 6] = [
            &MINA_CB_MERKLE_TREE_0,
            &MINA_CB_MERKLE_TREE_1,
            &MINA_CB_MERKLE_TREE_2,
            &MINA_CB_MERKLE_TREE_3,
            &MINA_CB_MERKLE_TREE_4,
            &MINA_CB_MERKLE_TREE_5,
        ];

        ARRAY[height]
    }

    pub fn get_merkle_param_for_height(height: usize) -> &'static LazyParam {
        static ARRAY: [&Lazy<Box<LazyParam>>; 36] = [
            &MINA_MERKLE_TREE_0,
            &MINA_MERKLE_TREE_1,
            &MINA_MERKLE_TREE_2,
            &MINA_MERKLE_TREE_3,
            &MINA_MERKLE_TREE_4,
            &MINA_MERKLE_TREE_5,
            &MINA_MERKLE_TREE_6,
            &MINA_MERKLE_TREE_7,
            &MINA_MERKLE_TREE_8,
            &MINA_MERKLE_TREE_9,
            &MINA_MERKLE_TREE_10,
            &MINA_MERKLE_TREE_11,
            &MINA_MERKLE_TREE_12,
            &MINA_MERKLE_TREE_13,
            &MINA_MERKLE_TREE_14,
            &MINA_MERKLE_TREE_15,
            &MINA_MERKLE_TREE_16,
            &MINA_MERKLE_TREE_17,
            &MINA_MERKLE_TREE_18,
            &MINA_MERKLE_TREE_19,
            &MINA_MERKLE_TREE_20,
            &MINA_MERKLE_TREE_21,
            &MINA_MERKLE_TREE_22,
            &MINA_MERKLE_TREE_23,
            &MINA_MERKLE_TREE_24,
            &MINA_MERKLE_TREE_25,
            &MINA_MERKLE_TREE_26,
            &MINA_MERKLE_TREE_27,
            &MINA_MERKLE_TREE_28,
            &MINA_MERKLE_TREE_29,
            &MINA_MERKLE_TREE_30,
            &MINA_MERKLE_TREE_31,
            &MINA_MERKLE_TREE_32,
            &MINA_MERKLE_TREE_33,
            &MINA_MERKLE_TREE_34,
            &MINA_MERKLE_TREE_35,
        ];

        ARRAY[height]
    }

    macro_rules! impl_params_noinput {
        ($({$name:tt, $string:tt}),*) => ($(
            pub static $name: Lazy<Box<LazyParam>> = Lazy::new(|| {
                let mut sponge = Sponge::<Fp>::default();
                sponge.absorb(&[param_to_field_noinputs($string)]);
                let last_squeezed = sponge.squeeze();
                Box::new(LazyParam {
                    sponge_state: sponge.sponge_state,
                    state: sponge.state,
                    last_squeezed,
                    string: $string,
                })
            });
        )*

        /// Every parameter above, for tests that cover them all.
        pub static ALL_NOINPUT_PARAMS: &[&Lazy<Box<LazyParam>>] = &[$(&$name),*];
        )
    }

    impl_params_noinput!(
        {NO_INPUT_ZKAPP_ACTION_STATE_EMPTY_ELT, "MinaZkappActionStateEmptyElt"},
        {NO_INPUT_COINBASE_STACK, "CoinbaseStack"},
        {NO_INPUT_MINA_ZKAPP_EVENTS_EMPTY, "MinaZkappEventsEmpty"},
        {NO_INPUT_MINA_ZKAPP_ACTIONS_EMPTY, "MinaZkappActionsEmpty"}
    );
}

pub mod legacy {
    use super::*;

    #[derive(Clone, Debug)]
    pub struct Inputs<F: Field> {
        fields: Vec<F>,
        bits: Vec<bool>,
    }

    impl<F: Field> Default for Inputs<F> {
        fn default() -> Self {
            Self::new()
        }
    }

    impl<F: Field> Inputs<F> {
        pub fn new() -> Self {
            Self {
                fields: Vec::with_capacity(256),
                bits: Vec::with_capacity(512),
            }
        }

        pub fn append_bit(&mut self, bit: bool) {
            self.bits.push(bit);
        }

        pub fn append_bool(&mut self, value: bool) {
            self.append_bit(value);
        }

        pub fn append_bits(&mut self, bits: &[bool]) {
            self.bits.extend(bits);
        }

        pub fn append_bytes(&mut self, bytes: &[u8]) {
            const BITS: [u8; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

            self.bits.reserve(bytes.len() * 8);

            for byte in bytes {
                for bit in BITS {
                    self.append_bit(byte & bit != 0);
                }
            }
        }

        pub fn append_u64(&mut self, value: u64) {
            self.append_bytes(&value.to_le_bytes());
        }

        pub fn append_u32(&mut self, value: u32) {
            self.append_bytes(&value.to_le_bytes());
        }

        pub fn append_field(&mut self, field: F) {
            self.fields.push(field);
        }
    }

    impl<F: Field + From<BigInteger256>> Inputs<F> {
        pub fn to_fields(mut self) -> Vec<F> {
            const NBITS: usize = 255 - 1;

            self.fields.reserve(self.bits.len() / NBITS);
            self.fields.extend(self.bits.chunks(NBITS).map(|bits| {
                let mut field = [0u64; 4];
                for (index, bit) in bits.iter().enumerate() {
                    let limb_index = index / 64;
                    let bit_index = index % 64;
                    field[limb_index] |= (*bit as u64) << bit_index;
                }
                F::from(BigInteger256::new(field)) // Never fail
            }));
            self.fields
        }
    }

    pub fn hash_with_kimchi(param: &LazyParam, fields: &[Fp]) -> Fp {
        let LazyParam {
            sponge_state,
            state,
            ..
        } = param;

        let mut sponge = Sponge {
            sponge_state: sponge_state.clone(),
            state: *state,
            ..Sponge::new_legacy()
        };

        sponge.absorb(fields);
        sponge.squeeze()
    }

    pub mod params {
        use once_cell::sync::Lazy;

        use super::*;

        macro_rules! impl_params {
            ($({$name:tt, $string:tt}),*) => ($(
                pub static $name: Lazy<Box<LazyParam>> = Lazy::new(|| {
                    let mut sponge = Sponge::new_legacy();
                    sponge.absorb(&[param_to_field($string)]);
                    let last_squeezed = sponge.squeeze();
                    Box::new(LazyParam {
                        sponge_state: sponge.sponge_state,
                        state: sponge.state,
                        last_squeezed,
                        string: $string,
                    })
                });
            )*

            /// Every parameter above, for tests that cover them all.
            pub static ALL_PARAMS: &[&Lazy<Box<LazyParam>>] = &[$(&$name),*];
            )
        }

        impl_params!(
            {CODA_RECEIPT_UC, "CodaReceiptUC"},

            // devnet
            {CODA_SIGNATURE, "CodaSignature"},
            {TESTNET_ZKAPP_BODY, "TestnetZkappBody"},
            // mainnet
            {MINA_SIGNATURE_MAINNET, "MinaSignatureMainnet"},
            {MAINNET_ZKAPP_BODY, "MainnetZkappBody"}
        );
    }
}

#[cfg(test)]
mod inputs_tests {
    use super::*;

    fn reference_to_fields(fields: &[Fp], items: &[Item]) -> Vec<Fp> {
        let mut out = fields.to_vec();
        let mut nbits = 0u32;
        let mut current = [0u64; 4];
        for item in items {
            let val = item.as_bigint();
            let w = item.nbits();
            nbits += w;
            if nbits < 255 {
                shl_le64(&mut current, w);
                current[0] |= val;
            } else {
                out.push(BigInteger256::new(current).into());
                current = [val, 0, 0, 0];
                nbits = w;
            }
        }
        if nbits > 0 {
            out.push(BigInteger256::new(current).into());
        }
        out
    }

    #[test]
    fn online_inputs_matches_reference_across_boundaries_and_overflows() {
        let param = &params::MINA_ACCOUNT;

        // Empty inputs must match `hash_with_kimchi(param, &[])`.
        assert_eq!(
            Inputs::new().hash_with_kimchi(param),
            hash_with_kimchi(param, &[])
        );

        // Exercise >16 fields overflow, >4 packed fields overflow, 254/255-bit
        // packing boundary, and `append_bytes` across byte boundaries.
        let mut fields = Vec::new();
        let mut items = Vec::new();
        let mut inputs = Inputs::new();
        let mut inputs_for_hash = Inputs::new();

        for i in 0..22u64 {
            let fp = Fp::from(i * 17 + 3);
            fields.push(fp);
            inputs.append_field(fp);
            inputs_for_hash.append_field(fp);
        }

        let bytes = [0x01u8, 0x80, 0x5a, 0xa5, 0xff, 0x00, 0x3c, 0xc3];
        for i in 0..20u64 {
            let b = i % 2 == 1;
            let u2 = (i & 3) as u8;
            let u8v = (i * 13) as u8;
            let u32v = (i as u32).wrapping_mul(0x9e37_79b9);
            let u48v = [(i as u8), (i.wrapping_add(1) as u8), 0xaa, 0x55, 0x11, 0xee];
            let u64v = i.wrapping_mul(0xdead_beef_cafe_babe);

            items.push(Item::Bool(b));
            items.push(Item::U2(u2));
            items.push(Item::U8(u8v));
            items.push(Item::U32(u32v));
            items.push(Item::U48(u48v));
            items.push(Item::U64(u64v));
            for &byte in &bytes {
                for bit in [1u8, 2, 4, 8, 16, 32, 64, 128] {
                    items.push(Item::Bool(byte & bit != 0));
                }
            }

            for inp in [&mut inputs, &mut inputs_for_hash] {
                inp.append_bool(b);
                inp.append_u2(u2);
                inp.append_u8(u8v);
                inp.append_u32(u32v);
                inp.append_u48(u48v);
                inp.append_u64(u64v);
                inp.append_bytes(&bytes);
            }
        }

        let expected = reference_to_fields(&fields, &items);
        let actual = inputs.to_fields();
        assert_eq!(actual, expected);
        assert_eq!(
            inputs_for_hash.hash_with_kimchi(param),
            hash_with_kimchi(param, &expected)
        );
    }

    #[test]
    fn hash_two_with_kimchi_matches_general_sponge() {
        let a = Fp::from(0x1234_5678_9abc_def0u64);
        let b = Fp::from(0xfedc_ba98_7654_3210u64);
        for height in 0..36 {
            let param = params::get_merkle_param_for_height(height);
            assert_eq!(
                hash_two_with_kimchi(param, a, b),
                hash_with_kimchi(param, &[a, b])
            );
        }
    }
}
