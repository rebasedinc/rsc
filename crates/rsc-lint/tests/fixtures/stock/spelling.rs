pub fn numbers() {
    let _ = (
        01,
        01u8,
        00,
        0xf32,
        0xAb_cd_1,
        255_8,
        256_8,
        1.0e0_32,
        1.123456e-3_f64,
        0b1101_1,
        65535,
        1_2345,
        1_23456,
        1.12345_6,
        1_234.12345_6,
        1_23456.12345_6,
        1_2345_67,
        1_000,
        1_000_,
        1_000__,
        1_8,
        1_16,
        1_32,
        1_64,
        0x0000_8,
        0x0000_16,
        0x0000_32,
        0x0000_64,
        0xFFFF_FFFE_7072_6F63u64,
    );
    let _: u128 = 0x12345678_1234_1234_1234_123456789abc;
}

#[allow(clippy::pedantic)]
#[deny(clippy::unseparated_literal_suffix)]
pub fn keep_suffix() {
    let _ = (9_87654u32, 9_87654);
}

#[allow(clippy::restriction)]
pub fn keep_grouping() {
    let _ = (2_34567u32, 65536);
}

pub mod scopes {
    pub(self) mod first {}
    pub(in self) mod second {}
    pub(super) mod third {}
    pub(in super) mod fourth {}
    pub(crate) mod fifth {}
    pub(in crate) mod sixth {}
    pub(in crate::scopes) mod nested {}
    pub ( /* reason */ in super ) mod spaced {}
    pub struct Fields {
        pub(self) value: u32,
    }
    pub fn read(item: Fields) -> u32 { item.value }
}
