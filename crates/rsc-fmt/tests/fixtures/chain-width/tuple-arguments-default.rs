fn group(
    rows: Extract<
        Query<(
            Name,
            &CurrentApplicationEnvironmentConfiguration,
            &EnvironmentMapLight,
        )>,
    >,
) {
}
type Entries = LocalBoxFuture<
    'static,
    (
        Result<LanguageServerBinary>,
        Option<DownloadableLanguageServerBinary>,
    ),
>;
type Direct = Container<(
    Row,
    View<ActiveApplicationConfiguration>,
    Option<Settings>,
    Camera,
)>;
