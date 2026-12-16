fn parse() {
    return Err(
        crate::json::deserialize::errors::DocumentValidationError::custom(
            "maximum nesting depth exceeded",
        ),
    );
    return Err(crate::json::deserialize::errors::DocumentValidationError::custom(key));
}
