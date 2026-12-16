fn f() {
    match input {
        Type::Path(x) => match segments.first() {
            Some(PathSegment {
                ident: type_ident,
                arguments:
                    PathArguments::AngleBracketed(AngleBracketedGenericArguments { args, .. }),
            }) => run(),
            _ => (),
        },
        _ => (),
    }
}
