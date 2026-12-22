fn keep(value: Value) {
    match value {
        Value::Comment => {
            match other {
                // A comment keeps the block around the match.
                Some(inner) => inner.apply(),
                None => {}
            }
        }
        Value::Syntax(literal) => {
            Error::unexpected_expression_type(&syn::Expr::Lit(syn::ExprLit {
                attributes: vec![],
                literal: literal.clone(),
            }))
            .with_span(literal)
        }
    }
}
