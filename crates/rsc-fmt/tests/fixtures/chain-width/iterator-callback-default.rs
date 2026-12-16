mod network {
    impl Client {
        fn certs(&self) {
            if secure {
                for cert in rustls::pki_types::CertificateDer::pem_file_iter(certificate_path)
                    .map_err(|error| {
                        report(error);
                        Error::Invalid
                    })?
                {
                    handle(cert);
                }
            }
        }
    }
}
