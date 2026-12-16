fn f() {
    builder.record_instruction(&Instruction::If(wasm_encoder::BlockType::Result(
        ValType::Ref(RefType {
            nullable: true,
            heap_type: sub_heap_type,
        }),
    )));
}
