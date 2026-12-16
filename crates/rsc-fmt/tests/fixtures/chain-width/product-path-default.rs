fn stride() {
    16 + 1 * wire_format::transmission_frames::payload_size_for_stream_component::<
        *const TransmissionHeader,
    >();
    16 + index
        * wire_format::transmission_frames::payload_size_for_stream_component::<
            *const TransmissionHeader,
        >();
    16 + 1 * wire_format::transmission_frames::payload_size_for_stream_component::<*const Headers>(
    );
    16 + 1 * wire_format::transmission_frames::payload_size_for_stream_component::<DescriptorType>(
        value,
    );
}
