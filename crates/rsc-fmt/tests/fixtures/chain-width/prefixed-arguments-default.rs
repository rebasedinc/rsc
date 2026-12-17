fn adjust() {
    match style {
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            i32::try_from(*frame_size_).unwrap(),
        )),
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            &i32::try_from(*frame_size).unwrap(),
        )),
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            -i32::try_from(*frame_size).unwrap(),
        )),
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            !i32::try_from(*frame_size).unwrap(),
        )),
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            *i32::try_from(*frame_size).unwrap(),
        )),
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            !!i32::try_from(*frame_size).unwrap(),
        )),
        FrameStyle::Manual { frame_size } => insts.extend(Self::gen_sp_reg_adjust(
            -frame_size_value.try_from(*frame_size).unwrap(),
        )),
    }
    insts_with_a_long_name_for_the_receiver_value.extend(Self::gen_sp_reg_adjust(
        -i32::try_from(*frame_size).unwrap(),
    ));
    let adjusted_size = insts_with_a_long_name_for_the_receiver
        .extend(gen_sp_reg_adjust(!i32::try_from(*frame_size).unwrap()));
    insts_with_a_long_name_for_the_receiver_value.extend(Self::gen_sp_reg_adjust(
        -[first_value, second_value].into_iter().sum(),
    ));
}
