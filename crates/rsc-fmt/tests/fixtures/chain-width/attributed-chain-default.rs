fn f() {
    run((
        first,
        #[cfg(feature = "logs")]
        update.foo().bar(),
        last,
    ));
    run((
        first,
        #[cfg(feature = "logs")]
        update_spot_light_frusta
            .in_set(SimulationLightSystems::UpdateLightFrusta)
            .before(FrustumGizmoSystems)
            .after(TransformSystems::Propagate),
        second,
    ));
}
