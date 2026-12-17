fn read(tag: &mut Tag, depth: usize) {
    match tag.start_el() {
        s if s.matches("Bucket") /* member com.amazonaws.s3#Buckets$member */ =>  {
            out.push(
                crate::protocol_serde::shape_bucket::de_bucket(&mut tag, depth + 1)
                ?
            );
        }
        ,
        s if s.matches("SSE-S3") /* SSES3 com.amazonaws.s3#InventoryEncryption$SSES3 */ =>  {
            let var_1 =
                Some(
                    crate::protocol_serde::shape_sses3::de_sses3(&mut tag, depth + 1)
                    ?
                )
            ;
            builder = builder.set_sses3(var_1);
        }
        ,
        _ => {}
    }
}
