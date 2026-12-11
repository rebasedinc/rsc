use crate::error::{
    DecodingError, ImageError, ImageResult, UnsupportedError, UnsupportedErrorKind,
};

use path::{
    aaaaaaaaaaaaaaaaaaaa, bbbbbbbbbbbbbbbbbbbb, cccccccccccccccccccc, dddddddddddddddddddd,
    eeeeeeeeeeeeeeeeeeee, ffffffffffffffffffff, gggggggggggggggggggg, hhhhhhhhhhhhhhhhhhhh,
    iiiiiiiiiiiiiiiiiiii,
};

use root::{
    first, fourth,
    second::{a, b},
    third,
    zyx::thing,
};

use root::{
    aa::b,
    bb::c,
    cc,
    ee::g,
    zz::{a, b},
};

use path::{aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb};

use path::{
    aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb,
};

mod nested {
    pub use path::{
        aaaaaaaaaaaaaaaaaaaaaaaa, bbbbbbbbbbbbbbbbbbbbbbbb, cccccccccccccccccccccccc,
        dddddddddddddddddddddddd, eeeeeeeeeeeeeeeeeeeeeeee,
    };
}
