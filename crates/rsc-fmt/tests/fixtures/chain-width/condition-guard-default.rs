fn scan() {
    if ready {
        if available {
            let refreshed_dependencies = if let Some((version, requirements, dependency_groups)) =
                refreshed_declarations
            {
                for requirement in requirements {
                    for dependency in self.packages_for_name(&requirement.name) {
                        if !Self::package_satisfies_requirement(dependency, &requirement, root)? {
                            continue;
                        }
                        let requirement_marker =
                            requirement_context.requirement_marker(requirement.marker);
                        collect(requirement_marker);
                    }
                }
                Some(version)
            } else {
                None
            };
        }
    }
}
