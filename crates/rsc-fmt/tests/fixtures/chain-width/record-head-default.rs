fn f() {
    send(Report {
        related: None,
        full_document_diagnostic_report_for_the_current_workspace_file:
            protocol::FullDocumentDiagnosticReport {
                result_id: None,
                items: Vec::new(),
            },
    });
}
