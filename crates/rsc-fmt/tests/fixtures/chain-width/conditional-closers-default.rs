fn boundary() {
    send(
        image,
        GaussianBlurParametersForResizedImages::from_sigma(if sigma == 0.0 { 0.8 } else { sigma }),
    );
    send(
        image,
        GaussianBlurParametersForResizedBuffers::from_sigma(if sigma == 0.0 { 0.8 } else { sigma }),
    );
    send(
        image,
        GaussianBlurParametersForResizedTextures::from_sigma(if sigma == 0.0 {
            0.8
        } else {
            sigma
        }),
    );
}
