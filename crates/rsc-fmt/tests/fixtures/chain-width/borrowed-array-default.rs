mod git {
    impl Repository {
        fn tree(&self) {
            if enabled {
                for merge_base in bases {
                    let entry = git
                        .build_command(
                            &[
                                "ls-tree",
                                merge_base,
                                "--",
                                selected_workspace_directory_relative_to_project_root.as_unix_str(),
                            ]
                            .map(OsString::from),
                        )
                        .output();
                }
            }
        }
    }
}
