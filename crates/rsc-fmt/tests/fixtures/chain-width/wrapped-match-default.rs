fn f() {
    if ready {
        for item in items {
            let python = self.pubgrub.package_store.alloc(PubGrubPackage::from(
                PubGrubPackageInner::Python(match kind {
                    PythonKind::Installed => Python::Installed,
                    PythonKind::Target => Python::Target,
                }),
            ));
        }
    }
}
