fn configure() {
    if ready {
        if enabled {
            if valid {
                self.flags = if initialized
                    && mode
                        != Mode::RequireAllInstalledWorkspaceConfigurationsToUseTheSelectedApplicationScope
                {
                    select()
                } else {
                    fallback()
                };
            }
        }
    }
}
